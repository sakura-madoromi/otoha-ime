//! 离线守护进程 Unix Socket IPC 聚合与写操作转发。
//!
//! 通过 `otoha_host::ipc::call_rpc` 拉取 `get_studio_snapshot` 并委托解析器组装全量快照：
//! - 单次调用 `list_app_modes`（消除重复 IPC）；
//! - 完整解析 `status.supports_dag`、`status.trace_capture_active`、`config.trace_capture` 与 `get_trace_status`；
//! - 修正 `candidate_page_size` 默认 `7`、`beam_width` 默认 `0`（自动）与钳制范围 `0..=16`；
//! - 修正 `import_local_asset` 识别 `.safetensors` / `.sae_patch.safetensors` 为 SAE 补丁导入。

use std::time::Duration;

use anyhow::{Result, anyhow};
use otoha_host::ipc;
use otoha_protocol::types::{DoublePinyinDef, TraceCaptureConfig, UserPhrase, ZeroInitialMode};
use serde_json::{Value, json};

use super::assets::{active_model_for_patch, import_local_asset, toggle_pack};
use super::config::{
    parse_custom_keymap, parse_extended_config, parse_learning_status, parse_lexicon_info,
    parse_observed_app_modes, parse_orp_details,
};
use super::parse::{
    bool_field, build_diagnostics, build_offline_snapshot, fetch_learned_phrases,
    fetch_raw_user_phrases, fetch_stats, non_empty_str, normalize_app_mode_for_ui,
    parse_app_modes, parse_models, parse_packs, parse_sae_patches, parse_schemes, str_field,
};
use super::trace::get_trace_status;
use crate::data::{
    AppModeRule, ExtensionPackKind, FullUserPhraseEntry, StatsRange, StudioAction,
    StudioConfigSummary, StudioSnapshot, UserPhraseEntry,
};

const IPC_SHORT: Duration = Duration::from_secs(4);
const IPC_MEDIUM: Duration = Duration::from_secs(20);

/// 聚合拉取离线守护进程全量视图快照与前端环境体检项。
pub(crate) fn fetch_daemon_snapshot(endpoint: &str, range: StatsRange) -> StudioSnapshot {
    let Ok(raw) = ipc::call_rpc(
        endpoint,
        &json!({"type": "get_studio_snapshot", "tray": false}),
        IPC_SHORT,
    ) else {
        return build_offline_snapshot(endpoint, range);
    };

    let status = &raw["status"];
    let cfg_obj = &raw["config"]["config"];
    let runtime_version = str_field(status, "runtime_version");
    let active_model_id = non_empty_str(status, "model_id");
    let supports_dag = bool_field(status, "supports_dag", false);
    let trace_capture_active = bool_field(status, "trace_capture_active", false);

    // 仅发一次 `list_app_modes`，同时派生简化规则与完整观测条目。
    let app_modes_resp = ipc::call_rpc(endpoint, &json!({"type": "list_app_modes"}), IPC_SHORT).ok();
    let observed_app_modes = app_modes_resp
        .as_ref()
        .map(parse_observed_app_modes)
        .unwrap_or_default();
    let mut app_modes = app_modes_resp
        .as_ref()
        .map(parse_app_modes)
        .unwrap_or_default();
    if app_modes.is_empty()
        && let Some(overrides) = cfg_obj["app_mode_overrides"].as_object()
    {
        for (app_id, mode) in overrides {
            if let Some(m) = mode.as_str() {
                app_modes.push(AppModeRule {
                    app_id: app_id.clone(),
                    mode: normalize_app_mode_for_ui(m).to_owned(),
                });
            }
        }
    }

    let config = StudioConfigSummary {
        enabled: bool_field(status, "enabled", true),
        partial_completion_enabled: bool_field(status, "partial_completion_enabled", true),
        traditional_chinese: bool_field(status, "traditional_chinese", false),
        privacy_mode: bool_field(status, "privacy_mode", false),
        auto_privacy_on_password: false,
        candidate_page_size: cfg_obj["candidate_page_size"]
            .as_u64()
            .unwrap_or(7)
            .clamp(3, 9) as u8,
        beam_width: cfg_obj["beam_width"].as_u64().unwrap_or(0).min(16) as u8,
        input_scheme: non_empty_str(status, "input_scheme").unwrap_or_else(|| "full_pinyin".into()),
        app_modes,
        extended: parse_extended_config(cfg_obj),
    };

    let trace_capture: TraceCaptureConfig = serde_json::from_value(cfg_obj["trace_capture"].clone())
        .unwrap_or_default();
    let trace_status = get_trace_status(endpoint).ok();

    let models = parse_models(&raw["models"]["models"]);
    let sae_patches = parse_sae_patches(&raw["sae_patches"]["patches"]);
    let mut packs = parse_packs(&raw["lexicon_packs"]["packs"], ExtensionPackKind::Lexicon);
    packs.extend(parse_packs(&raw["rule_packs"]["packs"], ExtensionPackKind::Rule));

    let daemon_diag = ipc::call_rpc(endpoint, &json!({"type": "diagnostics"}), IPC_SHORT).ok();
    let custom_km_resp =
        ipc::call_rpc(endpoint, &json!({"type": "get_custom_keymap"}), IPC_SHORT).ok();
    let raw_phrases = fetch_raw_user_phrases(endpoint);
    let user_phrases: Vec<UserPhraseEntry> = raw_phrases
        .iter()
        .map(|p| UserPhraseEntry {
            code: p.code.clone(),
            text: p.text.clone(),
            weight: p.weight.max(0) as u32,
        })
        .collect();
    let user_phrases_full: Vec<FullUserPhraseEntry> = raw_phrases
        .into_iter()
        .map(|p| FullUserPhraseEntry {
            id: p.id,
            code: p.code,
            text: p.text,
            weight: p.weight,
            scheme_filter: p.scheme_filter,
            enabled: p.enabled,
        })
        .collect();
    let mut stats = fetch_stats(endpoint, range);
    stats.stats_paused = config.privacy_mode || !config.extended.stats_enabled;
    let studio_ver = env!("OTOHA_BUILD_VERSION");
    let version_mismatch = !runtime_version.is_empty() && runtime_version != studio_ver;

    StudioSnapshot {
        runtime_online: true,
        model_ready: bool_field(status, "model_ready", false),
        active_model_id,
        available_update_version: None,
        config,
        models,
        sae_patches,
        packs,
        updater: Default::default(),
        schemes: parse_schemes(&raw["schemes"]["schemes"]),
        user_phrases,
        learned_phrases: fetch_learned_phrases(endpoint),
        stats,
        diagnostics: build_diagnostics(endpoint, true, &runtime_version, daemon_diag.as_ref()),
        runtime_version,
        version_mismatch,
        supports_dag,
        trace_capture_active,
        trace_capture,
        trace_status,
        last_validated_trace_key: None,
        observed_app_modes,
        custom_keymap: custom_km_resp.as_ref().and_then(parse_custom_keymap),
        lexicon_info: parse_lexicon_info(&status["lexicon"]),
        learning_status: parse_learning_status(&raw["learning"])
            .or_else(|| parse_learning_status(&status["learning"])),
        user_phrases_full,
        orp_details: parse_orp_details(&raw["rule_packs"]["packs"]),
        updater_ext: Default::default(),
        last_export_content: None,
        last_imported_phrase_count: None,
        exit_requested: false,
    }
}

/// 将单条本地配置、资产或词库变更指令转发至离线守护进程。
pub(crate) fn apply_daemon_action(endpoint: &str, action: &StudioAction) -> Result<()> {
    match action {
        StudioAction::Refresh | StudioAction::RestartRuntime | StudioAction::SetStatsRange(_) => {
            Ok(())
        }
        StudioAction::SetEnabled(v) => patch_config(endpoint, json!({"enabled": v})),
        StudioAction::SetPartialCompletion(v) => {
            patch_config(endpoint, json!({"partial_completion_enabled": v}))
        }
        StudioAction::SetTraditional(v) => {
            patch_config(endpoint, json!({"traditional_chinese": v}))
        }
        StudioAction::SetPrivacyMode(v) => patch_config(endpoint, json!({"privacy_mode": v})),
        // `RuntimeConfig` 无 `auto_privacy_on_password` 字段，忽略写入避免污染 config.json。
        StudioAction::SetAutoPrivacyOnPassword(_) => Ok(()),
        StudioAction::SetCandidatePageSize(n) => {
            patch_config(endpoint, json!({"candidate_page_size": (*n).clamp(3, 9)}))
        }
        StudioAction::SetBeamWidth(n) => {
            patch_config(endpoint, json!({"beam_width": (*n).min(16)}))
        }
        StudioAction::SetInputScheme(id) => patch_config(endpoint, json!({"input_scheme": id})),
        StudioAction::SaveCustomKeymap { sh_key, ch_key, zh_key } => {
            let (sh, ch, zh) = (
                sh_key.chars().next().ok_or_else(|| anyhow!("sh 键不能为空"))?,
                ch_key.chars().next().ok_or_else(|| anyhow!("ch 键不能为空"))?,
                zh_key.chars().next().ok_or_else(|| anyhow!("zh 键不能为空"))?,
            );
            let mut keymap: DoublePinyinDef =
                ipc::call_rpc(endpoint, &json!({"type": "get_custom_keymap"}), IPC_SHORT)
                    .ok()
                    .and_then(|v| serde_json::from_value(v["keymap"].clone()).ok())
                    .unwrap_or_else(|| DoublePinyinDef {
                        id: "custom".to_owned(),
                        name: "自定义双拼".to_owned(),
                        description: "用户自定义双拼".to_owned(),
                        zero_initial_mode: ZeroInitialMode::FlypyZrm,
                        sh_key: sh,
                        ch_key: ch,
                        zh_key: zh,
                        finals: Default::default(),
                    });
            keymap.sh_key = sh.to_ascii_lowercase();
            keymap.ch_key = ch.to_ascii_lowercase();
            keymap.zh_key = zh.to_ascii_lowercase();
            if let Some(ve) = keymap.finals.get("ve").cloned()
                && !ve.is_empty()
                && keymap.finals.get("ue").is_none_or(Vec::is_empty)
            {
                keymap.finals.insert("ue".to_owned(), ve);
            }
            rpc_ok(endpoint, &json!({"type": "save_custom_keymap", "keymap": keymap}), IPC_SHORT)?;
            patch_config(endpoint, json!({"input_scheme": "custom"}))
        }
        StudioAction::SwitchModel(model_id) => rpc_ok(
            endpoint,
            &json!({"type": "switch_model", "model_id": model_id}),
            IPC_MEDIUM,
        ),
        StudioAction::ImportLocalAsset(source_path) => import_local_asset(endpoint, source_path),
        StudioAction::ActivateSaePatch(patch_id) => {
            let model_id = active_model_for_patch(endpoint, patch_id)?;
            rpc_ok(
                endpoint,
                &json!({"type": "activate_sae_patch", "model_id": model_id, "patch_id": patch_id}),
                IPC_SHORT,
            )
        }
        StudioAction::DeactivateSaePatch(patch_id) => {
            let model_id = active_model_for_patch(endpoint, patch_id)?;
            rpc_ok(
                endpoint,
                &json!({"type": "activate_sae_patch", "model_id": model_id, "patch_id": Value::Null}),
                IPC_SHORT,
            )
        }
        StudioAction::RemoveSaePatch(patch_id) => {
            let model_id = active_model_for_patch(endpoint, patch_id)?;
            rpc_ok(
                endpoint,
                &json!({"type": "remove_sae_patch", "model_id": model_id, "patch_id": patch_id}),
                IPC_SHORT,
            )
        }
        StudioAction::TogglePack { id, enabled } => toggle_pack(endpoint, id, *enabled),
        StudioAction::AddUserPhrase { code, text } => {
            let mut list = fetch_raw_user_phrases(endpoint);
            list.insert(
                0,
                UserPhrase {
                    id: String::new(),
                    code: code.trim().to_ascii_lowercase(),
                    text: text.trim().to_owned(),
                    weight: 100,
                    scheme_filter: String::new(),
                    enabled: true,
                },
            );
            rpc_ok(endpoint, &json!({"type": "save_user_phrases", "phrases": list}), IPC_SHORT)
        }
        StudioAction::RemoveUserPhrase { code, text } => {
            let mut list = fetch_raw_user_phrases(endpoint);
            list.retain(|p| !(p.code == *code && p.text == *text));
            rpc_ok(endpoint, &json!({"type": "save_user_phrases", "phrases": list}), IPC_SHORT)
        }
        StudioAction::ForgetLearnedPhrase(word) => {
            let pinyin_key = fetch_learned_phrases(endpoint)
                .into_iter()
                .find(|e| e.text == *word)
                .map(|e| e.pinyin)
                .unwrap_or_default();
            rpc_ok(
                endpoint,
                &json!({"type": "forget_learned_entry", "pinyin_key": pinyin_key, "word": word}),
                IPC_SHORT,
            )
        }
        StudioAction::ClearLearnedPhrases => rpc_ok(
            endpoint,
            &json!({"type": "clear_learning", "include_stats": false}),
            IPC_MEDIUM,
        ),
        StudioAction::ResetStats => rpc_ok(endpoint, &json!({"type": "reset_stats"}), IPC_SHORT),
        StudioAction::UpsertAppMode(rule) => {
            let mode = if rule.mode == "ascii" { "en" } else { "zh" };
            rpc_ok(
                endpoint,
                &json!({"type": "set_app_mode_override", "app": rule.app_id, "mode": mode}),
                IPC_SHORT,
            )
        }
        StudioAction::RemoveAppMode(app_id) => rpc_ok(
            endpoint,
            &json!({"type": "set_app_mode_override", "app": app_id, "mode": Value::Null}),
            IPC_SHORT,
        ),
        _ => Ok(()),
    }
}

fn patch_config(endpoint: &str, patch: Value) -> Result<()> {
    rpc_ok(endpoint, &json!({"type": "update_config", "patch": patch}), IPC_SHORT)
}

fn rpc_ok(endpoint: &str, req: &Value, timeout: Duration) -> Result<()> {
    let _ = ipc::call_rpc(endpoint, req, timeout).map_err(anyhow::Error::new)?;
    Ok(())
}
