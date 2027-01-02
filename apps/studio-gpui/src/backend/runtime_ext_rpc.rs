//! Stage 3 守护进程扩展写操作与统计脱敏导出 RPC 桥接。
//!
//! 单独拆出以维持 `runtime_rpc.rs` ≤ 350 行。

use std::time::Duration;

use anyhow::{Context, Result};
use otoha_host::ipc;
use serde_json::{Value, json};

use super::runtime_config_ext::{custom_keymap_to_protocol, to_protocol_user_phrases};
use super::runtime_patch_json::build_config_patch_json;
use crate::state::{ExtensionPackKind, StatsRange, StudioActionExt};

const IPC_SHORT: Duration = Duration::from_secs(4);
const IPC_MEDIUM: Duration = Duration::from_secs(20);

/// 执行经守护进程处理的 Stage 3 扩展动作；若为 `ExportStats` 则返回脱敏导出文本。
pub(super) fn apply_ext_daemon_action(
    endpoint: &str,
    ext: &StudioActionExt,
    stats_range: StatsRange,
) -> Result<Option<String>> {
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
            rpc_ok(
                endpoint,
                &json!({"type": "reset_app_mode", "app": app}),
                IPC_SHORT,
            )?;
        }
        StudioActionExt::SaveFullCustomKeymap(keymap) => {
            let proto = custom_keymap_to_protocol(keymap)?;
            rpc_ok(
                endpoint,
                &json!({"type": "save_custom_keymap", "keymap": proto}),
                IPC_SHORT,
            )?;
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
        StudioActionExt::UpdateOrpSetting {
            rule_id,
            key,
            value_json,
        } => {
            let parsed: Value = serde_json::from_str(value_json)
                .with_context(|| format!("ORP 参数值不是合法 JSON: {value_json}"))?;
            let patch = json!({
                "rule_pack_settings": {
                    rule_id: { key: parsed }
                }
            });
            rpc_ok(endpoint, &json!({"type": "update_config", "patch": patch}), IPC_SHORT)?;
        }
        StudioActionExt::SaveFullUserPhrases(items) => {
            let phrases = to_protocol_user_phrases(items);
            rpc_ok(
                endpoint,
                &json!({"type": "save_user_phrases", "phrases": phrases}),
                IPC_SHORT,
            )?;
        }
        StudioActionExt::ImportUserPhrasesText { raw_text, merge } => {
            rpc_ok(
                endpoint,
                &json!({"type": "import_user_phrases", "raw_text": raw_text, "merge": merge}),
                IPC_SHORT,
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
            return Ok(resp["content"].as_str().map(str::to_owned));
        }
        _ => {}
    }
    Ok(None)
}

fn rpc_ok(endpoint: &str, req: &Value, timeout: Duration) -> Result<()> {
    let _ = ipc::call_rpc(endpoint, req, timeout).map_err(anyhow::Error::new)?;
    Ok(())
}
