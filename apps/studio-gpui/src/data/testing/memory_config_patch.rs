//! `MemoryBackend` 扩展配置补丁应用辅助。

use crate::data::actions::ExtendedConfigPatch;
use crate::data::models::StudioSnapshot;

pub(super) fn apply_config_patch(snap: &mut StudioSnapshot, patch: &ExtendedConfigPatch) {
    let ext = &mut snap.config.extended;
    match patch {
        ExtendedConfigPatch::PunctAutoCommit(v) => ext.punct_auto_commit = *v,
        ExtendedConfigPatch::PunctAutoCommitKeys(v) => ext.punct_auto_commit_keys = v.clone(),
        ExtendedConfigPatch::SmartNumberPunct(v) => ext.smart_number_punct = *v,
        ExtendedConfigPatch::CommaPeriodPaging(v) => ext.comma_period_paging = *v,
        ExtendedConfigPatch::SelectCharBrackets(v) => ext.select_char_brackets = *v,
        ExtendedConfigPatch::BracePunctMode(v) => ext.brace_punct_mode = v.clone(),
        ExtendedConfigPatch::DoublePinyinPreeditMode(v) => ext.double_pinyin_preedit_mode = v.clone(),
        ExtendedConfigPatch::CandidateUnderline(v) => ext.candidate_underline = *v,
        ExtendedConfigPatch::AdaptiveCandidateCount(v) => ext.adaptive_candidate_count = *v,
        ExtendedConfigPatch::TabBeamWidth(v) => ext.tab_beam_width = (*v).min(16),
        ExtendedConfigPatch::SentenceCycleKey(v) => ext.sentence_cycle_key = v.clone(),
        ExtendedConfigPatch::SentenceCycleDiffBadge(v) => ext.sentence_cycle_diff_badge = *v,
        ExtendedConfigPatch::SentenceCycleHintMarginX100(v) => {
            ext.sentence_cycle_hint_margin = f32::from((*v).min(300)) / 100.0;
        }
        ExtendedConfigPatch::SentenceCycleHintDelayMs(v) => {
            ext.sentence_cycle_hint_delay_ms = (*v).min(2000);
        }
        ExtendedConfigPatch::ChunkGridEnabled(v) => ext.chunk_grid_enabled = *v,
        ExtendedConfigPatch::ChunkGridTriggerKey(v) => ext.chunk_grid_trigger_key = v.clone(),
        ExtendedConfigPatch::ChunkRepredictMode(v) => ext.chunk_repredict_mode = v.clone(),
        ExtendedConfigPatch::ChunkLowMarginThresholdX100(v) => {
            ext.chunk_low_margin_threshold = f32::from((*v).min(500)) / 100.0;
        }
        ExtendedConfigPatch::AutoPunctEnabled(v) => ext.auto_punct_enabled = *v,
        ExtendedConfigPatch::AutoPunctCommitKey(v) => ext.auto_punct_commit_key = v.clone(),
        ExtendedConfigPatch::AutoPunctGhostPreview(v) => ext.auto_punct_ghost_preview = *v,
        ExtendedConfigPatch::StatsEnabled(v) => {
            ext.stats_enabled = *v;
            snap.stats.stats_paused = !*v || snap.config.privacy_mode;
        }
        ExtendedConfigPatch::LearningEnabled(v) => ext.learning_enabled = *v,
        ExtendedConfigPatch::ContextDisambiguationEnabled(v) => {
            ext.context_disambiguation_enabled = *v;
        }
        ExtendedConfigPatch::AutoAppModeEnabled(v) => ext.auto_app_mode_enabled = *v,
        ExtendedConfigPatch::ExcludedApps(v) => ext.excluded_apps = v.clone(),
        ExtendedConfigPatch::StatsExcludedApps(v) => ext.stats_excluded_apps = v.clone(),
        ExtendedConfigPatch::AbbrPinyinEnabled(v) => ext.abbr_pinyin_enabled = *v,
        ExtendedConfigPatch::FuzzyPinyinMask(v) => ext.fuzzy_pinyin_mask = *v & 0x07FF,
        ExtendedConfigPatch::Typo1EditEnabled(v) => ext.typo_1edit_enabled = *v,
        ExtendedConfigPatch::BeamPruneGapX100(v) => {
            ext.beam_prune_gap = f32::from((*v).min(1200)) / 100.0;
            ext.beam_prune_gap_auto = false;
        }
        ExtendedConfigPatch::BeamPruneGapAuto(v) => ext.beam_prune_gap_auto = *v,
        ExtendedConfigPatch::MaxSegmentationPaths(v) => ext.max_segmentation_paths = (*v).clamp(1, 4),
        ExtendedConfigPatch::SecondSentenceMarginX100(v) => {
            ext.second_sentence_margin = f32::from((*v).min(300)) / 100.0;
            ext.second_sentence_margin_auto = false;
        }
        ExtendedConfigPatch::SecondSentenceMarginAuto(v) => ext.second_sentence_margin_auto = *v,
        ExtendedConfigPatch::MaxWordCandidates(v) => ext.max_word_candidates = (*v).min(8),
        ExtendedConfigPatch::SetToolEnabled { key, enabled } => {
            ext.tools_enabled.set_by_key(key, *enabled);
        }
    }
}
