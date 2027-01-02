//! 守护进程扩展写操作、ORP 参数合并、Trace 操作与统计脱敏导出 RPC 桥接。

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result};
use otoha_host::ipc;
use serde_json::{Map, Value, json};

use super::config::{custom_keymap_to_protocol, to_protocol_user_phrases};
use super::patch_json::build_config_patch_json;
use super::trace;
use crate::data::models::{TraceCaptureConfigPatch, TraceKeyInfo};
use crate::data::{ExtensionPackKind, StatsRange, StudioActionExt};
use crate::platform;

const IPC_SHORT: Duration = Duration::from_secs(4);
const IPC_MEDIUM: Duration = Duration::from_secs(20);

/// 守护进程扩展动作附带回传结果（供 `LinuxRuntimeBackend` 缓存至下次快照）。
#[derive(Debug, Default)]
pub(crate) struct ExtActionOutcome {
    pub exported_stats: Option<String>,
    pub imported_phrase_count: Option<u64>,
    pub validated_trace_key: Option<TraceKeyInfo>,
}

/// 将单条或批量 ORP 参数更新合并进已有 `rule_pack_settings[rule_id]`，避免整表覆写丢失其余参数。
pub(crate) fn merge_orp_settings_patch(
    current_cfg: &Value,
    rule_id: &str,
    updates: &BTreeMap<String, Value>,
) -> Value {
    let existing = current_cfg
        .get("config")
        .unwrap_or(current_cfg)
        .get("rule_pack_settings")
        .and_then(|m| m.get(rule_id))
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_else(Map::new);
    let mut merged = existing;
    for (k, v) in updates {
        merged.insert(k.clone(), v.clone());
    }
    json!({
        "rule_pack_settings": {
            rule_id: Value::Object(merged)
        }
    })
}

/// 执行经守护进程处理的扩展动作并返回附加结果。
pub(crate) fn apply_ext_daemon_action(
    endpoint: &str,
    ext: &StudioActionExt,
    stats_range: StatsRange,
) -> Result<ExtActionOutcome> {
    let mut outcome = ExtActionOutcome::default();
    match ext {
        StudioActionExt::PatchConfig(patch) => {
            let body = build_config_patch_json(endpoint, patch);
            rpc_ok(endpoint, &json!({"type": "update_config", "patch": body}), IPC_SHORT)?;
        }
        StudioActionExt::SetAppModeState { app, mode } => {
            let mode_val = match mode.as_deref() {
                Some("zh") => Value::String("zh".to_owned()),
                Some("en") => Value::String("en".to_owned()),
                _ => Value::Null,
            };
            rpc_ok(
                endpoint,
                &json!({"type": "set_app_mode_override", "app": app, "mode": mode_val}),
                IPC_SHORT,
            )?;
        }
        StudioActionExt::ResetAppMode { app } => {
            rpc_ok(endpoint, &json!({"type": "reset_app_mode", "app": app}), IPC_SHORT)?;
        }
        StudioActionExt::SaveFullCustomKeymap(keymap) => {
            let proto = custom_keymap_to_protocol(keymap)?;
            rpc_ok(endpoint, &json!({"type": "save_custom_keymap", "keymap": proto}), IPC_SHORT)?;
            rpc_ok(
                endpoint,
                &json!({"type": "update_config", "patch": {"input_scheme": "custom"}}),
                IPC_SHORT,
            )?;
        }
        StudioActionExt::ImportSaePatchForModel {
            model_id,
            source_path,
            auto_activate,
        } => {
            rpc_ok(
                endpoint,
                &json!({
                    "type": "import_sae_patch",
                    "model_id": model_id,
                    "source_path": source_path,
                    "auto_activate": auto_activate,
                }),
                IPC_MEDIUM,
            )?;
        }
        StudioActionExt::ActivateSaePatchForModel { model_id, patch_id } => {
            rpc_ok(
                endpoint,
                &json!({"type": "activate_sae_patch", "model_id": model_id, "patch_id": patch_id}),
                IPC_SHORT,
            )?;
        }
        StudioActionExt::DeactivateSaePatchForModel { model_id } => {
            rpc_ok(
                endpoint,
                &json!({"type": "activate_sae_patch", "model_id": model_id, "patch_id": Value::Null}),
                IPC_SHORT,
            )?;
        }
        StudioActionExt::RemoveSaePatchForModel { model_id, patch_id } => {
            rpc_ok(
                endpoint,
                &json!({"type": "remove_sae_patch", "model_id": model_id, "patch_id": patch_id}),
                IPC_SHORT,
            )?;
        }
        StudioActionExt::RemovePack { kind, id } => {
            let req = if *kind == ExtensionPackKind::Lexicon {
                json!({"type": "remove_lexicon_pack", "lexicon_id": id})
            } else {
                json!({"type": "remove_rule_pack", "rule_id": id})
            };
            rpc_ok(endpoint, &req, IPC_SHORT)?;
        }
        StudioActionExt::ReorderPacks { kind, ordered_ids } => {
            let field = if *kind == ExtensionPackKind::Lexicon {
                "enabled_lexicon_packs"
            } else {
                "enabled_rule_packs"
            };
            rpc_ok(
                endpoint,
                &json!({"type": "update_config", "patch": { field: ordered_ids }}),
                IPC_SHORT,
            )?;
        }
        StudioActionExt::UpdateOrpSetting { rule_id, key, value_json } => {
            let parsed: Value = serde_json::from_str(value_json)
                .with_context(|| format!("ORP 参数值不是合法 JSON: {value_json}"))?;
            let current_cfg = ipc::call_rpc(endpoint, &json!({"type": "get_config"}), IPC_SHORT)
                .unwrap_or_else(|_| json!({}));
            let mut updates = BTreeMap::new();
            updates.insert(key.clone(), parsed);
            let patch = merge_orp_settings_patch(&current_cfg, rule_id, &updates);
            rpc_ok(endpoint, &json!({"type": "update_config", "patch": patch}), IPC_SHORT)?;
        }
        StudioActionExt::UpdateOrpSettingsBatch { rule_id, settings } => {
            let mut updates = BTreeMap::new();
            for (k, raw) in settings {
                let parsed: Value = serde_json::from_str(raw)
                    .with_context(|| format!("ORP 参数 `{k}` 值不是合法 JSON: {raw}"))?;
                updates.insert(k.clone(), parsed);
            }
            let current_cfg = ipc::call_rpc(endpoint, &json!({"type": "get_config"}), IPC_SHORT)
                .unwrap_or_else(|_| json!({}));
            let patch = merge_orp_settings_patch(&current_cfg, rule_id, &updates);
            rpc_ok(endpoint, &json!({"type": "update_config", "patch": patch}), IPC_SHORT)?;
        }
        StudioActionExt::SaveFullUserPhrases(items) => {
            let phrases = to_protocol_user_phrases(items);
            rpc_ok(endpoint, &json!({"type": "save_user_phrases", "phrases": phrases}), IPC_SHORT)?;
        }
        StudioActionExt::ImportUserPhrasesText { raw_text, merge } => {
            let resp = ipc::call_rpc(
                endpoint,
                &json!({"type": "import_user_phrases", "raw_text": raw_text, "merge": merge}),
                IPC_SHORT,
            )
            .map_err(anyhow::Error::new)?;
            outcome.imported_phrase_count = resp["imported_count"]
                .as_u64()
                .or_else(|| resp["count"].as_u64());
        }
        StudioActionExt::ForgetLearnedEntry { pinyin_key, word } => {
            rpc_ok(
                endpoint,
                &json!({"type": "forget_learned_entry", "pinyin_key": pinyin_key, "word": word}),
                IPC_SHORT,
            )?;
        }
        StudioActionExt::ClearLearning { include_stats } => {
            rpc_ok(
                endpoint,
                &json!({"type": "clear_learning", "include_stats": include_stats}),
                IPC_MEDIUM,
            )?;
        }
        StudioActionExt::ExportStats { format } => {
            let resp = ipc::call_rpc(
                endpoint,
                &json!({
                    "type": "export_stats",
                    "range": stats_range.as_key(),
                    "format": format,
                }),
                IPC_SHORT,
            )
            .map_err(anyhow::Error::new)?;
            outcome.exported_stats = resp["content"].as_str().map(str::to_owned);
        }
        StudioActionExt::OpenExternalUrl(url) => {
            platform::default_host().open_external_url(url)?;
        }
        StudioActionExt::RefreshTraceStatus => {
            let _ = trace::get_trace_status(endpoint)?;
        }
        StudioActionExt::ValidateTracePublicKey(armored) => {
            outcome.validated_trace_key = Some(trace::validate_trace_public_key(endpoint, armored)?);
        }
        StudioActionExt::ValidateTracePublicKeyFile(path) => {
            outcome.validated_trace_key =
                Some(trace::validate_trace_public_key_file(endpoint, Path::new(path))?);
        }
        StudioActionExt::EnableTraceCapture {
            recipient_public_key,
            consented_at,
            consent_manifest_version,
        } => {
            let patch = TraceCaptureConfigPatch {
                enabled: Some(true),
                recipient_public_key: Some(recipient_public_key.clone()),
                consented_at: Some(Some(consented_at.clone())),
                consent_manifest_version: Some(*consent_manifest_version),
                ..TraceCaptureConfigPatch::default()
            };
            trace::update_trace_capture_config(endpoint, &patch)?;
        }
        StudioActionExt::DisableTraceCapture { discard_buffer } => {
            let patch = TraceCaptureConfigPatch {
                enabled: Some(false),
                discard_buffer: Some(*discard_buffer),
                ..TraceCaptureConfigPatch::default()
            };
            trace::update_trace_capture_config(endpoint, &patch)?;
        }
        StudioActionExt::PatchTraceCapture(patch) => {
            trace::update_trace_capture_config(endpoint, patch)?;
        }
        StudioActionExt::FlushTraceNow => {
            let _ = trace::flush_trace_now(endpoint)?;
        }
        StudioActionExt::ClearTraceData => {
            let _ = trace::clear_trace_data(endpoint)?;
        }
        StudioActionExt::OpenTraceDir => {
            let host = platform::default_host();
            let _ = trace::open_trace_dir(endpoint, host.as_ref())?;
        }
        _ => {}
    }
    Ok(outcome)
}

fn rpc_ok(endpoint: &str, req: &Value, timeout: Duration) -> Result<()> {
    let _ = ipc::call_rpc(endpoint, req, timeout).map_err(anyhow::Error::new)?;
    Ok(())
}
