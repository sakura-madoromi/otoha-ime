//! `MemoryBackend` 对 Stage 3 扩展动作（`StudioActionExt`）的内存模拟实现。
//!
//! 单独拆出以保持 `memory_backend.rs` ≤ 350 行。

use anyhow::{Result, bail};

use crate::data::actions::{ExtendedConfigPatch, StudioActionExt};
use crate::data::models::StudioSnapshot;
use crate::data::models::UserPhraseEntry;
use crate::data::models::AppModeEntrySummary;

pub(super) fn apply_ext_action(snap: &mut StudioSnapshot, ext: &StudioActionExt) -> Result<()> {
    match ext {
        StudioActionExt::UpdateFluentUiPrefs(_) => {}
        StudioActionExt::PatchConfig(patch) => apply_config_patch(snap, patch),
        StudioActionExt::SetAppModeState { app, mode } => {
            let trimmed = app.trim();
            if trimmed.is_empty() {
                bail!("应用标识不能为空");
            }
            let normalized = mode
                .as_deref()
                .filter(|m| matches!(*m, "zh" | "en"))
                .map(str::to_owned);
            if let Some(entry) = snap.observed_app_modes.iter_mut().find(|e| e.app == trimmed) {
                entry.override_mode = normalized.clone();
                entry.effective_mode = normalized.clone().unwrap_or_else(|| entry.learned_mode.clone());
            } else {
                snap.observed_app_modes.push(AppModeEntrySummary {
                    app: trimmed.to_owned(),
                    zh_score: 0.0,
                    en_score: 0.0,
                    en_ratio: 0.0,
                    learned_mode: "neutral".to_owned(),
                    override_mode: normalized.clone(),
                    effective_mode: normalized.clone().unwrap_or_else(|| "zh".to_owned()),
                    updated_at: 0,
                });
            }
            snap.config.app_modes.retain(|r| r.app_id != trimmed);
            if let Some(m) = normalized {
                snap.config.app_modes.push(crate::data::AppModeRule {
                    app_id: trimmed.to_owned(),
                    mode: if m == "en" { "ascii".to_owned() } else { "chinese".to_owned() },
                });
            }
        }
        StudioActionExt::ResetAppMode { app } => match app.as_deref() {
            Some(target) => {
                for entry in &mut snap.observed_app_modes {
                    if entry.app == target {
                        entry.zh_score = 0.0;
                        entry.en_score = 0.0;
                        entry.en_ratio = 0.0;
                        entry.learned_mode = "neutral".to_owned();
                    }
                }
            }
            None => {
                for entry in &mut snap.observed_app_modes {
                    entry.zh_score = 0.0;
                    entry.en_score = 0.0;
                    entry.en_ratio = 0.0;
                    entry.learned_mode = "neutral".to_owned();
                }
            }
        },
        StudioActionExt::SaveFullCustomKeymap(keymap) => {
            snap.custom_keymap = Some(keymap.clone());
            snap.config.input_scheme = "custom".to_owned();
        }
        StudioActionExt::ImportSaePatchForModel { model_id, source_path, auto_activate } => {
            let id = source_path.rsplit('/').next().unwrap_or(source_path).to_owned();
            snap.sae_patches.push(crate::data::SaePatchSummary {
                id: id.clone(),
                name: id,
                target_model_id: model_id.clone(),
                active: *auto_activate,
                size_label: "1.6 MiB".to_owned(),
            });
        }
        StudioActionExt::DownloadOnlineModel(model_id) => {
            if !snap.models.iter().any(|m| m.id == *model_id) {
                snap.models.push(crate::data::ModelSummary {
                    id: model_id.clone(),
                    active: true,
                    valid: true,
                    compatible: true,
                });
            }
            for m in &mut snap.models {
                m.active = m.id == *model_id;
            }
            snap.active_model_id = Some(model_id.clone());
        }
        StudioActionExt::DownloadOnlinePack { kind, id } => {
            if !snap.packs.iter().any(|p| p.kind == *kind && p.id == *id) {
                snap.packs.push(crate::data::ExtensionPackSummary {
                    id: id.clone(),
                    name: id.clone(),
                    kind: *kind,
                    version: "1.0.0".to_owned(),
                    enabled: true,
                    entry_count: 100,
                    order_index: Some(snap.packs.len() as u32),
                    description: String::new(),
                    role: String::new(),
                    size_bytes: 12_345,
                    valid: true,
                    error: None,
                    has_tripped_script: false,
                });
            }
        }
        StudioActionExt::RemovePack { kind, id } => {
            snap.packs.retain(|p| !(p.kind == *kind && p.id == *id));
        }
        StudioActionExt::ReorderPacks { kind, ordered_ids } => {
            for (idx, id) in ordered_ids.iter().enumerate() {
                if let Some(p) = snap.packs.iter_mut().find(|p| p.kind == *kind && p.id == *id) {
                    p.order_index = Some(idx as u32);
                }
            }
        }
        StudioActionExt::UpdateOrpSetting { rule_id, key, value_json } => {
            if let Some(detail) = snap.orp_details.iter_mut().find(|d| d.rule_id == *rule_id) {
                detail.effective_settings.insert(key.clone(), value_json.clone());
            }
        }
        StudioActionExt::SaveFullUserPhrases(list) => {
            snap.user_phrases_full = list.clone();
            snap.user_phrases = list
                .iter()
                .map(|p| UserPhraseEntry {
                    code: p.code.clone(),
                    text: p.text.clone(),
                    weight: p.weight.max(0) as u32,
                })
                .collect();
        }
        StudioActionExt::ImportUserPhrasesText { raw_text, merge } => {
            if !*merge {
                snap.user_phrases_full.clear();
            }
            for line in raw_text.lines().filter(|l| !l.trim().is_empty()) {
                let mut parts = line.split('\t');
                let (Some(code), Some(text)) = (parts.next(), parts.next()) else { continue };
                snap.user_phrases_full.push(crate::data::FullUserPhraseEntry {
                    id: String::new(),
                    code: code.trim().to_owned(),
                    text: text.trim().to_owned(),
                    weight: 100,
                    scheme_filter: String::new(),
                    enabled: true,
                });
            }
        }
        StudioActionExt::SetOfflineMode(offline) => {
            snap.updater.update_check_enabled = !*offline;
            if *offline {
                snap.updater.telemetry_enabled = false;
            }
        }
        StudioActionExt::SetAutoUpdatePacks(v) => snap.updater_ext.auto_update_packs = *v,
        StudioActionExt::DismissAnnouncement(id) => {
            snap.updater_ext.active_announcements.retain(|a| a.id != *id);
        }
        StudioActionExt::ResetTelemetryId => {
            snap.updater_ext.client_id = Some("00000000-0000-4000-8000-000000000001".to_owned());
        }
        StudioActionExt::ExportStats { format } => {
            snap.last_export_content = Some(match format.as_str() {
                "csv" => "day,chars\n2027-01-02,2480\n".to_owned(),
                _ => "{\"range\":\"7d\",\"chars_total\":16660}".to_owned(),
            });
        }
    }
    Ok(())
}

fn apply_config_patch(snap: &mut StudioSnapshot, patch: &ExtendedConfigPatch) {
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
