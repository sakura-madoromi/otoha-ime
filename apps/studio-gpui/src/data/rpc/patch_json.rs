//! `ExtendedConfigPatch` 到守护进程 `update_config` JSON 增量补丁的映射。
//!
//! 从 `backend::runtime_config_ext` 拆出以保持每个模块 ≤ 350 行。

use std::time::Duration;

use otoha_host::ipc;
use serde_json::{Value, json};

use crate::data::ExtendedConfigPatch;

/// 构造 `update_config` 所需的 JSON 增量补丁对象。
pub(crate) fn build_config_patch_json(endpoint: &str, patch: &ExtendedConfigPatch) -> Value {
    match patch {
        ExtendedConfigPatch::PunctAutoCommit(v) => json!({ "punct_auto_commit": v }),
        ExtendedConfigPatch::PunctAutoCommitKeys(v) => json!({ "punct_auto_commit_keys": v }),
        ExtendedConfigPatch::SmartNumberPunct(v) => json!({ "smart_number_punct": v }),
        ExtendedConfigPatch::CommaPeriodPaging(v) => json!({ "comma_period_paging": v }),
        ExtendedConfigPatch::SelectCharBrackets(v) => json!({ "select_char_brackets": v }),
        ExtendedConfigPatch::BracePunctMode(v) => json!({ "brace_punct_mode": v }),
        ExtendedConfigPatch::DoublePinyinPreeditMode(v) => {
            json!({ "double_pinyin_preedit_mode": v })
        }
        ExtendedConfigPatch::CandidateUnderline(v) => json!({ "candidate_underline": v }),
        ExtendedConfigPatch::AdaptiveCandidateCount(v) => {
            json!({ "adaptive_candidate_count": v })
        }
        ExtendedConfigPatch::TabBeamWidth(v) => json!({ "tab_beam_width": (*v).min(16) }),
        ExtendedConfigPatch::SentenceCycleKey(v) => json!({ "sentence_cycle_key": v }),
        ExtendedConfigPatch::SentenceCycleDiffBadge(v) => json!({ "sentence_cycle_diff_badge": v }),
        ExtendedConfigPatch::SentenceCycleHintMarginX100(v) => {
            json!({ "sentence_cycle_hint_margin": f64::from(*v) / 100.0 })
        }
        ExtendedConfigPatch::SentenceCycleHintDelayMs(v) => {
            json!({ "sentence_cycle_hint_delay_ms": v })
        }
        ExtendedConfigPatch::ChunkGridEnabled(v) => json!({ "chunk_grid_enabled": v }),
        ExtendedConfigPatch::ChunkGridTriggerKey(v) => json!({ "chunk_grid_trigger_key": v }),
        ExtendedConfigPatch::ChunkRepredictMode(v) => json!({ "chunk_repredict_mode": v }),
        ExtendedConfigPatch::ChunkLowMarginThresholdX100(v) => {
            json!({ "chunk_low_margin_threshold": f64::from(*v) / 100.0 })
        }
        ExtendedConfigPatch::AutoPunctEnabled(v) => json!({ "auto_punct_enabled": v }),
        ExtendedConfigPatch::AutoPunctCommitKey(v) => json!({ "auto_punct_commit_key": v }),
        ExtendedConfigPatch::AutoPunctGhostPreview(v) => json!({ "auto_punct_ghost_preview": v }),
        ExtendedConfigPatch::StatsEnabled(v) => json!({ "stats_enabled": v }),
        ExtendedConfigPatch::LearningEnabled(v) => json!({ "learning_enabled": v }),
        ExtendedConfigPatch::ContextDisambiguationEnabled(v) => {
            json!({ "context_disambiguation_enabled": v })
        }
        ExtendedConfigPatch::AutoAppModeEnabled(v) => json!({ "auto_app_mode_enabled": v }),
        ExtendedConfigPatch::ExcludedApps(v) => json!({ "excluded_apps": v }),
        ExtendedConfigPatch::StatsExcludedApps(v) => json!({ "stats_excluded_apps": v }),
        ExtendedConfigPatch::AbbrPinyinEnabled(v) => json!({ "abbr_pinyin_enabled": v }),
        ExtendedConfigPatch::FuzzyPinyinMask(v) => json!({ "fuzzy_pinyin_mask": v & 0x07FF }),
        ExtendedConfigPatch::Typo1EditEnabled(v) => json!({ "typo_1edit_enabled": v }),
        ExtendedConfigPatch::BeamPruneGapX100(v) => {
            json!({ "beam_prune_gap": f64::from(*v) / 100.0 })
        }
        ExtendedConfigPatch::BeamPruneGapAuto(v) => json!({ "beam_prune_gap_auto": v }),
        ExtendedConfigPatch::MaxSegmentationPaths(v) => {
            json!({ "max_segmentation_paths": (*v).clamp(1, 4) })
        }
        ExtendedConfigPatch::SecondSentenceMarginX100(v) => {
            json!({ "second_sentence_margin": f64::from(*v) / 100.0 })
        }
        ExtendedConfigPatch::SecondSentenceMarginAuto(v) => {
            json!({ "second_sentence_margin_auto": v })
        }
        ExtendedConfigPatch::MaxWordCandidates(v) => json!({ "max_word_candidates": (*v).min(8) }),
        ExtendedConfigPatch::SetToolEnabled { key, enabled } => {
            let mut tools = ipc::call_rpc(
                endpoint,
                &json!({"type": "get_config"}),
                Duration::from_secs(4),
            )
            .ok()
            .and_then(|v| v["config"]["tools_enabled"].as_object().cloned())
            .unwrap_or_default();
            tools.insert(key.clone(), Value::Bool(*enabled));
            json!({ "tools_enabled": tools })
        }
    }
}
