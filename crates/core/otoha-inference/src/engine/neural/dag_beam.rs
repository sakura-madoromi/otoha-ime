//! Otoha V2.1 Syllable-Lattice DAG 约束束搜索与单链/原始串推理接口。
//!
//! 严格对齐 `Otoha-5M/otoha/v2_1/model.py::beam_search_dag_batch`：
//! - 支持标准单链（`DagGraph::from_chain`）、全拼三档级联 DAG（`full / tail_abbr / full_abbr`）与双拼 DAG；
//! - 支持 12-bit `user_bitmap`（11 组模糊音 + 全拼 1-edit 合法邻音展开及 `-2.5` 逐字/节点惩罚，严防 `EDGE_TYPO` 二次展开）；
//! - 支持增量 LCP 前文上下文 KV 缓存、前缀强制解码与返回每条假说对应的逐字切分路径 `segments`。
//!
//! 许可证：GPL-3.0-or-later

use super::{
    Model,
    backend::{DagSeq2SeqBackend, ModelBackend},
    engram::project_lm_head_multi_beam,
    profile::{self, ProfileBucket},
};
use crate::{
    engine::pinyin::v21_dag::{
        DagBuildTier, DagGraph, EDGE_TYPO, ResolvedNodeLegal, V21PhoneticIndex,
    },
    protocol::{Hypothesis, PinnedChunkSpan},
};
use anyhow::{Context, Result, bail, ensure};
use serde::Serialize;
use std::collections::{HashMap, HashSet};

/// 唯一合法字或强制锁定步使用的默认高置信度差值（`top1_logit - top2_logit` 占位）。
pub const DEFAULT_HIGH_MARGIN: f32 = 10.0;

/// DAG 假说中的单字对应切分片段。
#[derive(Debug, Clone, Serialize)]
pub struct DagHypothesisSegment {
    pub node_idx: usize,
    pub syl: String,
    pub start: usize,
    pub end: usize,
    pub edge_type: u8,
    /// 当前解码步合法汉字 logits 的 `top1 - top2` 置信度差值（仅 Rust 内部消费，不改变 CLI JSON 输出）。
    #[serde(skip_serializing)]
    pub margin: f32,
}

/// V2.1 DAG 推理输出（包含假说列表、每条假说的逐字切分轨迹及构图档位）。
#[derive(Debug, Clone)]
pub struct DagPredictOutput {
    pub hypotheses: Vec<Hypothesis>,
    pub segments_by_hyp: Vec<Vec<DagHypothesisSegment>>,
    pub dag_tier: DagBuildTier,
    pub dag_nodes: usize,
    pub beam_steps_total: u64,
    pub beam_steps_pruned: u64,
}

impl DagPredictOutput {
    /// 提取指定假说下标的逐字置信度差值向量。
    pub fn char_margins(&self, hyp_idx: usize) -> Vec<f32> {
        self.segments_by_hyp
            .get(hyp_idx)
            .map(|segs| segs.iter().map(|s| s.margin).collect())
            .unwrap_or_default()
    }
}

#[derive(Debug, Clone)]
struct ResolvedPin {
    rel_start: usize,
    rel_end: usize,
    tids: Vec<usize>,
}

#[inline]
fn skip_apos(bytes: &[u8], mut pos: usize) -> usize {
    while pos < bytes.len() && bytes[pos] == b'\'' {
        pos += 1;
    }
    pos
}

/// 归一化并排序 `pinned_spans`：剔除空文本与越界区间，按 `(rel_start, rel_end)` 排序并去重重叠区间。
fn normalize_pinned_spans(pins: &[PinnedChunkSpan], raw_len: usize) -> Vec<PinnedChunkSpan> {
    let mut cleaned: Vec<PinnedChunkSpan> = pins
        .iter()
        .filter(|p| !p.text.is_empty() && p.rel_start < p.rel_end && p.rel_end <= raw_len)
        .cloned()
        .collect();
    cleaned.sort_by_key(|p| (p.rel_start, p.rel_end, !p.explicit_pin));
    let mut out: Vec<PinnedChunkSpan> = Vec::with_capacity(cleaned.len());
    for p in cleaned {
        if let Some(last) = out.last_mut() {
            if p.rel_start == last.rel_start && p.rel_end == last.rel_end {
                // 同一区间保留显式锁或更新的项
                if p.explicit_pin || !last.explicit_pin {
                    *last = p;
                }
                continue;
            }
            if p.rel_start < last.rel_end {
                // 重叠区间保留更早且已接受的锁定（避免互相冲突）
                continue;
            }
        }
        out.push(p);
    }
    out
}

/// 将 `PinnedChunkSpan` 按模型词表解析为强制 token 序列；返回 `(resolved_pins, had_oov)`。
fn resolve_pins_for_model(
    pins: &[PinnedChunkSpan],
    token_ids: &HashMap<String, usize>,
) -> (Vec<ResolvedPin>, bool) {
    let mut resolved = Vec::with_capacity(pins.len());
    let mut had_oov = false;
    let mut buf = [0u8; 4];
    for p in pins {
        let mut tids = Vec::new();
        let mut ok = true;
        for ch in p.text.chars() {
            let s = ch.encode_utf8(&mut buf);
            match token_ids.get(s).copied() {
                Some(tid) if tid >= 4 => tids.push(tid),
                _ => {
                    ok = false;
                    break;
                }
            }
        }
        if !ok || tids.is_empty() {
            had_oov = true;
        } else {
            resolved.push(ResolvedPin {
                rel_start: p.rel_start,
                rel_end: p.rel_end,
                tids,
            });
        }
    }
    (resolved, had_oov)
}

impl Model {
    /// 当前加载的模型是否为 Otoha V2.1 Syllable-Lattice DAG 架构。
    #[inline]
    pub fn is_v21_dag(&self) -> bool {
        self.backend.is_v21_dag()
    }

    /// 获取 V2.1 音系索引与确定性 DAG 构图器（V2 链式模型返回 `None`）。
    #[inline]
    pub fn v21_phonetic(&self) -> Option<&V21PhoneticIndex> {
        self.v21_phonetic.as_deref()
    }

    /// 返回当前 V2.1 模型推荐的 `typo_logit_penalty`（默认 `-2.5`）。
    pub fn recommended_typo_logit_penalty(&self) -> f32 {
        self.manifest
            .recommended_decoding
            .as_ref()
            .and_then(|r| r.typo_logit_penalty)
            .filter(|v| v.is_finite())
            .unwrap_or(-2.5)
    }

    /// 返回当前 V2.1 模型允许的最大 DAG 节点数上限（默认 `96`）。
    pub fn max_dag_nodes(&self) -> usize {
        self.manifest
            .arch
            .as_ref()
            .map(|a| a.max_dag_nodes)
            .unwrap_or(96)
    }

    /// 模型是否采用并行模糊 DAG 边训练（决定解码器在已展开节点上是否使用自身精确合法字集）。
    pub fn uses_parallel_fuzzy_dag(&self) -> bool {
        self.manifest
            .arch
            .as_ref()
            .is_some_and(|a| a.parallel_fuzzy_dag)
    }

    /// V2.1 原生原始全拼/混拼串推理入口（自动执行三档级联 DAG 构图 + 12-bit 模糊音/1-edit 解码）。
    #[allow(clippy::too_many_arguments)]
    pub fn predict_dag_raw(
        &mut self,
        session_id: u64,
        context_text: Option<&str>,
        raw: &str,
        user_bitmap: u16,
        beam_width_override: Option<usize>,
        prefix: Option<&str>,
        cancelled: impl FnMut() -> bool,
    ) -> Result<DagPredictOutput> {
        let phonetic = self
            .v21_phonetic
            .as_ref()
            .context("当前模型不是 V2.1 DAG 架构")?;
        let allow_typo = ((user_bitmap >> 11) & 1) != 0;
        let max_nodes = self.max_dag_nodes();
        let (dag_opt, tier) = phonetic.build_inference_dag(raw, allow_typo, max_nodes);
        let Some(base_dag) = dag_opt else {
            return Ok(DagPredictOutput {
                hypotheses: Vec::new(),
                segments_by_hyp: Vec::new(),
                dag_tier: tier,
                dag_nodes: 0,
                beam_steps_total: 0,
                beam_steps_pruned: 0,
            });
        };
        let dag = if (user_bitmap & crate::engine::pinyin::FUZZY_MASK_11) != 0 {
            phonetic.expand_dag_fuzzy_parallel(base_dag, user_bitmap, max_nodes)
        } else {
            base_dag
        };
        self.predict_dag_with_context(
            session_id,
            context_text,
            &dag,
            user_bitmap,
            beam_width_override,
            prefix,
            cancelled,
        )
    }

    /// V2.1 已切分单链标准推理入口（供 `infer` 标准测试集与 `predict_with_context` 透明委派）。
    #[allow(clippy::too_many_arguments)]
    pub(super) fn predict_v21_chain(
        &mut self,
        session_id: u64,
        context_text: Option<&str>,
        py: &[String],
        prefix: Option<&str>,
        cancelled: impl FnMut() -> bool,
    ) -> Result<super::PredictOutput> {
        let phonetic = self
            .v21_phonetic
            .as_ref()
            .context("当前模型缺少 V2.1 音系索引")?;
        let mut syl_ids = Vec::with_capacity(py.len());
        for s in py {
            let &id = self
                .syllables
                .get(s)
                .with_context(|| format!("存在模型未知的拼音音节：{s}"))?;
            let uid = id as usize;
            ensure!(
                uid < self.legal_by_id.len() && !self.legal_by_id[uid].is_empty(),
                "音节无对应合法汉字：{s}"
            );
            syl_ids.push(id as u16);
        }
        let dag = phonetic.build_chain_dag(&syl_ids);
        let res = self.predict_dag_with_context(
            session_id,
            context_text,
            &dag,
            0,
            None,
            prefix,
            cancelled,
        )?;
        Ok(super::PredictOutput {
            hypotheses: res.hypotheses,
            beam_steps_total: res.beam_steps_total,
            beam_steps_pruned: res.beam_steps_pruned,
        })
    }

    /// V2.1 核心 DAG 约束束搜索入口（复用会话级增量 LCP 前文 KV 缓存与 DAG 编码器缓存）。
    #[allow(clippy::too_many_arguments)]
    pub fn predict_dag_with_context(
        &mut self,
        session_id: u64,
        context_text: Option<&str>,
        dag: &DagGraph,
        user_bitmap: u16,
        beam_width_override: Option<usize>,
        prefix: Option<&str>,
        cancelled: impl FnMut() -> bool,
    ) -> Result<DagPredictOutput> {
        self.predict_dag_inner(
            session_id,
            context_text,
            dag,
            user_bitmap,
            beam_width_override,
            None,
            prefix,
            &[],
            cancelled,
        )
    }

    /// V2.1 核心 DAG 约束束搜索扩展入口（支持按次覆写束宽与剪枝门限，供 Tab 宽束深搜复用编码器缓存）。
    #[allow(clippy::too_many_arguments)]
    pub fn predict_dag_with_options(
        &mut self,
        session_id: u64,
        context_text: Option<&str>,
        dag: &DagGraph,
        user_bitmap: u16,
        beam_width_override: Option<usize>,
        prune_gap_override: Option<f32>,
        prefix: Option<&str>,
        cancelled: impl FnMut() -> bool,
    ) -> Result<DagPredictOutput> {
        self.predict_dag_inner(
            session_id,
            context_text,
            dag,
            user_bitmap,
            beam_width_override,
            prune_gap_override,
            prefix,
            &[],
            cancelled,
        )
    }

    /// V2.1「锁左刷右」约束重预测入口：
    /// - 连续锁定的左侧前缀直接 Teacher-Force 推进 Decoder（零左侧漂移）；
    /// - 右侧未锁区间正常 Beam Search，命中右侧 `explicit_pin` 区间时仅放行锁定汉字转移；
    /// - 若出现极端音节切分边界不兼容或词表外字符，安全回退为锁定片段拼接 + 未锁区间分段解码。
    #[allow(clippy::too_many_arguments)]
    pub fn predict_dag_constrained(
        &mut self,
        session_id: u64,
        context_text: Option<&str>,
        dag: &DagGraph,
        user_bitmap: u16,
        beam_width_override: Option<usize>,
        pinned_spans: &[PinnedChunkSpan],
        cancelled: impl FnMut() -> bool,
    ) -> Result<DagPredictOutput> {
        if pinned_spans.is_empty() {
            return self.predict_dag_inner(
                session_id,
                context_text,
                dag,
                user_bitmap,
                beam_width_override,
                None,
                None,
                &[],
                cancelled,
            );
        }
        self.predict_dag_inner(
            session_id,
            context_text,
            dag,
            user_bitmap,
            beam_width_override,
            None,
            None,
            pinned_spans,
            cancelled,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn predict_dag_inner(
        &mut self,
        session_id: u64,
        context_text: Option<&str>,
        dag: &DagGraph,
        user_bitmap: u16,
        beam_width_override: Option<usize>,
        prune_gap_override: Option<f32>,
        prefix: Option<&str>,
        pinned_spans: &[PinnedChunkSpan],
        mut cancelled: impl FnMut() -> bool,
    ) -> Result<DagPredictOutput> {
        if dag.is_empty() {
            return Ok(DagPredictOutput {
                hypotheses: Vec::new(),
                segments_by_hyp: Vec::new(),
                dag_tier: dag.tier,
                dag_nodes: 0,
                beam_steps_total: 0,
                beam_steps_pruned: 0,
            });
        }
        let m = dag.len();
        let hidden = self.manifest.config.hidden;
        let k_beam = beam_width_override
            .unwrap_or(self.beam_width)
            .clamp(1, 16);
        let effective_prune_gap = prune_gap_override
            .filter(|v| v.is_finite())
            .map(|v| v.clamp(0.0, 20.0))
            .unwrap_or(self.beam_prune_gap);
        let typo_penalty = self.recommended_typo_logit_penalty();
        let use_frontier = self
            .manifest
            .arch
            .as_ref()
            .is_some_and(|a| a.decoder.frontier_pool);

        // 解析可选前缀强制汉字序列
        let mut prefix_tokens: Vec<usize> = Vec::new();
        if let Some(pref) = prefix {
            let mut buf = [0u8; 4];
            for ch in pref.chars() {
                let s = ch.encode_utf8(&mut buf);
                let tid = self
                    .token_ids
                    .get(s)
                    .copied()
                    .context("前缀汉字不在模型词表中")?;
                prefix_tokens.push(tid);
            }
        }

        // 归一化并解析二维矩阵锁定约束
        let raw_len = dag.ends.iter().copied().max().unwrap_or(0) as usize;
        let norm_pins = if pinned_spans.is_empty() {
            Vec::new()
        } else {
            normalize_pinned_spans(pinned_spans, raw_len.max(dag.raw.len()))
        };
        let has_pins = !norm_pins.is_empty();
        let (resolved_pins, had_oov_pin) = if has_pins {
            resolve_pins_for_model(&norm_pins, &self.token_ids)
        } else {
            (Vec::new(), false)
        };
        if has_pins && had_oov_pin {
            return self.fallback_pinned_decode(
                session_id,
                context_text,
                dag,
                user_bitmap,
                beam_width_override,
                &norm_pins,
                &mut cancelled,
            );
        }

        // 1. 预索引合法出边表与按 (syl_id, edge_type) 去重缓存的合法字集
        let phonetic = self
            .v21_phonetic
            .as_ref()
            .context("当前模型缺少 V2.1 音系索引")?;
        let raw_bytes = dag.raw.as_bytes();
        let mut out_edges_map: HashMap<usize, Vec<usize>> = HashMap::new();
        let mut legal_cache: HashMap<(u16, u8), usize> = HashMap::new();
        let mut legal_pool: Vec<ResolvedNodeLegal> = Vec::new();
        let mut node_legal_idx: Vec<usize> = Vec::with_capacity(m);
        let mut node_edge_pen: Vec<f32> = Vec::with_capacity(m);
        let legal_bitmap = if dag.fuzzy_parallel_expanded && self.uses_parallel_fuzzy_dag() {
            user_bitmap & (1u16 << crate::engine::pinyin::BIT_TYPO_1EDIT)
        } else {
            user_bitmap
        };
        for i in 0..m {
            out_edges_map
                .entry(dag.starts[i] as usize)
                .or_default()
                .push(i);
            let sid = dag.node_ids[i];
            let et = dag.edge_types[i];
            let lidx = *legal_cache.entry((sid, et)).or_insert_with(|| {
                let resolved = phonetic.resolve_node_legal(
                    sid as usize,
                    et,
                    legal_bitmap,
                    &self.legal_by_id,
                    typo_penalty,
                );
                let idx = legal_pool.len();
                legal_pool.push(resolved);
                idx
            });
            node_legal_idx.push(lidx);
            node_edge_pen.push(if et == EDGE_TYPO { typo_penalty } else { 0.0 });
        }
        // 严格单链（全图最大出度 <= 1，含单链评测与无切分歧义全拼/无重码双拼）在开启在线剪枝时收窄 active_cap = k_beam；
        // 非单链开启剪枝时将活跃束上限压在 24 以内控制 Tab 深搜尾延迟；关闭剪枝（0.0）时保持 k_beam * 2 与 PyTorch 逐位对齐。
        let is_strict_chain = out_edges_map.values().all(|oe| oe.len() <= 1);
        let active_cap = if is_strict_chain && effective_prune_gap > 0.0 {
            k_beam
        } else if effective_prune_gap > 0.0 {
            (k_beam * 2).min(24).max(k_beam)
        } else {
            (k_beam * 2).max(k_beam)
        };

        // 2. 更新/复用会话级前文增量 KV
        let ctx_hash = self.context_hash(context_text);
        let t_ctx = profile::start_timer();
        let prepared_ctx = if let Some(ref mut ctx_rt) = self.context_runtime {
            Some(ctx_rt.prepare_session_context(session_id, context_text, &self.lm_head)?)
        } else {
            None
        };
        profile::record(ProfileBucket::ContextEnc, t_ctx);

        let ModelBackend::DagV21(ref mut dag_backend) = self.backend else {
            bail!("当前模型不是 V2.1 DAG 后端");
        };
        dag_backend.ensure_beam_capacity(active_cap);

        struct DagBurstGuard<'a>(&'a mut dyn DagSeq2SeqBackend);
        impl<'a> DagBurstGuard<'a> {
            fn enter(b: &'a mut dyn DagSeq2SeqBackend) -> Self {
                b.begin_inference_burst();
                Self(b)
            }
        }
        impl Drop for DagBurstGuard<'_> {
            fn drop(&mut self) {
                self.0.end_inference_burst();
            }
        }
        let guard = DagBurstGuard::enter(&mut **dag_backend);

        // 3. DAG 编码器前向（命中会话级缓存时 100% 跳过 Encoder 计算）
        let t_enc = profile::start_timer();
        let enc_ctx_arg = prepared_ctx.as_ref().map(|p| (p.enc_kvs, p.ctx_slots));
        let _enc_hit = guard.0.encode_dag_cached(
            self.simd_arch,
            session_id,
            ctx_hash,
            dag,
            user_bitmap,
            enc_ctx_arg,
        )?;
        profile::record(ProfileBucket::EncTotal, t_enc);

        // 4. DAG 约束束搜索（逐位对齐 PyTorch beam_search_dag_batch，支持逐字 margin 与锁定约束）
        let max_steps = (raw_len + 8).max(66);
        struct ActiveBeam {
            score: f32,
            pos: usize,
            prev_tok: usize,
            prev2_tok: usize,
            tokens: Vec<usize>,
            nodes: Vec<usize>,
            char_margins: Vec<f32>,
            pin_idx: Option<usize>,
            pin_char_idx: usize,
        }
        struct FinishedBeam {
            score: f32,
            tokens: Vec<usize>,
            nodes: Vec<usize>,
            char_margins: Vec<f32>,
        }
        let start0 = dag.starts[0] as usize;
        let mut beams: Vec<ActiveBeam> = vec![ActiveBeam {
            score: 0.0,
            pos: start0,
            prev_tok: 1, // <bos>
            prev2_tok: 0,
            tokens: Vec::new(),
            nodes: Vec::new(),
            char_margins: Vec::new(),
            pin_idx: None,
            pin_char_idx: 0,
        }];
        let mut finished: Vec<FinishedBeam> = Vec::new();
        let mut shared_kv_len = 0usize;
        let mut beam_steps_total = 0u64;
        let mut beam_steps_pruned = 0u64;

        let find_starting_pin = |pos: usize| -> Option<usize> {
            let p_eff = skip_apos(raw_bytes, pos);
            resolved_pins.iter().position(|pin| {
                pin.rel_start == pos || skip_apos(raw_bytes, pin.rel_start) == p_eff
            })
        };
        let next_pin_start_after = |pos: usize| -> Option<usize> {
            let p_eff = skip_apos(raw_bytes, pos);
            resolved_pins
                .iter()
                .filter(|pin| skip_apos(raw_bytes, pin.rel_start) > p_eff)
                .map(|pin| pin.rel_start)
                .min()
        };

        let mut prev_tokens_buf: Vec<usize> = Vec::with_capacity(active_cap);
        let mut prev2_tokens_buf: Vec<usize> = Vec::with_capacity(active_cap);
        let mut cursor_pos_buf: Vec<usize> = Vec::with_capacity(active_cap);
        let mut q_pos_buf: Vec<usize> = Vec::with_capacity(active_cap);
        let mut all_pair_bi: Vec<usize> = Vec::new();
        let mut all_pair_ni: Vec<usize> = Vec::new();
        let mut pair_bi: Vec<usize> = Vec::new();
        let mut pair_ni: Vec<usize> = Vec::new();
        let mut pair_edge_lps: Vec<f32> = Vec::new();
        let mut pair_base_sc: Vec<f32> = Vec::new();
        let mut lm_order: Vec<usize> = Vec::new();
        let mut lm_feat_buf: Vec<f32> = Vec::new();
        let mut lm_logits: Vec<f32> = Vec::new();
        let mut lm_lse: Vec<f32> = Vec::new();
        let mut top_buf: Vec<(f32, usize)> = Vec::new();

        for step in 0..max_steps {
            ensure!(!cancelled(), "cancelled or timed out");
            if beams.is_empty() {
                break;
            }

            // 分流已达终点的束并过滤死端
            let mut live_indices: Vec<usize> = Vec::with_capacity(beams.len());
            for (bi, b) in beams.iter().enumerate() {
                if b.pos >= raw_len {
                    // 仅接受已完全走完所有强制锁定的终点束
                    if b.pin_idx.is_none() {
                        finished.push(FinishedBeam {
                            score: b.score,
                            tokens: b.tokens.clone(),
                            nodes: b.nodes.clone(),
                            char_margins: b.char_margins.clone(),
                        });
                    }
                } else if out_edges_map.get(&b.pos).is_some_and(|oe| !oe.is_empty()) {
                    live_indices.push(bi);
                }
            }
            if live_indices.is_empty() {
                break;
            }

            if live_indices.len() != beams.len() {
                let prev_w = beams.len();
                if step > 0 {
                    let t_re = profile::start_timer();
                    guard
                        .0
                        .reorder_decode_cache(&live_indices, prev_w, step, shared_kv_len)?;
                    profile::record(ProfileBucket::DecReorder, t_re);
                }
                let mut next_b = Vec::with_capacity(live_indices.len());
                for &idx in &live_indices {
                    let b = &beams[idx];
                    next_b.push(ActiveBeam {
                        score: b.score,
                        pos: b.pos,
                        prev_tok: b.prev_tok,
                        prev2_tok: b.prev2_tok,
                        tokens: b.tokens.clone(),
                        nodes: b.nodes.clone(),
                        char_margins: b.char_margins.clone(),
                        pin_idx: b.pin_idx,
                        pin_char_idx: b.pin_char_idx,
                    });
                }
                beams = next_b;
            }

            // 若自由束刚好抵达某个锁定区间的起点，切换进入该锁定状态
            if has_pins {
                for b in &mut beams {
                    if b.pin_idx.is_none()
                        && let Some(pi) = find_starting_pin(b.pos)
                    {
                        b.pin_idx = Some(pi);
                        b.pin_char_idx = 0;
                    }
                }
            }

            let n_act = beams.len();
            prev_tokens_buf.clear();
            prev2_tokens_buf.clear();
            cursor_pos_buf.clear();
            q_pos_buf.clear();
            let mut live_oe: Vec<&[usize]> = Vec::with_capacity(n_act);
            all_pair_bi.clear();
            all_pair_ni.clear();

            for (bi, b) in beams.iter().enumerate() {
                let oe = out_edges_map[&b.pos].as_slice();
                live_oe.push(oe);
                prev_tokens_buf.push(b.prev_tok);
                prev2_tokens_buf.push(b.prev2_tok);
                cursor_pos_buf.push(b.pos);
                q_pos_buf.push(if use_frontier {
                    dag.topo_depth[oe[0]] as usize
                } else {
                    step
                });
                for &ni in oe {
                    all_pair_bi.push(bi);
                    all_pair_ni.push(ni);
                }
            }

            // 4a. 解码器主干仅按活跃束数 n_act 跑 1 次
            let dec_ctx_arg = prepared_ctx.as_ref().map(|p| (p.dec_kvs, p.ctx_slots));
            let t_dec = profile::start_timer();
            guard.0.decode_backbone_step(
                self.simd_arch,
                &prev_tokens_buf,
                &prev2_tokens_buf,
                &cursor_pos_buf,
                &q_pos_buf,
                &live_oe,
                step,
                shared_kv_len,
                dag,
                &self.lm_head,
                dec_ctx_arg,
            )?;

            // 4b. 阶段 1：指针选路打分（零堆分配 SIMD 点积）
            guard.0.score_edges(
                self.simd_arch,
                &live_oe,
                &all_pair_bi,
                &mut pair_edge_lps,
            )?;

            let forced_tok = prefix_tokens.get(step).copied();
            struct NextCand {
                score: f32,
                pos: usize,
                prev_tok: usize,
                prev2_tok: usize,
                parent_bi: usize,
                tokens: Vec<usize>,
                nodes: Vec<usize>,
                char_margins: Vec<f32>,
                pin_idx: Option<usize>,
                pin_char_idx: usize,
            }
            let mut next_active: Vec<NextCand> = Vec::new();

            // 前缀强制解码时无需运行 LateNodeFusion 与 LM Head，直接推进合法边
            if let Some(ft) = forced_tok {
                profile::record(ProfileBucket::DecTotal, t_dec);
                for p_i in 0..all_pair_bi.len() {
                    let bi = all_pair_bi[p_i];
                    let ni = all_pair_ni[p_i];
                    let legal = &legal_pool[node_legal_idx[ni]];
                    if !legal.token_ids.contains(&ft) {
                        continue;
                    }
                    let base_sc = beams[bi].score + pair_edge_lps[p_i] + node_edge_pen[ni];
                    let end_pos = dag.ends[ni] as usize;
                    let mut toks_new = beams[bi].tokens.clone();
                    toks_new.push(ft);
                    let mut nodes_new = beams[bi].nodes.clone();
                    nodes_new.push(ni);
                    let mut margins_new = beams[bi].char_margins.clone();
                    margins_new.push(DEFAULT_HIGH_MARGIN);
                    if end_pos >= raw_len {
                        finished.push(FinishedBeam {
                            score: base_sc,
                            tokens: toks_new,
                            nodes: nodes_new,
                            char_margins: margins_new,
                        });
                    } else {
                        next_active.push(NextCand {
                            score: base_sc,
                            pos: end_pos,
                            prev_tok: ft,
                            prev2_tok: beams[bi].prev_tok,
                            parent_bi: bi,
                            tokens: toks_new,
                            nodes: nodes_new,
                            char_margins: margins_new,
                            pin_idx: None,
                            pin_char_idx: 0,
                        });
                    }
                }
            } else {
                // 将边按“锁定强制转移”与“自由 Beam 转移”分流；强制转移跳过 LateNodeFusion 与 LM Head
                pair_bi.clear();
                pair_ni.clear();
                pair_base_sc.clear();
                let mut best_upper = f32::NEG_INFINITY;

                for p_i in 0..all_pair_bi.len() {
                    let bi = all_pair_bi[p_i];
                    let ni = all_pair_ni[p_i];
                    let end_pos = dag.ends[ni] as usize;
                    let sc = beams[bi].score + pair_edge_lps[p_i] + node_edge_pen[ni];
                    let legal = &legal_pool[node_legal_idx[ni]];

                    if has_pins && let Some(pi) = beams[bi].pin_idx {
                        let pin = &resolved_pins[pi];
                        let j = beams[bi].pin_char_idx;
                        let ft = pin.tids[j];
                        if !legal.token_ids.contains(&ft) {
                            continue;
                        }
                        let is_last = j + 1 == pin.tids.len();
                        let end_eff = skip_apos(raw_bytes, end_pos);
                        let pin_end_eff = skip_apos(raw_bytes, pin.rel_end);
                        let span_ok = if is_last {
                            end_pos == pin.rel_end || end_eff == pin_end_eff
                        } else {
                            end_eff < pin_end_eff
                        };
                        if !span_ok {
                            continue;
                        }
                        let (next_pin_idx, next_pin_char) = if is_last {
                            (None, 0)
                        } else {
                            (Some(pi), j + 1)
                        };
                        let mut toks_new = beams[bi].tokens.clone();
                        toks_new.push(ft);
                        let mut nodes_new = beams[bi].nodes.clone();
                        nodes_new.push(ni);
                        let mut margins_new = beams[bi].char_margins.clone();
                        margins_new.push(DEFAULT_HIGH_MARGIN);
                        if end_pos >= raw_len {
                            if next_pin_idx.is_none() {
                                finished.push(FinishedBeam {
                                    score: sc,
                                    tokens: toks_new,
                                    nodes: nodes_new,
                                    char_margins: margins_new,
                                });
                            }
                        } else {
                            next_active.push(NextCand {
                                score: sc,
                                pos: end_pos,
                                prev_tok: ft,
                                prev2_tok: beams[bi].prev_tok,
                                parent_bi: bi,
                                tokens: toks_new,
                                nodes: nodes_new,
                                char_margins: margins_new,
                                pin_idx: next_pin_idx,
                                pin_char_idx: next_pin_char,
                            });
                        }
                        continue;
                    }

                    // 自由束禁止跨过右侧显式锁定区间的起始字节
                    if has_pins
                        && let Some(nps) = next_pin_start_after(beams[bi].pos)
                        && skip_apos(raw_bytes, end_pos) > skip_apos(raw_bytes, nps)
                    {
                        continue;
                    }

                    pair_bi.push(bi);
                    pair_ni.push(ni);
                    pair_base_sc.push(sc);
                    if sc > best_upper && !legal.token_ids.is_empty() {
                        best_upper = sc;
                    }
                }

                if !pair_bi.is_empty() {
                    // 在线模式（effective_prune_gap > 0 且无锁定约束）下于 LateNodeFusion + LM Head 之前过滤极低概率死边
                    if !has_pins
                        && effective_prune_gap > 0.0
                        && pair_bi.len() > 1
                        && best_upper.is_finite()
                    {
                        let edge_floor = best_upper - (effective_prune_gap + 6.0).max(10.0);
                        let mut w = 0usize;
                        for p_i in 0..pair_bi.len() {
                            let ni = pair_ni[p_i];
                            if !legal_pool[node_legal_idx[ni]].token_ids.is_empty()
                                && pair_base_sc[p_i] >= edge_floor
                            {
                                pair_bi[w] = pair_bi[p_i];
                                pair_ni[w] = ni;
                                pair_base_sc[w] = pair_base_sc[p_i];
                                w += 1;
                            }
                        }
                        pair_bi.truncate(w);
                        pair_ni.truncate(w);
                        pair_base_sc.truncate(w);
                    }

                    // 4b. 阶段 2：仅对存活自由边执行跨模态 Engram + LateNodeFusion + decoder_norm
                    let pair_feats = guard.0.fuse_pairs(
                        self.simd_arch,
                        &pair_bi,
                        &pair_ni,
                        &prev_tokens_buf,
                        dag,
                    )?;
                    profile::record(ProfileBucket::DecTotal, t_dec);

                    // 4c. 按 node_legal_idx 分组批处理稀疏合法字 LM Head 投影（激活 dot3_simd / dot2_simd 权重行共享）
                    let t_lm = profile::start_timer();
                    let n_surv = pair_bi.len();
                    lm_order.clear();
                    for p_i in 0..n_surv {
                        if !legal_pool[node_legal_idx[pair_ni[p_i]]].token_ids.is_empty() {
                            lm_order.push(p_i);
                        }
                    }
                    if lm_order.len() > 1 {
                        lm_order.sort_unstable_by_key(|&p_i| node_legal_idx[pair_ni[p_i]]);
                    }
                    let cmp = |a: &(f32, usize), b: &(f32, usize)| {
                        b.0.total_cmp(&a.0).then_with(|| a.1.cmp(&b.1))
                    };

                    let mut g_start = 0usize;
                    while g_start < lm_order.len() {
                        let lidx = node_legal_idx[pair_ni[lm_order[g_start]]];
                        let mut g_end = g_start + 1;
                        while g_end < lm_order.len()
                            && node_legal_idx[pair_ni[lm_order[g_end]]] == lidx
                        {
                            g_end += 1;
                        }
                        let g_w = g_end - g_start;
                        let legal = &legal_pool[lidx];
                        let cand_n = legal.token_ids.len();

                        // 当同组元素在 pair_feats 中本来就是连续区间时零拷贝直传，否则打包进 lm_feat_buf
                        let is_contiguous = g_w == 1
                            || (g_start..g_end - 1)
                                .all(|k| lm_order[k + 1] == lm_order[k] + 1);
                        let feat_slice: &[f32] = if is_contiguous {
                            let first_p = lm_order[g_start];
                            &pair_feats[first_p * hidden..(first_p + g_w) * hidden]
                        } else {
                            lm_feat_buf.resize(g_w * hidden, 0.0);
                            for (slot, &p_i) in lm_order[g_start..g_end].iter().enumerate() {
                                lm_feat_buf[slot * hidden..(slot + 1) * hidden]
                                    .copy_from_slice(&pair_feats[p_i * hidden..(p_i + 1) * hidden]);
                            }
                            &lm_feat_buf[..g_w * hidden]
                        };

                        project_lm_head_multi_beam(
                            self.simd_arch,
                            feat_slice,
                            g_w,
                            hidden,
                            &self.lm_head.weights,
                            &self.lm_head.bias,
                            &legal.token_ids,
                            &mut lm_logits,
                            &mut lm_lse,
                        );

                        for (slot, &p_i) in lm_order[g_start..g_end].iter().enumerate() {
                            let bi = pair_bi[p_i];
                            let ni = pair_ni[p_i];
                            let base_sc = pair_base_sc[p_i];
                            let end_pos = dag.ends[ni] as usize;
                            let row_logits = &mut lm_logits[slot * cand_n..(slot + 1) * cand_n];
                            let lse = if let Some(ref pens) = legal.token_penalties {
                                let mut mx = f32::NEG_INFINITY;
                                for c in 0..cand_n {
                                    row_logits[c] += pens[c];
                                    if row_logits[c] > mx {
                                        mx = row_logits[c];
                                    }
                                }
                                let mut sum_e = 0.0f32;
                                for &logit in row_logits.iter().take(cand_n) {
                                    sum_e += (logit - mx).exp();
                                }
                                mx + sum_e.ln()
                            } else {
                                lm_lse[slot]
                            };

                            top_buf.clear();
                            for (c, &logit) in row_logits.iter().enumerate().take(cand_n) {
                                let lp = logit - lse;
                                if lp.is_finite() {
                                    top_buf.push((lp, legal.token_ids[c]));
                                }
                            }
                            if top_buf.is_empty() {
                                continue;
                            }
                            // 零额外矩阵乘提取本步合法字 logits 的 top1 - top2 置信度差值
                            let take_k = top_buf.len().min(k_beam.max(2));
                            if top_buf.len() > take_k {
                                top_buf.select_nth_unstable_by(take_k - 1, cmp);
                                top_buf.truncate(take_k);
                            }
                            top_buf.sort_unstable_by(cmp);
                            let step_margin = if top_buf.len() >= 2 {
                                (top_buf[0].0 - top_buf[1].0).max(0.0)
                            } else {
                                DEFAULT_HIGH_MARGIN
                            };
                            let expand_n = top_buf.len().min(k_beam);

                            for &(lp, tid) in &top_buf[..expand_n] {
                                let sc = base_sc + lp;
                                let mut toks_new = beams[bi].tokens.clone();
                                toks_new.push(tid);
                                let mut nodes_new = beams[bi].nodes.clone();
                                nodes_new.push(ni);
                                let mut margins_new = beams[bi].char_margins.clone();
                                margins_new.push(step_margin);
                                if end_pos >= raw_len {
                                    finished.push(FinishedBeam {
                                        score: sc,
                                        tokens: toks_new,
                                        nodes: nodes_new,
                                        char_margins: margins_new,
                                    });
                                } else {
                                    next_active.push(NextCand {
                                        score: sc,
                                        pos: end_pos,
                                        prev_tok: tid,
                                        prev2_tok: beams[bi].prev_tok,
                                        parent_bi: bi,
                                        tokens: toks_new,
                                        nodes: nodes_new,
                                        char_margins: margins_new,
                                        pin_idx: None,
                                        pin_char_idx: 0,
                                    });
                                }
                            }
                        }
                        g_start = g_end;
                    }
                    profile::record(ProfileBucket::LmHead, t_lm);
                } else {
                    profile::record(ProfileBucket::DecTotal, t_dec);
                }
            }

            if next_active.is_empty() {
                break;
            }

            let t_bs = profile::start_timer();
            next_active.sort_unstable_by(|a, b| b.score.total_cmp(&a.score));
            next_active.truncate(active_cap);

            // 可选自适应 Beam 剪枝（无锁定约束且 effective_prune_gap > 0 时剪掉落后最优过大的活跃分支）
            let unpruned = next_active.len();
            beam_steps_total += unpruned as u64;
            if !has_pins && effective_prune_gap > 0.0 && unpruned > 1 {
                let floor = next_active[0].score - effective_prune_gap;
                let mut kept_n = 1usize;
                while kept_n < unpruned && next_active[kept_n].score >= floor {
                    kept_n += 1;
                }
                if kept_n < unpruned {
                    beam_steps_pruned += (unpruned - kept_n) as u64;
                    next_active.truncate(kept_n);
                }
            }

            let parents: Vec<usize> = next_active.iter().map(|c| c.parent_bi).collect();
            let filled_len = step + 1;
            let next_shared = if next_active.len() <= 1 {
                filled_len
            } else {
                let mut lcp = filled_len;
                let t0 = &next_active[0].tokens;
                let n0 = &next_active[0].nodes;
                for c in next_active.iter().skip(1) {
                    let mut k = 0usize;
                    while k < lcp
                        && k < t0.len()
                        && k < c.tokens.len()
                        && t0[k] == c.tokens[k]
                        && n0[k] == c.nodes[k]
                    {
                        k += 1;
                    }
                    lcp = k;
                    if lcp == 0 {
                        break;
                    }
                }
                (lcp + 1).min(filled_len)
            };
            profile::record(ProfileBucket::BeamSelect, t_bs);

            let t_re = profile::start_timer();
            guard
                .0
                .reorder_decode_cache(&parents, n_act, filled_len, next_shared)?;
            profile::record(ProfileBucket::DecReorder, t_re);
            shared_kv_len = next_shared;

            beams = next_active
                .into_iter()
                .map(|c| ActiveBeam {
                    score: c.score,
                    pos: c.pos,
                    prev_tok: c.prev_tok,
                    prev2_tok: c.prev2_tok,
                    tokens: c.tokens,
                    nodes: c.nodes,
                    char_margins: c.char_margins,
                    pin_idx: c.pin_idx,
                    pin_char_idx: c.pin_char_idx,
                })
                .collect();
        }
        drop(guard);

        // 极端边界保护：若锁定约束与 DAG 切分完全不兼容导致无合法终点束，回退至锁定片段拼接 + 空隙分段解码
        if has_pins && finished.is_empty() {
            return self.fallback_pinned_decode(
                session_id,
                context_text,
                dag,
                user_bitmap,
                beam_width_override,
                &norm_pins,
                &mut cancelled,
            );
        }

        // 5. 按文本去重（保留最高分切分路径）
        finished.sort_unstable_by(|a, b| b.score.total_cmp(&a.score));
        let mut hypotheses = Vec::with_capacity(k_beam);
        let mut segments_by_hyp = Vec::with_capacity(k_beam);
        let mut seen_texts: HashSet<String> = HashSet::new();
        for fb in finished {
            let text: String = fb
                .tokens
                .iter()
                .filter(|&&t| t >= 4)
                .map(|&t| self.manifest.tokens[t].as_str())
                .collect();
            if text.is_empty() || !seen_texts.insert(text.clone()) {
                continue;
            }
            let segs: Vec<DagHypothesisSegment> = fb
                .nodes
                .into_iter()
                .enumerate()
                .map(|(idx, ni)| DagHypothesisSegment {
                    node_idx: ni,
                    syl: self.manifest.syllables[dag.node_ids[ni] as usize].clone(),
                    start: dag.starts[ni] as usize,
                    end: dag.ends[ni] as usize,
                    edge_type: dag.edge_types[ni],
                    margin: fb
                        .char_margins
                        .get(idx)
                        .copied()
                        .unwrap_or(DEFAULT_HIGH_MARGIN),
                })
                .collect();
            let path_idx = hypotheses.len();
            hypotheses.push(Hypothesis {
                text,
                score: fb.score,
                path_index: path_idx,
            });
            segments_by_hyp.push(segs);
            if hypotheses.len() >= k_beam {
                break;
            }
        }

        Ok(DagPredictOutput {
            hypotheses,
            segments_by_hyp,
            dag_tier: dag.tier,
            dag_nodes: m,
            beam_steps_total,
            beam_steps_pruned,
        })
    }

    /// 极端音节切分冲突或词表外字符回退：保留全部锁定文本，仅对未锁字节空隙执行独立解码并拼接。
    #[allow(clippy::too_many_arguments)]
    fn fallback_pinned_decode(
        &mut self,
        session_id: u64,
        context_text: Option<&str>,
        dag: &DagGraph,
        user_bitmap: u16,
        beam_width_override: Option<usize>,
        norm_pins: &[PinnedChunkSpan],
        cancelled: &mut impl FnMut() -> bool,
    ) -> Result<DagPredictOutput> {
        let raw = &dag.raw;
        let raw_len = dag.ends.iter().copied().max().unwrap_or(0) as usize;
        let mut out_text = String::new();
        let mut out_segs: Vec<DagHypothesisSegment> = Vec::new();
        let mut beam_steps_total = 0u64;
        let mut beam_steps_pruned = 0u64;
        let mut total_score = 0.0f32;
        let mut cursor = 0usize;

        let decode_gap = |this: &mut Self,
                          gap_start: usize,
                          gap_end: usize,
                          cur_ctx: Option<&str>,
                          out_text: &mut String,
                          out_segs: &mut Vec<DagHypothesisSegment>,
                          total_score: &mut f32,
                          steps_tot: &mut u64,
                          steps_pr: &mut u64,
                          cancelled: &mut dyn FnMut() -> bool| {
            if gap_start >= gap_end || gap_end > raw.len() {
                return;
            }
            if !raw.is_char_boundary(gap_start) || !raw.is_char_boundary(gap_end) {
                return;
            }
            let gap_raw = raw[gap_start..gap_end].trim_matches('\'');
            if gap_raw.is_empty() {
                return;
            }
            // 优先从原 DAG 中切片严格落在 [gap_start, gap_end) 内的子图（双拼/全拼一致），为空时再回退 predict_dag_raw
            let sub_dag = {
                let mut node_ids = Vec::new();
                let mut starts = Vec::new();
                let mut ends = Vec::new();
                let mut span_lens = Vec::new();
                let mut edge_types = Vec::new();
                let mut topo_depth = Vec::new();
                let mut min_depth = u16::MAX;
                for i in 0..dag.len() {
                    let s = dag.starts[i] as usize;
                    let e = dag.ends[i] as usize;
                    if s >= gap_start && e <= gap_end {
                        node_ids.push(dag.node_ids[i]);
                        starts.push((s - gap_start) as u16);
                        ends.push((e - gap_start) as u16);
                        if !dag.span_lens.is_empty() {
                            span_lens.push(dag.span_lens[i]);
                        }
                        edge_types.push(dag.edge_types[i]);
                        let td = dag.topo_depth[i];
                        min_depth = min_depth.min(td);
                        topo_depth.push(td);
                    }
                }
                if !node_ids.is_empty() {
                    for td in &mut topo_depth {
                        *td = td.saturating_sub(min_depth);
                    }
                    Some(DagGraph {
                        raw: raw[gap_start..gap_end].to_owned(),
                        node_ids,
                        starts,
                        ends,
                        span_lens,
                        edge_types,
                        topo_depth,
                        raw_len: gap_end - gap_start,
                        tier: dag.tier,
                        fuzzy_parallel_expanded: dag.fuzzy_parallel_expanded,
                    })
                } else {
                    None
                }
            };
            let used_sub_dag = sub_dag.is_some();
            let gap_res = if let Some(sd) = sub_dag {
                this.predict_dag_inner(
                    session_id,
                    cur_ctx,
                    &sd,
                    user_bitmap,
                    beam_width_override,
                    None,
                    None,
                    &[],
                    &mut *cancelled,
                )
            } else if !matches!(
                dag.tier,
                DagBuildTier::DoublePinyin | DagBuildTier::DoublePinyinTailAbbr
            ) {
                this.predict_dag_raw(
                    session_id,
                    cur_ctx,
                    gap_raw,
                    user_bitmap,
                    beam_width_override,
                    None,
                    &mut *cancelled,
                )
            } else {
                return;
            };
            if let Ok(gap_out) = gap_res
                && let Some(h0) = gap_out.hypotheses.first()
                && let Some(s0) = gap_out.segments_by_hyp.first()
            {
                let shift = fallback_gap_shift(raw, gap_start, gap_end, used_sub_dag);
                out_text.push_str(&h0.text);
                *total_score += h0.score;
                *steps_tot += gap_out.beam_steps_total;
                *steps_pr += gap_out.beam_steps_pruned;
                for seg in s0 {
                    out_segs.push(DagHypothesisSegment {
                        node_idx: seg.node_idx,
                        syl: seg.syl.clone(),
                        start: seg.start + shift,
                        end: seg.end + shift,
                        edge_type: seg.edge_type,
                        margin: seg.margin,
                    });
                }
            }
        };

        for pin in norm_pins {
            if pin.rel_start > cursor {
                let merged_ctx = if out_text.is_empty() {
                    context_text.map(ToOwned::to_owned)
                } else {
                    let mut s = context_text.unwrap_or("").to_owned();
                    s.push_str(&out_text);
                    Some(s)
                };
                decode_gap(
                    self,
                    cursor,
                    pin.rel_start.min(raw_len),
                    merged_ctx.as_deref(),
                    &mut out_text,
                    &mut out_segs,
                    &mut total_score,
                    &mut beam_steps_total,
                    &mut beam_steps_pruned,
                    cancelled,
                );
            }
            let pin_chars: Vec<char> = pin.text.chars().collect();
            let span_bytes = pin.rel_end.saturating_sub(pin.rel_start);
            let n_ch = pin_chars.len().max(1);
            for (ci, _ch) in pin_chars.iter().enumerate() {
                let s = pin.rel_start + span_bytes * ci / n_ch;
                let e = if ci + 1 == n_ch {
                    pin.rel_end
                } else {
                    pin.rel_start + span_bytes * (ci + 1) / n_ch
                };
                let syl = raw
                    .get(s..e.min(raw.len()))
                    .unwrap_or("")
                    .trim_matches('\'')
                    .to_owned();
                out_segs.push(DagHypothesisSegment {
                    node_idx: 0,
                    syl,
                    start: s,
                    end: e,
                    edge_type: 0,
                    margin: DEFAULT_HIGH_MARGIN,
                });
            }
            out_text.push_str(&pin.text);
            cursor = cursor.max(pin.rel_end);
        }

        if cursor < raw_len {
            let merged_ctx = if out_text.is_empty() {
                context_text.map(ToOwned::to_owned)
            } else {
                let mut s = context_text.unwrap_or("").to_owned();
                s.push_str(&out_text);
                Some(s)
            };
            decode_gap(
                self,
                cursor,
                raw_len,
                merged_ctx.as_deref(),
                &mut out_text,
                &mut out_segs,
                &mut total_score,
                &mut beam_steps_total,
                &mut beam_steps_pruned,
                cancelled,
            );
        }

        let hypotheses = if out_text.is_empty() {
            Vec::new()
        } else {
            vec![Hypothesis {
                text: out_text,
                score: total_score,
                path_index: 0,
            }]
        };
        let segments_by_hyp = if hypotheses.is_empty() {
            Vec::new()
        } else {
            vec![out_segs]
        };

        Ok(DagPredictOutput {
            hypotheses,
            segments_by_hyp,
            dag_tier: dag.tier,
            dag_nodes: dag.len(),
            beam_steps_total,
            beam_steps_pruned,
        })
    }
}

/// 计算 `fallback_pinned_decode` 中未锁空隙段偏移量：
/// - `sub_dag` 切片已按 `gap_start` 对齐并保留原前导 `'`，偏移量恒为 `gap_start`；
/// - 回退 `predict_dag_raw(gap_raw, ...)` 时输入已裁去前导 `'`，需加回 `trim_lead`。
#[inline]
fn fallback_gap_shift(raw: &str, gap_start: usize, gap_end: usize, used_sub_dag: bool) -> usize {
    if used_sub_dag {
        gap_start
    } else {
        let slice = &raw[gap_start..gap_end];
        let trim_lead = slice.len() - slice.trim_start_matches('\'').len();
        gap_start + trim_lead
    }
}

#[cfg(test)]
mod tests {
    use super::fallback_gap_shift;

    #[test]
    fn fallback_gap_shift_avoids_double_shift_for_leading_apostrophe() {
        let raw = "nihao'kaihui";
        // gap [5..12) = "'kaihui"，sub_dag 中 "kai" 的相对区间为 1..4
        let sub_shift = fallback_gap_shift(raw, 5, 12, true);
        assert_eq!(sub_shift, 5);
        assert_eq!((1 + sub_shift, 4 + sub_shift), (6, 9));
        assert_eq!(&raw[1 + sub_shift..4 + sub_shift], "kai");

        // 回退 predict_dag_raw("kaihui") 时 "kai" 的相对区间为 0..3
        let raw_shift = fallback_gap_shift(raw, 5, 12, false);
        assert_eq!(raw_shift, 6);
        assert_eq!((raw_shift, 3 + raw_shift), (6, 9));
        assert_eq!(&raw[raw_shift..3 + raw_shift], "kai");
    }
}
