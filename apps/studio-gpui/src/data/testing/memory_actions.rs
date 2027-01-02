//! `MemoryBackend` 对扩展动作（`StudioActionExt`）的内存模拟实现。

use anyhow::{Result, bail};

use super::memory_config_patch::apply_config_patch;
use crate::data::actions::StudioActionExt;
use crate::data::models::{
    AppModeEntrySummary, ModelSummary, SaePatchSummary, StatsSnapshot, StudioSnapshot,
    TraceKeyInfo, TraceStatus, UserPhraseEntry,
};
use crate::data::rpc::trace::validate_and_build_trace_patch;

pub(super) fn apply_ext_action(snap: &mut StudioSnapshot, ext: &StudioActionExt) -> Result<()> {
    match ext {
        StudioActionExt::UpdateFluentUiPrefs(_) | StudioActionExt::OpenExternalUrl(_) | StudioActionExt::OpenTraceDir => {}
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
        StudioActionExt::ResetAppMode { app } => {
            for entry in &mut snap.observed_app_modes {
                if app.as_deref().is_none_or(|target| entry.app == target) {
                    entry.zh_score = 0.0;
                    entry.en_score = 0.0;
                    entry.en_ratio = 0.0;
                    entry.learned_mode = "neutral".to_owned();
                }
            }
        }
        StudioActionExt::SaveFullCustomKeymap(keymap) => {
            snap.custom_keymap = Some(keymap.clone());
            snap.config.input_scheme = "custom".to_owned();
        }
        StudioActionExt::ImportSaePatchForModel { model_id, source_path, auto_activate } => {
            let id = source_path.rsplit('/').next().unwrap_or(source_path).to_owned();
            snap.sae_patches.push(SaePatchSummary {
                id: id.clone(),
                name: id,
                target_model_id: model_id.clone(),
                active: *auto_activate,
                size_label: "48.0 KiB".to_owned(),
                ..SaePatchSummary::default()
            });
        }
        StudioActionExt::ActivateSaePatchForModel { model_id, patch_id } => {
            for p in &mut snap.sae_patches {
                if p.target_model_id == *model_id {
                    p.active = p.id == *patch_id;
                }
            }
        }
        StudioActionExt::DeactivateSaePatchForModel { model_id } => {
            for p in &mut snap.sae_patches {
                if p.target_model_id == *model_id {
                    p.active = false;
                }
            }
        }
        StudioActionExt::RemoveSaePatchForModel { model_id, patch_id } => {
            snap.sae_patches
                .retain(|p| !(p.target_model_id == *model_id && p.id == *patch_id));
        }
        StudioActionExt::DownloadOnlineModel(model_id) => {
            install_online_model(snap, model_id, true);
        }
        StudioActionExt::DownloadOnlineModelWithOptions { model_id, auto_switch } => {
            install_online_model(snap, model_id, *auto_switch);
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
                    author: String::new(),
                    license: String::new(),
                    min_runtime_version: String::new(),
                    domain_tags: Vec::new(),
                    permissions: Vec::new(),
                    path: String::new(),
                    script_count: 0,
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
        StudioActionExt::UpdateOrpSettingsBatch { rule_id, settings } => {
            if let Some(detail) = snap.orp_details.iter_mut().find(|d| d.rule_id == *rule_id) {
                for (k, v) in settings {
                    detail.effective_settings.insert(k.clone(), v.clone());
                }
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
            let mut imported = 0u64;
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
                imported += 1;
            }
            snap.last_imported_phrase_count = Some(imported);
        }
        StudioActionExt::ForgetLearnedEntry { pinyin_key, word } => {
            snap.learned_phrases
                .retain(|p| !(p.pinyin == *pinyin_key && p.text == *word));
        }
        StudioActionExt::ClearLearning { include_stats } => {
            snap.learned_phrases.clear();
            if *include_stats {
                let range = snap.stats.range;
                snap.stats = StatsSnapshot { range, ..StatsSnapshot::default() };
            }
        }
        StudioActionExt::SubmitUpdateConsentFull { allow_updates, allow_telemetry, auto_update_model } => {
            snap.updater.consent_decided = true;
            snap.updater.update_check_enabled = *allow_updates;
            snap.updater.telemetry_enabled = *allow_updates && *allow_telemetry;
            snap.updater.auto_update_model = *auto_update_model;
        }
        StudioActionExt::PatchUpdaterSettings {
            channel,
            update_check_enabled,
            auto_update_model,
            auto_update_packs,
            model_update_scope,
            auto_download_app_update,
            telemetry_enabled,
            custom_endpoint,
        } => {
            if let Some(c) = channel { snap.updater.channel = *c; }
            if let Some(v) = update_check_enabled { snap.updater.update_check_enabled = *v; }
            if let Some(v) = auto_update_model { snap.updater.auto_update_model = *v; }
            if let Some(v) = auto_update_packs { snap.updater_ext.auto_update_packs = *v; }
            if let Some(s) = model_update_scope { snap.updater_ext.model_update_scope = s.clone(); }
            if let Some(v) = auto_download_app_update { snap.updater_ext.auto_download_app_update = *v; }
            if let Some(v) = telemetry_enabled { snap.updater.telemetry_enabled = snap.updater.update_check_enabled && *v; }
            if let Some(ep) = custom_endpoint {
                snap.updater.custom_endpoint = (!ep.trim().is_empty()).then(|| ep.trim().to_owned());
            }
        }
        StudioActionExt::EnableOnlineAndFetchModel => {
            snap.updater.update_check_enabled = true;
            snap.updater.auto_update_model = true;
        }
        StudioActionExt::DownloadAppUpdateVersion(ver) => {
            snap.updater.staged_app_version = Some(ver.clone());
        }
        StudioActionExt::ApplyAppUpdateVersion(ver) => {
            snap.updater.current_version = ver.clone();
            snap.updater.staged_app_version = None;
            snap.exit_requested = true;
        }
        StudioActionExt::SetOfflineMode(offline) => {
            snap.updater.update_check_enabled = !*offline;
            if *offline { snap.updater.telemetry_enabled = false; }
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
        StudioActionExt::RefreshTraceStatus => {
            if snap.trace_status.is_none() {
                snap.trace_status = Some(TraceStatus::default());
            }
        }
        StudioActionExt::ValidateTracePublicKey(armored) => {
            let clean = crate::data::validate_public_key_bytes(armored.as_bytes())?;
            snap.last_validated_trace_key = Some(TraceKeyInfo {
                fingerprint: "0123456789ABCDEF0123456789ABCDEF01234567".to_owned(),
                primary_uid: "Otoha Dev <dev@otoha.local>".to_owned(),
                encryption_subkey_alg: "Cv25519".to_owned(),
                expires_at: None,
                armored_public_key: clean,
            });
        }
        StudioActionExt::ValidateTracePublicKeyFile(path) => {
            let bytes = std::fs::read(path)?;
            let clean = crate::data::validate_public_key_bytes(&bytes)?;
            snap.last_validated_trace_key = Some(TraceKeyInfo {
                fingerprint: "0123456789ABCDEF0123456789ABCDEF01234567".to_owned(),
                primary_uid: "Otoha File <file@otoha.local>".to_owned(),
                encryption_subkey_alg: "Cv25519".to_owned(),
                expires_at: None,
                armored_public_key: clean,
            });
        }
        StudioActionExt::EnableTraceCapture { recipient_public_key, consented_at, consent_manifest_version } => {
            let patch = crate::data::TraceCaptureConfigPatch {
                enabled: Some(true),
                recipient_public_key: Some(recipient_public_key.clone()),
                consented_at: Some(Some(consented_at.clone())),
                consent_manifest_version: Some(*consent_manifest_version),
                ..Default::default()
            };
            let validated = validate_and_build_trace_patch(&patch)?;
            snap.trace_capture.apply_patch(validated);
            snap.trace_capture_active = !snap.config.privacy_mode;
        }
        StudioActionExt::DisableTraceCapture { .. } => {
            snap.trace_capture.enabled = false;
            snap.trace_capture_active = false;
        }
        StudioActionExt::PatchTraceCapture(patch) => {
            let validated = validate_and_build_trace_patch(patch)?;
            snap.trace_capture.apply_patch(validated);
        }
        StudioActionExt::FlushTraceNow | StudioActionExt::ClearTraceData => {
            if let Some(st) = &mut snap.trace_status {
                st.buffered_records = 0;
                st.buffered_bytes = 0;
                if matches!(ext, StudioActionExt::ClearTraceData) {
                    st.disk_files = 0;
                    st.disk_bytes = 0;
                }
            }
        }
    }
    Ok(())
}

fn install_online_model(snap: &mut StudioSnapshot, model_id: &str, auto_switch: bool) {
    if !snap.models.iter().any(|m| m.id == model_id) {
        snap.models.push(ModelSummary {
            id: model_id.to_owned(),
            active: auto_switch,
            valid: true,
            compatible: true,
            ..ModelSummary::default()
        });
    }
    if auto_switch {
        for m in &mut snap.models {
            m.active = m.id == model_id;
        }
        snap.active_model_id = Some(model_id.to_owned());
    }
}
