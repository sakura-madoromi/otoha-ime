//! Otoha V2.1 原生 Syllable-Lattice DAG 线上组句热路径。
//!
//! 特点：
//! - 全拼不再依赖词图 A* 切分 + 多路径串行重跑，而是直接经 `V21PhoneticIndex::build_inference_dag`
//!   在单张 DAG 上联合完成切分消歧、简混拼、未完尾音、11-bit 模糊音与全拼 1-edit 纠错；
//! - 双拼由 `CompiledDoublePinyin` 直接构造确定性 DAG（重码槽自动并联，强制禁用 1-edit 仅留 11-bit 模糊音）；
//! - 返回的逐字 `segments` 映射回 `Vec<ParsedSyllable>`，无缝复用现有候选组装、Tab 轮换、前缀词、
//!   Emoji、自学习、OLP/ORP 规则钩子与 S2T 繁简转换。
//!
//! 许可证：GPL-3.0-or-later

use super::{
    ComposeLruCache, ComposeOutcome, SessionComposeState,
    assemble::finalize_composed_outcome,
    cache::DagLruValue,
    decode::DecodeResult,
    extensions::{apply_olp_emoji_overlay, apply_orp_candidates_hook, build_orp_runtime_env},
    matrix::{MatrixBuildInput, build_compose_matrix},
    partial::collect_double_pinyin_learned_tail,
    preedit::format_preedit_display,
    ranker::{
        annotate_neural_learned_candidates, append_classic_candidates, apply_s2t_if_enabled,
        rank_neural_candidates,
    },
};
use crate::{
    config::RuntimeConfig,
    engine::{
        lexicon::{LexiconQueryEngine, stack::LexiconStack},
        neural::{DagHypothesisSegment, Model},
        pinyin::{
            BIT_TYPO_1EDIT, DagBuildTier, DoublePinyinSlot, EDGE_ABBR, FUZZY_MASK_11,
            ParsedSyllable, PinyinEngine,
        },
        rules::{OrpRuleStack, OrpSegmentInput, OrpSegmentOutput},
        tools::ToolCandidate,
    },
    learning::LearningIndex,
    package::{manifest::LexiconPolicy, rules::LexiconRulesOverlay},
    protocol::{ComposeRequest, ComposedCandidate},
};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::Instant,
};

/// 将 V2.1 DAG 单条假说的逐字切分片段转换为 `compose` 组装层通用的 `Vec<ParsedSyllable>`。
fn dag_segments_to_parsed_path(
    raw: &str,
    seg_start: usize,
    segs: &[DagHypothesisSegment],
    lex: LexiconQueryEngine<'_>,
) -> Vec<ParsedSyllable> {
    segs.iter()
        .map(|s| {
            let display_py = if s.edge_type == EDGE_ABBR
                && s.start < s.end
                && s.end <= raw.len()
                && raw.is_char_boundary(s.start)
                && raw.is_char_boundary(s.end)
            {
                raw[s.start..s.end].to_owned()
            } else {
                s.syl.clone()
            };
            let lex_id = lex.base().syllable_id(&display_py).unwrap_or(0);
            ParsedSyllable {
                pinyin: display_py,
                lex_id,
                start: seg_start.saturating_add(s.start),
                end: seg_start.saturating_add(s.end),
            }
        })
        .collect()
}

/// 归一化切分路径的起止字节（减/加 `seg_start`）以供全局跨句 LRU 缓存跨偏移复用。
fn shift_paths_offset(
    paths: &[Vec<ParsedSyllable>],
    delta: isize,
) -> Vec<Vec<ParsedSyllable>> {
    paths
        .iter()
        .map(|p| {
            p.iter()
                .map(|s| ParsedSyllable {
                    pinyin: s.pinyin.clone(),
                    lex_id: s.lex_id,
                    start: s.start.saturating_add_signed(delta),
                    end: s.end.saturating_add_signed(delta),
                })
                .collect()
        })
        .collect()
}

/// 生成 V2.1 全局 LRU 的解码配置指纹（覆盖开关、模糊/纠错位图、实际生效束宽与剪枝门限）。
#[inline]
fn build_dag_lru_flags_fp(
    abbr_enabled: bool,
    partial_tail_enabled: bool,
    user_bitmap: u16,
    eff_beam: usize,
    eff_prune_gap: f32,
) -> u64 {
    let mut fp = u64::from(abbr_enabled)
        | (u64::from(partial_tail_enabled) << 1)
        | ((u64::from(user_bitmap) & 0x0FFF) << 2)
        | (((eff_beam as u64) & 0xFF) << 16);
    fp ^= u64::from(eff_prune_gap.to_bits()).rotate_left(29);
    fp
}

/// 尝试通过 V2.1 原生 DAG 引擎完成本次组句。
///
/// 返回 `true` 表示已完整产出 `out`（调用方直接返回）；
/// 返回 `false` 表示当前输入无法构成合法 DAG（如纯英文/双拼奇数未完单键/单字母无前文快路径），交由既有回退逻辑处理。
#[allow(clippy::too_many_arguments)]
pub(super) fn try_run_v21_dag_compose(
    req: &ComposeRequest,
    cfg: &RuntimeConfig,
    active_scheme: &str,
    private: bool,
    model: &mut Model,
    lex: LexiconQueryEngine<'_>,
    pinyin: &PinyinEngine,
    rules: &LexiconRulesOverlay,
    policy: &LexiconPolicy,
    learning: Option<&LearningIndex>,
    lexicon_stack: Option<&Arc<LexiconStack>>,
    rule_stack: Option<&OrpRuleStack>,
    user_head: &mut Vec<ComposedCandidate>,
    tool_cands: &mut Vec<ToolCandidate>,
    session: &mut SessionComposeState,
    lru: &mut ComposeLruCache,
    received_at: Instant,
    is_cancelled: &impl Fn() -> bool,
    start: Instant,
    capture_eval_telemetry: bool,
    out: &mut ComposeOutcome,
) -> bool {
    if !model.is_v21_dag() {
        return false;
    }
    let is_double_pinyin = pinyin.is_double_pinyin(active_scheme);
    let abbr_enabled = cfg.abbr_pinyin_enabled && policy.enable_abbr_lattice;
    let partial_tail_enabled = cfg.partial_completion_enabled && policy.enable_partial_tail;

    let no_cache = private || cfg.privacy_mode;
    let base_ctx = if no_cache || !cfg.context_disambiguation_active() {
        None
    } else {
        req.context_before_cursor.as_deref()
    };

    // 局部确认续写时，将已确认前缀自然拼入前文上下文以提升后缀消歧精度
    let confirmed_norm: String = if !req.confirmed.is_empty() && cfg.traditional_chinese {
        lex.convert_t2s_chars(&req.confirmed)
    } else {
        req.confirmed.clone()
    };
    let owned_merged_ctx: Option<String> = if req.seg_start > 0 && !confirmed_norm.is_empty() {
        let mut s = base_ctx.unwrap_or("").to_owned();
        s.push_str(&confirmed_norm);
        Some(s)
    } else {
        None
    };
    let effective_ctx: Option<&str> = owned_merged_ctx.as_deref().or(base_ctx);

    let user_bitmap: u16 = if is_double_pinyin {
        cfg.fuzzy_pinyin_mask & FUZZY_MASK_11
    } else {
        (cfg.fuzzy_pinyin_mask & FUZZY_MASK_11)
            | if cfg.typo_1edit_enabled {
                1u16 << BIT_TYPO_1EDIT
            } else {
                0
            }
    };

    // 单字母首键快路径：
    // - 双拼单键必然未构成完整音节，无论有无前文都走词库快路径（避免首键神经抖动）；
    // - 全拼单字母在无前文且无模糊/纠错开关时走高频单字词库快路径；
    // - 显式请求二维修订矩阵（`want_matrix == true`）时仍走 DAG 路径以确保返回 1 列矩阵。
    if should_skip_v21_single_byte_fast_path(
        req.raw.len(),
        capture_eval_telemetry,
        req.want_matrix,
        is_double_pinyin,
        effective_ctx.is_some(),
        user_bitmap,
    ) {
        return false;
    }

    let ctx_hash = model.context_hash(effective_ctx) ^ ((user_bitmap as u64).rotate_left(17));
    let target_end = req.seg_start.saturating_add(req.raw.len());

    // 1. 构造 DAG（全拼三档级联 / 双拼槽位直构）；双拼奇数尾键若命中上一偶数键会话前缀缓存则走零推理快路径
    let has_pins = !req.pinned_spans.is_empty();
    let max_nodes = model.max_dag_nodes();
    let mut shuangpin_slot_syls: Option<HashMap<(usize, usize), Vec<String>>> = None;
    let dag = {
        let Some(phonetic) = model.v21_phonetic() else {
            return false;
        };
        if is_double_pinyin {
            let Some(slots) = pinyin.double_pinyin_slots(active_scheme, &req.raw, lex.base())
            else {
                return false;
            };
            if req.want_matrix {
                shuangpin_slot_syls = Some(build_shuangpin_slot_syls_map(&slots));
            }
            if let Some(last_slot) = slots.last()
                && last_slot.is_abbr
            {
                if !partial_tail_enabled {
                    return false;
                }
                if !capture_eval_telemetry
                    && !no_cache
                    && !req.want_matrix
                    && !has_pins
                    && slots.len() >= 2
                    && last_slot.start > 0
                    && last_slot.start < req.raw.len()
                    && req.raw.is_char_boundary(last_slot.start)
                {
                    let seg_prefix_raw = &req.raw[..last_slot.start];
                    let tail_raw = &req.raw[last_slot.start..];
                    if let Some(cached) = session.find_complete_exact(
                        req.seg_start,
                        seg_prefix_raw,
                        active_scheme,
                        &req.confirmed,
                        ctx_hash,
                    ) {
                        let cached_hyps = cached.hypotheses.clone();
                        let cached_paths = cached.paths.clone();
                        if !cached_paths.is_empty() && !cached_paths[0].is_empty() {
                            let prefix_end = req.seg_start.saturating_add(last_slot.start);
                            let tail_ids = pinyin.collect_tail_syllable_ids(active_scheme, tail_raw);
                            out.is_partial = true;
                            out.ran_neural = false;
                            out.all_cache_hit = true;
                            out.dag_tier = Some(DagBuildTier::DoublePinyinTailAbbr.as_str());

                            let active_rules = rule_stack.filter(|rs| !rs.is_empty());
                            let orp_env = active_rules
                                .map(|_| build_orp_runtime_env(req, cfg, active_scheme, private));
                            let fin_syls: Vec<String> =
                                cached_paths[0].iter().map(|s| s.pinyin.clone()).collect();
                            let orp_seg_out = if let (Some(rs), Some(env)) =
                                (active_rules, orp_env.as_ref())
                            {
                                rs.run_on_segment(
                                    env,
                                    &OrpSegmentInput {
                                        raw: req.raw.clone(),
                                        syllables: fin_syls.clone(),
                                        partial_tail: tail_raw.to_owned(),
                                        is_shuangpin: true,
                                    },
                                    lexicon_stack.cloned(),
                                )
                            } else {
                                OrpSegmentOutput::default()
                            };

                            let mut seen: HashSet<String> = HashSet::new();
                            for c in std::mem::take(user_head) {
                                if seen.insert(c.text.clone()) {
                                    out.candidates.push(c);
                                }
                            }
                            for dc in &orp_seg_out.direct_candidates {
                                if seen.insert(dc.text.clone()) {
                                    out.candidates.push(ComposedCandidate {
                                        text: dc.text.clone(),
                                        comment: dc.comment.clone(),
                                        preedit: format!("{} {}", fin_syls.join(" "), tail_raw),
                                        start: req.seg_start,
                                        end: target_end,
                                        source: "otoha_rule".into(),
                                        underline_bytes: 0,
                                        canonical_text: None,
                                        learned_pinyin_key: None,
                                        learned_word: None,
                                        punctuated_text: None,
                                    });
                                }
                            }

                            let second_margin = model.resolve_second_sentence_margin(cfg);
                            let (mut ranked_items, scount, hint_ok, margin, _) =
                                rank_neural_candidates(
                                    &cached_hyps,
                                    &cached_paths,
                                    lex,
                                    req.seg_start,
                                    prefix_end,
                                    true,
                                    cfg,
                                    second_margin,
                                    0,
                                    false,
                                );
                            out.sentence_count = scount;
                            out.hint_eligible = hint_ok;
                            out.top1_margin = margin;

                            if !ranked_items.is_empty() && !tail_ids.is_empty() {
                                let prev_ids: Vec<u16> =
                                    cached_paths[0].iter().map(|s| s.lex_id).collect();
                                if let Some(m) =
                                    lex.complete_tail_char(&prev_ids, &ranked_items[0].text, &tail_ids)
                                {
                                    let neural_bytes = ranked_items[0].text.len();
                                    ranked_items[0].text.push_str(&m.ch);
                                    ranked_items[0].end = target_end;
                                    ranked_items[0].underline_bytes = neural_bytes;
                                    if !ranked_items[0].preedit.is_empty() {
                                        ranked_items[0].preedit.push(' ');
                                    }
                                    ranked_items[0].preedit.push_str(tail_raw);
                                }
                            }

                            if cached_paths[0].len() == 1 && !tail_ids.is_empty() {
                                // 3 键双拼（1 完整音节 + 1 未完声母）：在首推词后补充 OLEX 高频二字词与已毕业自学习词
                                if let Some(first) = ranked_items.first()
                                    && first.end == target_end
                                    && seen.insert(first.text.clone())
                                {
                                    out.candidates.push(first.clone());
                                }
                                let syl0 = &cached_paths[0][0];
                                let pair_preedit = format!("{} {}", syl0.pinyin, tail_raw);
                                let mut pair_hits: Vec<(u32, String)> = Vec::new();
                                for &tid in tail_ids.iter().take(24) {
                                    let syls_vec =
                                        [syl0.pinyin.clone(), lex.syllable_str(tid).to_owned()];
                                    for (pe, weight) in
                                        lex.query_phrases_with_weight(&[syl0.lex_id, tid], 6)
                                    {
                                        if !rules.is_blocked(&syls_vec, &pe.text) {
                                            pair_hits.push((weight, pe.text));
                                        }
                                    }
                                }
                                pair_hits.sort_by_key(|a| std::cmp::Reverse(a.0));
                                let mut added = 0usize;
                                for (_, text) in pair_hits {
                                    if seen.insert(text.clone()) {
                                        out.candidates.push(ComposedCandidate {
                                            text,
                                            comment: String::new(),
                                            preedit: pair_preedit.clone(),
                                            start: req.seg_start,
                                            end: target_end,
                                            source: "otoha_lex".into(),
                                            underline_bytes: 0,
                                            canonical_text: None,
                                            learned_pinyin_key: None,
                                            learned_word: None,
                                            punctuated_text: None,
                                        });
                                        added += 1;
                                        if added >= 6 {
                                            break;
                                        }
                                    }
                                }
                                if let Some(idx) = learning {
                                    let prefix_syls = [syl0.pinyin.clone()];
                                    for rec in collect_double_pinyin_learned_tail(
                                        &prefix_syls,
                                        &tail_ids,
                                        lex,
                                        rules,
                                        idx,
                                        3,
                                    ) {
                                        if seen.insert(rec.word.clone()) {
                                            let lpy = rec.pinyin_key.clone();
                                            let lw = rec.word.clone();
                                            out.candidates.push(ComposedCandidate {
                                                text: rec.word,
                                                comment: String::new(),
                                                preedit: rec.pinyin_key,
                                                start: req.seg_start,
                                                end: target_end,
                                                source: "otoha_lex".into(),
                                                underline_bytes: 0,
                                                canonical_text: None,
                                                learned_pinyin_key: Some(lpy),
                                                learned_word: Some(lw),
                                                punctuated_text: None,
                                            });
                                        }
                                    }
                                }
                                for item in ranked_items {
                                    if seen.insert(item.text.clone()) {
                                        out.candidates.push(item);
                                    }
                                }
                            } else {
                                for item in ranked_items {
                                    if seen.insert(item.text.clone()) {
                                        out.candidates.push(item);
                                    }
                                }
                                if (2..=5).contains(&cached_paths[0].len())
                                    && !tail_ids.is_empty()
                                    && let Some(idx) = learning
                                {
                                    for rec in collect_double_pinyin_learned_tail(
                                        &fin_syls,
                                        &tail_ids,
                                        lex,
                                        rules,
                                        idx,
                                        3,
                                    ) {
                                        if seen.insert(rec.word.clone()) {
                                            let lpy = rec.pinyin_key.clone();
                                            let lw = rec.word.clone();
                                            out.candidates.push(ComposedCandidate {
                                                text: rec.word,
                                                comment: String::new(),
                                                preedit: rec.pinyin_key,
                                                start: req.seg_start,
                                                end: target_end,
                                                source: "otoha_lex".into(),
                                                underline_bytes: 0,
                                                canonical_text: None,
                                                learned_pinyin_key: Some(lpy),
                                                learned_word: Some(lw),
                                                punctuated_text: None,
                                            });
                                        }
                                    }
                                }
                            }

                            for tc in std::mem::take(tool_cands) {
                                if seen.insert(tc.text.clone()) {
                                    out.candidates.push(ComposedCandidate {
                                        text: tc.text,
                                        comment: tc.comment,
                                        preedit: tc.preedit,
                                        start: 0,
                                        end: req.raw.len(),
                                        source: "otoha_tool".into(),
                                        underline_bytes: 0,
                                        canonical_text: None,
                                        learned_pinyin_key: None,
                                        learned_word: None,
                                        punctuated_text: None,
                                    });
                                }
                            }
                            append_classic_candidates(
                                &mut out.candidates,
                                &mut seen,
                                &cached_paths[0],
                                req.seg_start,
                                lex,
                                rules,
                                policy,
                                learning,
                            );
                            annotate_neural_learned_candidates(&mut out.candidates, learning);
                            apply_s2t_if_enabled(&mut out.candidates, cfg, lex);
                            if lex.has_external_olp() {
                                apply_olp_emoji_overlay(&mut out.candidates, cfg, lex);
                            }
                            if let (Some(rs), Some(env)) = (active_rules, orp_env.as_ref()) {
                                out.candidates = apply_orp_candidates_hook(
                                    std::mem::take(&mut out.candidates),
                                    rs,
                                    env,
                                    &req.raw,
                                    &fin_syls,
                                    tail_raw,
                                    &orp_seg_out.request_tags,
                                    lexicon_stack.cloned(),
                                    req.seg_start,
                                    target_end,
                                );
                            }
                            let expand_dp = cfg.double_pinyin_preedit_mode != "compact";
                            let (dp, prev_cut) = format_preedit_display(
                                &req.raw,
                                req.seg_start,
                                expand_dp,
                                &cached_paths[0],
                                tail_raw,
                            );
                            out.display_preedit = Some(dp);
                            out.prev_syllable_cut = Some(prev_cut);
                            out.compute_ms = start.elapsed().as_secs_f64() * 1000.0;
                            return true;
                        }
                    }
                }
            }
            let Some(d) = phonetic.build_double_pinyin_dag(&req.raw, &slots) else {
                return false;
            };
            if (user_bitmap & FUZZY_MASK_11) != 0 {
                phonetic.expand_dag_fuzzy_parallel(d, user_bitmap, max_nodes)
            } else {
                d
            }
        } else {
            let allow_typo = ((user_bitmap >> BIT_TYPO_1EDIT) & 1) != 0;
            let (dag_opt, _tier) = phonetic.build_inference_dag_with_options(
                &req.raw,
                partial_tail_enabled,
                abbr_enabled,
                allow_typo,
                max_nodes,
            );
            let Some(d) = dag_opt else {
                return false;
            };
            if (user_bitmap & FUZZY_MASK_11) != 0 {
                phonetic.expand_dag_fuzzy_parallel(d, user_bitmap, max_nodes)
            } else {
                d
            }
        }
    };

    out.dag_tier = Some(dag.tier.as_str());
    out.dag_nodes = dag.len();

    let budget = super::decode::primary_decode_budget();
    let raw_lower = req.raw.to_ascii_lowercase();
    let deep_override = if !has_pins {
        super::decode::resolve_tab_deep_search_override(req, cfg, model)
    } else {
        None
    };
    let (eff_beam, eff_prune_gap) = deep_override.unwrap_or((model.beam_width(), model.beam_prune_gap()));
    let lru_flags_fp = build_dag_lru_flags_fp(
        abbr_enabled,
        partial_tail_enabled,
        user_bitmap,
        eff_beam,
        eff_prune_gap,
    );

    // 2. 依次查询会话精确缓存 -> 全局跨句 LRU 缓存；存在 pinned_spans、矩阵请求缺 margin 或首次 Tab 深搜时绕过窄束缓存
    let session_exact = if !has_pins {
        session.find_complete_exact(
            req.seg_start,
            &req.raw,
            active_scheme,
            &req.confirmed,
            ctx_hash,
        )
    } else {
        None
    };
    let prev_narrow_backup = if deep_override.is_some()
        && session_exact.is_some_and(|e| !e.beam_expanded)
    {
        session_exact.map(|e| (e.hypotheses.clone(), e.paths.clone(), e.char_margins.clone()))
    } else {
        None
    };
    let cached_hit = session_exact.filter(|e| {
        (!req.want_matrix || e.char_margins.len() == e.hypotheses.len())
            && (deep_override.is_none() || e.beam_expanded)
    });
    let (mut hypotheses, mut final_paths, mut char_margins_by_hyp, was_session_hit, was_lru_hit) =
        if let Some(hit) = cached_hit {
            (
                hit.hypotheses.clone(),
                hit.paths.clone(),
                hit.char_margins.clone(),
                true,
                false,
            )
        } else if !no_cache
            && !has_pins
            && let Some(lru_hit) = lru
                .get_dag(lru_flags_fp, ctx_hash, active_scheme, &raw_lower)
                .filter(|v| !req.want_matrix || v.char_margins.len() == v.hypotheses.len())
        {
            out.ran_neural = true;
            if lru_hit.dag_tier.is_some() {
                out.dag_tier = lru_hit.dag_tier;
            }
            if lru_hit.dag_nodes > 0 {
                out.dag_nodes = lru_hit.dag_nodes;
            }
            let shifted = shift_paths_offset(&lru_hit.rel_paths, req.seg_start as isize);
            (lru_hit.hypotheses, shifted, lru_hit.char_margins, false, true)
        } else {
            out.ran_neural = true;
            out.all_cache_hit = false;
            let res = if has_pins {
                model.predict_dag_constrained(
                    req.session,
                    effective_ctx,
                    &dag,
                    user_bitmap,
                    None,
                    &req.pinned_spans,
                    || is_cancelled() || received_at.elapsed() > budget,
                )
            } else if let Some((bw, gap)) = deep_override {
                model.predict_dag_with_options(
                    req.session,
                    effective_ctx,
                    &dag,
                    user_bitmap,
                    Some(bw),
                    Some(gap),
                    None,
                    || is_cancelled() || received_at.elapsed() > budget,
                )
            } else {
                model.predict_dag_with_context(
                    req.session,
                    effective_ctx,
                    &dag,
                    user_bitmap,
                    None,
                    None,
                    || is_cancelled() || received_at.elapsed() > budget,
                )
            };
            match res {
                Ok(dag_out) => {
                    out.beam_steps_total += dag_out.beam_steps_total;
                    out.beam_steps_pruned += dag_out.beam_steps_pruned;
                    let margins: Vec<Vec<f32>> = dag_out
                        .segments_by_hyp
                        .iter()
                        .map(|segs| segs.iter().map(|s| s.margin).collect())
                        .collect();
                    let paths: Vec<Vec<ParsedSyllable>> = dag_out
                        .segments_by_hyp
                        .iter()
                        .map(|segs| dag_segments_to_parsed_path(&req.raw, req.seg_start, segs, lex))
                        .collect();
                    (dag_out.hypotheses, paths, margins, false, false)
                }
                Err(_) => (Vec::new(), Vec::new(), Vec::new(), false, false),
            }
        };

    // Tab 宽束深搜后锚定原常规首选在下标 0，超时/取消时平滑回退到常规缓存避免弹窗闪烁
    let mut deep_fell_back_to_narrow = false;
    if deep_override.is_some() && !was_session_hit {
        if hypotheses.is_empty() {
            if let Some((nh, np, nm)) = prev_narrow_backup {
                hypotheses = nh;
                final_paths = np;
                char_margins_by_hyp = nm;
                deep_fell_back_to_narrow = true;
            }
        } else if let Some((nh, np, nm)) = prev_narrow_backup
            && let (Some(h0), Some(p0)) = (nh.into_iter().next(), np.into_iter().next())
        {
            let m0 = nm.into_iter().next().unwrap_or_default();
            super::decode::anchor_expanded_dag_results(
                Some((h0, p0, m0)),
                &mut hypotheses,
                &mut final_paths,
                &mut char_margins_by_hyp,
            );
        }
    }

    // 若偶发超时无结果，回退至本句最长已缓存前缀防弹窗闪烁
    let mut final_end = target_end;
    let mut fallback_partial = false;
    if hypotheses.is_empty() {
        if !has_pins
            && let Some(fb) = session.find_complete_longest_prefix(
                req.seg_start,
                &req.raw,
                active_scheme,
                &req.confirmed,
                ctx_hash,
            )
        {
            hypotheses = fb.hypotheses.clone();
            final_paths = fb.paths.clone();
            let margins_aligned = fb
                .char_margins
                .first()
                .zip(fb.paths.first())
                .is_some_and(|(m, p)| m.len() == p.len());
            char_margins_by_hyp = if margins_aligned {
                fb.char_margins.clone()
            } else {
                Vec::new()
            };
            final_end = req.seg_start + fb.seg_raw.len();
            fallback_partial = true;
        } else {
            return false;
        }
    } else if !no_cache && !has_pins {
        if !was_session_hit && !deep_fell_back_to_narrow {
            session.record_complete_with_margins(
                req.seg_start,
                &req.raw,
                active_scheme,
                &req.confirmed,
                ctx_hash,
                final_paths.clone(),
                hypotheses.clone(),
                char_margins_by_hyp.clone(),
                deep_override.is_some(),
            );
            if req.seg_start == 0 {
                session.full_raw = req.raw.clone();
                session.full_scheme = active_scheme.to_owned();
                session.full_ctx_hash = ctx_hash;
                session.full_hypotheses = hypotheses.clone();
            }
        }
        if !was_session_hit && !was_lru_hit && !deep_fell_back_to_narrow && !is_cancelled() {
            lru.insert_dag(
                lru_flags_fp,
                ctx_hash,
                active_scheme,
                &raw_lower,
                DagLruValue {
                    hypotheses: hypotheses.clone(),
                    rel_paths: shift_paths_offset(&final_paths, -(req.seg_start as isize)),
                    char_margins: char_margins_by_hyp.clone(),
                    dag_tier: out.dag_tier,
                    dag_nodes: out.dag_nodes,
                },
            );
        }
    }

    // 仅在 req.want_matrix == true 时按需构建二维多粒度修订矩阵（常规单行打字零开销）
    if req.want_matrix && !hypotheses.is_empty() && !final_paths.is_empty() {
        let top_margins = char_margins_by_hyp
            .first()
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        out.matrix = Some(build_compose_matrix(
            &MatrixBuildInput {
                hypotheses: &hypotheses,
                paths: &final_paths,
                char_margins: top_margins,
                seg_start: req.seg_start,
                pinned_spans: &req.pinned_spans,
                user_bitmap,
                phonetic: model.v21_phonetic(),
                manifest_syllables: &model.manifest.syllables,
                shuangpin_slot_syls: shuangpin_slot_syls.as_ref(),
            },
            lex,
            learning,
            rules,
            cfg,
        ));
    }

    if cfg.trace_capture_active() && !private {
        out.context_trace = Some(model.snapshot_context_trace(req.session, effective_ctx));
    }
    if (cfg.trace_capture_active() && !private) || capture_eval_telemetry {
        out.neural_hypotheses = Some(hypotheses.clone());
    }

    let active_rules = rule_stack.filter(|rs| !rs.is_empty());
    let orp_env = active_rules.map(|_| build_orp_runtime_env(req, cfg, active_scheme, private));
    let fin_syls: Vec<String> = final_paths
        .first()
        .map(|p| p.iter().map(|s| s.pinyin.clone()).collect())
        .unwrap_or_default();
    let orp_seg_out = if let (Some(rs), Some(env)) = (active_rules, orp_env.as_ref()) {
        rs.run_on_segment(
            env,
            &OrpSegmentInput {
                raw: req.raw.clone(),
                syllables: fin_syls.clone(),
                partial_tail: String::new(),
                is_shuangpin: is_double_pinyin,
            },
            lexicon_stack.cloned(),
        )
    } else {
        OrpSegmentOutput::default()
    };
    let orp_direct_cands: Vec<ComposedCandidate> = orp_seg_out
        .direct_candidates
        .iter()
        .map(|dc| ComposedCandidate {
            text: dc.text.clone(),
            comment: dc.comment.clone(),
            preedit: if fin_syls.is_empty() {
                req.raw.clone()
            } else {
                fin_syls.join(" ")
            },
            start: req.seg_start,
            end: final_end,
            source: "otoha_rule".into(),
            underline_bytes: 0,
            canonical_text: None,
            learned_pinyin_key: None,
            learned_word: None,
            punctuated_text: None,
        })
        .collect();

    let is_single_char_result = !fallback_partial
        && final_paths.first().is_some_and(|p| p.len() == 1)
        && hypotheses.first().is_some_and(|h| h.text.chars().count() == 1);

    if is_single_char_result {
        // 单字输出：用户短语 -> ORP 直接候选 -> 神经 Top-K 单字置顶 -> OLEX 词库补全其余同音单字
        let mut seen: HashSet<String> = HashSet::new();
        for c in std::mem::take(user_head) {
            if seen.insert(c.text.clone()) {
                out.candidates.push(c);
            }
        }
        for dc in orp_direct_cands {
            if seen.insert(dc.text.clone()) {
                out.candidates.push(dc);
            }
        }
        let primary_path = &final_paths[0];
        let preedit_str = primary_path[0].pinyin.clone();
        for h in &hypotheses {
            if seen.insert(h.text.clone()) {
                out.candidates.push(ComposedCandidate {
                    text: h.text.clone(),
                    comment: String::new(),
                    preedit: preedit_str.clone(),
                    start: req.seg_start,
                    end: final_end,
                    source: "otoha_neural".into(),
                    underline_bytes: 0,
                    canonical_text: None,
                    learned_pinyin_key: None,
                    learned_word: None,
                    punctuated_text: None,
                });
            }
        }
        if primary_path[0].lex_id != 0 {
            for e in lex.query_single_chars(primary_path[0].lex_id, 60) {
                if !rules.is_blocked(std::slice::from_ref(&preedit_str), &e.text)
                    && seen.insert(e.text.clone())
                {
                    out.candidates.push(ComposedCandidate {
                        text: e.text,
                        comment: String::new(),
                        preedit: preedit_str.clone(),
                        start: req.seg_start,
                        end: final_end,
                        source: "otoha_lex".into(),
                        underline_bytes: 0,
                        canonical_text: None,
                        learned_pinyin_key: None,
                        learned_word: None,
                        punctuated_text: None,
                    });
                }
            }
        }
        for tc in std::mem::take(tool_cands) {
            if seen.insert(tc.text.clone()) {
                out.candidates.push(ComposedCandidate {
                    text: tc.text,
                    comment: tc.comment,
                    preedit: tc.preedit,
                    start: 0,
                    end: req.raw.len(),
                    source: "otoha_tool".into(),
                    underline_bytes: 0,
                    canonical_text: None,
                    learned_pinyin_key: None,
                    learned_word: None,
                    punctuated_text: None,
                });
            }
        }
        apply_s2t_if_enabled(&mut out.candidates, cfg, lex);
        if lex.has_external_olp() {
            apply_olp_emoji_overlay(&mut out.candidates, cfg, lex);
        }
        if let (Some(rs), Some(env)) = (active_rules, orp_env.as_ref()) {
            out.candidates = apply_orp_candidates_hook(
                std::mem::take(&mut out.candidates),
                rs,
                env,
                &req.raw,
                &fin_syls,
                "",
                &orp_seg_out.request_tags,
                lexicon_stack.cloned(),
                req.seg_start,
                final_end,
            );
        }
        let expand_dp = is_double_pinyin && cfg.double_pinyin_preedit_mode != "compact";
        let (dp, prev_cut) =
            format_preedit_display(&req.raw, req.seg_start, expand_dp, primary_path, "");
        out.display_preedit = Some(dp);
        out.prev_syllable_cut = Some(prev_cut);
    } else {
        let decode = DecodeResult {
            hypotheses,
            final_paths,
            final_end,
            fallback_partial,
        };
        let second_sentence_margin = model.resolve_second_sentence_margin(cfg);
        let empty_raw_tokens: Vec<String> = Vec::new();
        finalize_composed_outcome(
            req,
            cfg,
            second_sentence_margin,
            is_double_pinyin,
            false,
            &empty_raw_tokens,
            target_end,
            &decode,
            std::mem::take(user_head),
            std::mem::take(tool_cands),
            lex,
            rules,
            policy,
            learning,
            out,
        );
        if lex.has_external_olp() && !decode.final_paths.is_empty() {
            apply_olp_emoji_overlay(&mut out.candidates, cfg, lex);
        }
        if !orp_direct_cands.is_empty() {
            let mut seen: HashSet<String> =
                out.candidates.iter().map(|c| c.text.clone()).collect();
            let user_prefix = out
                .candidates
                .iter()
                .take_while(|c| c.source == "otoha_user")
                .count();
            let mut idx = user_prefix;
            for dc in orp_direct_cands {
                if seen.insert(dc.text.clone()) {
                    out.candidates.insert(idx, dc);
                    idx += 1;
                }
            }
        }
        if let (Some(rs), Some(env)) = (active_rules, orp_env.as_ref()) {
            out.candidates = apply_orp_candidates_hook(
                std::mem::take(&mut out.candidates),
                rs,
                env,
                &req.raw,
                &fin_syls,
                "",
                &orp_seg_out.request_tags,
                lexicon_stack.cloned(),
                req.seg_start,
                decode.final_end,
            );
        }
    }

    if matches!(
        dag.tier,
        DagBuildTier::TailAbbr | DagBuildTier::DoublePinyinTailAbbr
    ) {
        out.is_partial = true;
    }
    out.compute_ms = start.elapsed().as_secs_f64() * 1000.0;
    true
}

/// 判定单字节输入是否跳过 V2.1 DAG 走词库快路径（显式请求矩阵时禁止跳过）。
#[inline]
fn should_skip_v21_single_byte_fast_path(
    raw_len: usize,
    capture_eval_telemetry: bool,
    want_matrix: bool,
    is_double_pinyin: bool,
    has_ctx: bool,
    user_bitmap: u16,
) -> bool {
    raw_len == 1
        && !capture_eval_telemetry
        && !want_matrix
        && (is_double_pinyin || (!has_ctx && user_bitmap == 0))
}

/// 构建双拼槽位候选映射，吸收槽间显式 `'` 到前槽 `end`，与 `build_double_pinyin_dag` 严格对齐。
fn build_shuangpin_slot_syls_map(slots: &[DoublePinyinSlot]) -> HashMap<(usize, usize), Vec<String>> {
    let mut map: HashMap<(usize, usize), Vec<String>> = HashMap::with_capacity(slots.len());
    for (i, slot) in slots.iter().enumerate() {
        let end = slots.get(i + 1).map_or(slot.end, |next| next.start);
        map.entry((slot.start, end))
            .or_default()
            .extend(slot.candidates.iter().cloned());
    }
    map
}

#[cfg(test)]
mod tests {
    use super::{build_shuangpin_slot_syls_map, should_skip_v21_single_byte_fast_path};
    use crate::engine::pinyin::DoublePinyinSlot;

    #[test]
    fn shuangpin_slot_map_absorbs_inter_slot_apostrophe() {
        // 模拟 "wo'qu"：槽 0 为 0..2("wo")，槽 1 为 3..5("qu")
        let slots = vec![
            DoublePinyinSlot {
                start: 0,
                end: 2,
                candidates: vec!["wo".into(), "wuo".into()],
                is_abbr: false,
            },
            DoublePinyinSlot {
                start: 3,
                end: 5,
                candidates: vec!["qu".into()],
                is_abbr: false,
            },
        ];
        let map = build_shuangpin_slot_syls_map(&slots);
        assert_eq!(
            map.get(&(0, 3)).map(Vec::as_slice),
            Some(&["wo".to_owned(), "wuo".to_owned()][..])
        );
        assert!(!map.contains_key(&(0, 2)));
        assert_eq!(
            map.get(&(3, 5)).map(Vec::as_slice),
            Some(&["qu".to_owned()][..])
        );
    }

    #[test]
    fn single_byte_fast_path_respects_want_matrix() {
        assert!(should_skip_v21_single_byte_fast_path(1, false, false, false, false, 0));
        assert!(should_skip_v21_single_byte_fast_path(1, false, false, true, true, 0));
        assert!(!should_skip_v21_single_byte_fast_path(1, false, true, false, false, 0));
        assert!(!should_skip_v21_single_byte_fast_path(1, false, true, true, true, 0));
    }
}
