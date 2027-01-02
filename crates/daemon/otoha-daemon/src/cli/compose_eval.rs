//! `otoha-runtime compose-eval`：沙箱化真实线上端到端组句回放模式（JSONL 协议）。
//!
//! 100% 复用 `run_compose_for_eval`（切分器、双拼映射、未完音节尾段续写、单字上下文、
//! 神经解码、内置/可选 OLP 词库与 ORP 规则栈），零磁盘读写、零学习/统计状态污染，
//! 并显式输出 `eval_protocol: "runtime_e2e_v1"` 与 `neural_top1_overridden` 归因字段。
//!
//! 许可证：GPL-3.0-or-later

use anyhow::{Context, Result, bail, ensure};
use otoha_inference::{
    composer::{ComposeLruCache, EmptyUserPhrases, SessionComposeState, run_compose_for_eval},
    config::{RuntimeConfig, normalize_input_scheme},
    inference::{LoadedPack, SaePatchSet},
    lexicon::stack::LexiconStack,
    omp_archive::StagedModelDir,
    package::{olp::extract_olp_to_dir, rules::LexiconRulesOverlay},
    pinyin::{PinyinEngine, builtin_double_pinyin_defs},
    protocol::{ComposeRequest, VERSION},
    rules::OrpRuleStack,
};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    fs,
    io::BufRead,
    path::PathBuf,
    sync::Arc,
    time::Instant,
};

/// 沙箱评测档位。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum EvalProfile {
    /// 出厂默认线上口径：加载模型内嵌词库叠加规则与可选外部 OLP/ORP，不加载用户历史学习。
    Default,
    /// 纯端到端去外部覆写口径：走真实切分器/双拼/未完尾段/单字与神经解码链路，但清空词库叠加规则与外部 OLP/ORP。
    NeuralClean,
}

impl EvalProfile {
    pub(super) fn parse(raw: &str) -> Result<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "default" => Ok(Self::Default),
            "neural-clean" | "neural_clean" => Ok(Self::NeuralClean),
            other => bail!("未知 --profile `{other}`，可选值：default | neural-clean"),
        }
    }

    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::NeuralClean => "neural_clean",
        }
    }
}

pub(super) struct ComposeEvalArgs {
    pub model_path: PathBuf,
    pub profile: EvalProfile,
    pub default_scheme: String,
    pub sae_patch: Option<PathBuf>,
    pub olp_paths: Vec<PathBuf>,
    pub orp_paths: Vec<PathBuf>,
    pub no_cache: bool,
}

struct TempDirGuards(Vec<PathBuf>);

impl Drop for TempDirGuards {
    fn drop(&mut self) {
        for dir in self.0.drain(..) {
            let _ = fs::remove_dir_all(dir);
        }
    }
}

/// 统计逐键序列中已形成前缀的非单调跳变次数（忽略正常的追加延长与未完尾音节截断）。
fn count_prefix_flickers(prev: &str, curr: &str) -> u32 {
    if prev.is_empty() || curr.is_empty() {
        return 0;
    }
    let p_chars: Vec<char> = prev.chars().collect();
    let c_chars: Vec<char> = curr.chars().collect();
    // 比较除末字外已稳定的前缀部分（末字在未打完音节时自然更新不算抖动）
    let stable_len = p_chars.len().saturating_sub(1).min(c_chars.len());
    if stable_len == 0 {
        return 0;
    }
    let changed = p_chars[..stable_len]
        .iter()
        .zip(c_chars[..stable_len].iter())
        .any(|(a, b)| a != b);
    u32::from(changed)
}

pub(super) fn run(args: &ComposeEvalArgs) -> Result<()> {
    let staged = StagedModelDir::open_for_check(&args.model_path)?;
    let mut pack = LoadedPack::load(staged.path())?;
    if let Some(patch_file) = args.sae_patch.as_deref() {
        let patch = SaePatchSet::load_for_manifest(patch_file, &pack.model.manifest)?;
        pack.model.set_sae_patch(Some(Arc::new(patch)));
    }

    let pinyin = PinyinEngine::build(&pack.lexicon, builtin_double_pinyin_defs().remove(0));
    let empty_rules = LexiconRulesOverlay::default();
    let active_rules_overlay = match args.profile {
        EvalProfile::Default => &pack.rules,
        EvalProfile::NeuralClean => &empty_rules,
    };

    let mut _temp_guards = TempDirGuards(Vec::new());
    let lexicon_stack: Option<Arc<LexiconStack>> = if args.profile == EvalProfile::Default
        && !args.olp_paths.is_empty()
    {
        let mut stack = LexiconStack::from_embedded_v1(pack.lexicon.clone());
        for (idx, p) in args.olp_paths.iter().enumerate() {
            let dir = if p.is_dir() {
                p.clone()
            } else {
                let tmp = std::env::temp_dir().join(format!(
                    "otoha-compose-eval-olp-{}-{idx}",
                    std::process::id()
                ));
                let _ = fs::remove_dir_all(&tmp);
                fs::create_dir_all(&tmp)?;
                extract_olp_to_dir(p, &tmp)
                    .with_context(|| format!("解包 OLP 词库失败：{}", p.display()))?;
                _temp_guards.0.push(tmp.clone());
                tmp
            };
            let prio = 1000i32.saturating_sub((idx as i32) * 10);
            stack
                .mount_olp_dir(&dir, None, Some(prio), 0.0, true, false)
                .with_context(|| format!("挂载 OLP 词库失败：{}", p.display()))?;
        }
        Some(Arc::new(stack))
    } else {
        None
    };

    let rule_stack: Option<OrpRuleStack> = if args.profile == EvalProfile::Default
        && !args.orp_paths.is_empty()
    {
        let mut rs = OrpRuleStack::empty();
        let empty_overrides = HashMap::new();
        let empty_toggles = HashMap::new();
        for (idx, p) in args.orp_paths.iter().enumerate() {
            ensure!(p.is_dir(), "ORP 规则包当前仅支持已解包目录：{}", p.display());
            let prio = 1000i32.saturating_sub((idx as i32) * 10);
            rs.mount_orp_dir(p, Some(prio), &empty_overrides, &empty_toggles)
                .with_context(|| format!("挂载 ORP 规则包失败：{}", p.display()))?;
        }
        Some(rs)
    } else {
        None
    };

    let mut base_cfg = RuntimeConfig {
        input_scheme: normalize_input_scheme(&args.default_scheme),
        learning_enabled: false,
        stats_enabled: false,
        trace_capture_active: false,
        context_disambiguation_enabled: true,
        ..RuntimeConfig::default()
    };
    base_cfg.trace_capture.enabled = false;
    // 对齐模型推荐解码参数，使 default/neural-clean 与真实运行期一致
    if let Some(ref rec) = pack.model.manifest.recommended_decoding {
        if let Some(bw) = rec.beam_width {
            base_cfg.effective_beam_width = bw;
        }
        if let Some(gap) = rec.beam_prune_gap {
            base_cfg.effective_beam_prune_gap = gap;
        }
        if let Some(margin) = rec.second_sentence_margin {
            base_cfg.effective_second_sentence_margin = margin;
        }
    }
    if args.profile == EvalProfile::NeuralClean {
        // neural-clean 仅保留基础单字补全与切分能力，屏蔽规则词典覆盖
        base_cfg.enabled_lexicon_packs.clear();
        base_cfg.enabled_rule_packs.clear();
    }

    let empty_phrases = EmptyUserPhrases;
    let mut lru = ComposeLruCache::new(if args.no_cache { 1 } else { 256 });
    let mut sessions: HashMap<u64, SessionComposeState> = HashMap::new();
    let mut req_seq: u64 = 0;

    for line in std::io::stdin().lock().lines() {
        let raw_line = line?;
        if raw_line.trim().is_empty() {
            continue;
        }
        let v: Value = serde_json::from_str(&raw_line)?;
        let case_id = v.get("id").and_then(Value::as_str).map(ToOwned::to_owned);
        let session_id = v.get("session").and_then(Value::as_u64).unwrap_or(0);
        let reset_session = v
            .get("reset_session")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let scheme = normalize_input_scheme(
            v.get("scheme")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .unwrap_or(&base_cfg.input_scheme),
        );
        let context = v
            .get("context")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);
        let seg_start = v.get("seg_start").and_then(Value::as_u64).unwrap_or(0) as usize;
        let confirmed = v
            .get("confirmed")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let cycle_index = v.get("cycle_index").and_then(Value::as_u64).unwrap_or(0) as usize;
        let fuzzy_mask = v.get("fuzzy_mask").and_then(Value::as_u64).unwrap_or(0);
        let allow_typo_1edit = v
            .get("allow_typo_1edit")
            .and_then(Value::as_bool)
            .unwrap_or(false);

        let mut line_cfg = base_cfg.clone();
        line_cfg.input_scheme = scheme.clone();
        line_cfg.fuzzy_pinyin_mask = (fuzzy_mask as u16) & 0x07FF;
        line_cfg.typo_1edit_enabled = allow_typo_1edit;
        if let Some(ctx_on) = v.get("context_enabled").and_then(Value::as_bool) {
            line_cfg.context_disambiguation_enabled = ctx_on;
        }

        if reset_session {
            sessions.remove(&session_id);
            pack.model.clear_context_session(session_id);
        }
        if args.no_cache {
            lru = ComposeLruCache::new(1);
        }

        // V2.1 DAG 模型原生支持 11-bit 模糊音与全拼 1-edit 容错；V2 链式模型仅在挂载 ORP 规则栈时生效
        let has_orp = rule_stack.is_some();
        let is_v21 = pack.model.is_v21_dag();
        let is_dp = pinyin.is_double_pinyin(&scheme);
        let fuzzy_applied = fuzzy_mask != 0 && (is_v21 || has_orp);
        let typo_1edit_applied = allow_typo_1edit && ((is_v21 && !is_dp) || has_orp);

        if let Some(ks_arr) = v.get("keystrokes").and_then(Value::as_array) {
            let mut steps_out = Vec::with_capacity(ks_arr.len());
            let mut prev_top1 = String::new();
            let mut flicker_count: u32 = 0;
            let mut last_outcome = None;
            let mut last_elapsed_ms = 0.0f64;

            for ks_val in ks_arr {
                let raw_step = ks_val.as_str().unwrap_or("").to_owned();
                req_seq = req_seq.saturating_add(1);
                if args.no_cache {
                    lru = ComposeLruCache::new(1);
                }
                let req = ComposeRequest {
                    version: VERSION,
                    session: session_id,
                    request: req_seq,
                    raw: raw_step.clone(),
                    seg_start,
                    confirmed: confirmed.clone(),
                    full_raw: raw_step.clone(),
                    cycle_index,
                    expand_beam: false,
                    allow_hint: false,
                    scheme: Some(scheme.clone()),
                    app: None,
                    client_config_version: 0,
                    context_before_cursor: context.clone(),
                    trace_context: None,
                    want_matrix: false,
                    pinned_spans: Vec::new(),
                };
                let t0 = Instant::now();
                let outcome = run_compose_for_eval(
                    &req,
                    &line_cfg,
                    false,
                    &mut pack.model,
                    &pack.lexicon,
                    &pinyin,
                    active_rules_overlay,
                    &pack.policy,
                    &empty_phrases,
                    None,
                    lexicon_stack.as_ref(),
                    rule_stack.as_ref(),
                    &mut lru,
                    &mut sessions,
                    t0,
                    &|| false,
                );
                let step_ms = t0.elapsed().as_secs_f64() * 1000.0;
                let curr_top1 = outcome
                    .candidates
                    .first()
                    .map(|c| c.text.clone())
                    .unwrap_or_default();
                flicker_count = flicker_count.saturating_add(count_prefix_flickers(&prev_top1, &curr_top1));
                steps_out.push(json!({
                    "raw": raw_step,
                    "top1": curr_top1,
                    "is_partial": outcome.is_partial,
                    "ran_neural": outcome.ran_neural,
                    "all_cache_hit": outcome.all_cache_hit,
                    "elapsed_ms": step_ms,
                }));
                prev_top1 = curr_top1;
                last_elapsed_ms = step_ms;
                last_outcome = Some(outcome);
            }

            let out_json = if let Some(outcome) = last_outcome {
                let neural_top1 = outcome
                    .neural_hypotheses
                    .as_ref()
                    .and_then(|hs| hs.first())
                    .map(|h| h.text.clone());
                let final_top1 = outcome.candidates.first().map(|c| c.text.as_str());
                let neural_overridden = outcome.ran_neural
                    && neural_top1
                        .as_deref()
                        .zip(final_top1)
                        .is_some_and(|(n, f)| n != f);
                json!({
                    "id": case_id,
                    "eval_protocol": "runtime_e2e_v1",
                    "runtime_profile": args.profile.as_str(),
                    "scheme": scheme,
                    "fuzzy_mask": fuzzy_mask,
                    "fuzzy_applied": fuzzy_applied,
                    "allow_typo_1edit": allow_typo_1edit,
                    "typo_1edit_applied": typo_1edit_applied,
                    "dag_tier": outcome.dag_tier,
                    "dag_nodes": outcome.dag_nodes,
                    "display_preedit": outcome.display_preedit,
                    "is_partial": outcome.is_partial,
                    "ran_neural": outcome.ran_neural,
                    "ran_multipath": outcome.ran_multipath,
                    "all_cache_hit": outcome.all_cache_hit,
                    "top1_margin": outcome.top1_margin,
                    "neural_top1": neural_top1,
                    "neural_top1_overridden": neural_overridden,
                    "candidates": outcome.candidates,
                    "neural_hypotheses": outcome.neural_hypotheses,
                    "flicker_count": flicker_count,
                    "tail_elapsed_ms": last_elapsed_ms,
                    "steps": steps_out,
                    "elapsed_ms": last_elapsed_ms,
                    "compute_ms": outcome.compute_ms,
                })
            } else {
                json!({
                    "id": case_id,
                    "eval_protocol": "runtime_e2e_v1",
                    "runtime_profile": args.profile.as_str(),
                    "scheme": scheme,
                    "error": "empty_keystrokes",
                })
            };
            println!("{out_json}");
        } else {
            let raw = v
                .get("raw")
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow::anyhow!("缺少 `raw` 或 `keystrokes` 字段"))?
                .to_owned();
            req_seq = req_seq.saturating_add(1);
            let req = ComposeRequest {
                version: VERSION,
                session: session_id,
                request: req_seq,
                raw: raw.clone(),
                seg_start,
                confirmed,
                full_raw: raw,
                cycle_index,
                expand_beam: false,
                allow_hint: false,
                scheme: Some(scheme.clone()),
                app: None,
                client_config_version: 0,
                context_before_cursor: context,
                trace_context: None,
                want_matrix: false,
                pinned_spans: Vec::new(),
            };
            let t0 = Instant::now();
            let outcome = run_compose_for_eval(
                &req,
                &line_cfg,
                false,
                &mut pack.model,
                &pack.lexicon,
                &pinyin,
                active_rules_overlay,
                &pack.policy,
                &empty_phrases,
                None,
                lexicon_stack.as_ref(),
                rule_stack.as_ref(),
                &mut lru,
                &mut sessions,
                t0,
                &|| false,
            );
            let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
            let neural_top1 = outcome
                .neural_hypotheses
                .as_ref()
                .and_then(|hs| hs.first())
                .map(|h| h.text.clone());
            let final_top1 = outcome.candidates.first().map(|c| c.text.as_str());
            let neural_overridden = outcome.ran_neural
                && neural_top1
                    .as_deref()
                    .zip(final_top1)
                    .is_some_and(|(n, f)| n != f);
            let out_json = json!({
                "id": case_id,
                "eval_protocol": "runtime_e2e_v1",
                "runtime_profile": args.profile.as_str(),
                "scheme": scheme,
                "fuzzy_mask": fuzzy_mask,
                "fuzzy_applied": fuzzy_applied,
                "allow_typo_1edit": allow_typo_1edit,
                "typo_1edit_applied": typo_1edit_applied,
                "dag_tier": outcome.dag_tier,
                "dag_nodes": outcome.dag_nodes,
                "display_preedit": outcome.display_preedit,
                "is_partial": outcome.is_partial,
                "ran_neural": outcome.ran_neural,
                "ran_multipath": outcome.ran_multipath,
                "all_cache_hit": outcome.all_cache_hit,
                "top1_margin": outcome.top1_margin,
                "neural_top1": neural_top1,
                "neural_top1_overridden": neural_overridden,
                "candidates": outcome.candidates,
                "neural_hypotheses": outcome.neural_hypotheses,
                "elapsed_ms": elapsed_ms,
                "compute_ms": outcome.compute_ms,
            });
            println!("{out_json}");
        }
    }
    Ok(())
}
