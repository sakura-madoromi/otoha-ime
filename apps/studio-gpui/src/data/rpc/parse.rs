//! 离线守护进程 JSON 响应解析器（模型、SAE、扩展包、方案、短语、统计与诊断）。
//!
//! 完整解析 17 字段 `ModelInfo`、`InstalledSaePatch`、`InstalledLexiconPack`、`InstalledRulePack`。

use std::collections::HashSet;
use std::time::Duration;

use otoha_host::{ipc, service};
use otoha_protocol::types::UserPhrase;
use serde_json::{Value, json};

use super::metrics::{parse_learned_entries, parse_stats_report};
use crate::data::{
    AppModeRule, DiagnosticCheck, DiagnosticReport, DiagnosticSeverity, ExtensionPackKind,
    ExtensionPackSummary, KeyCapMeta, LearnedPhraseEntry, ModelSummary, SaePatchSummary,
    SchemeSummary, StatsRange, StatsSnapshot, StudioSnapshot, format_byte_size,
};

const IPC_SHORT: Duration = Duration::from_secs(4);

pub(crate) fn build_offline_snapshot(endpoint: &str, range: StatsRange) -> StudioSnapshot {
    StudioSnapshot {
        runtime_online: false,
        stats: StatsSnapshot { range, ..StatsSnapshot::default() },
        diagnostics: build_diagnostics(endpoint, false, "", None),
        ..StudioSnapshot::default()
    }
}

pub(crate) fn build_diagnostics(
    endpoint: &str,
    online: bool,
    version: &str,
    daemon_diag: Option<&Value>,
) -> DiagnosticReport {
    let frontend = service::collect_frontend_doctor_checks();
    merge_diagnostic_checks(endpoint, online, version, daemon_diag, &frontend)
}

pub(crate) fn merge_diagnostic_checks(
    endpoint: &str,
    online: bool,
    version: &str,
    daemon_diag: Option<&Value>,
    frontend_checks: &[Value],
) -> DiagnosticReport {
    let mut seen_ids = HashSet::new();
    let mut checks = vec![DiagnosticCheck {
        id: "runtime_ipc".to_owned(),
        title: "推理守护进程 Unix Socket".to_owned(),
        severity: if online { DiagnosticSeverity::Ok } else { DiagnosticSeverity::Error },
        summary: if online {
            format!("已连接本地离线守护进程 v{version}")
        } else {
            format!("无法连接本地守护进程（{endpoint}）")
        },
        suggestion: (!online).then(|| "点击右上角「重启后台守护进程」尝试恢复连接".to_owned()),
    }];
    seen_ids.insert("runtime_ipc".to_owned());

    if let Some(arr) = daemon_diag.and_then(|v| v["checks"].as_array()) {
        for raw in arr {
            let item = parse_diagnostic_check(raw);
            if item.id.is_empty() || seen_ids.insert(item.id.clone()) {
                checks.push(item);
            }
        }
    }
    for raw in frontend_checks {
        let item = parse_diagnostic_check(raw);
        if item.id.is_empty() || seen_ids.insert(item.id.clone()) {
            checks.push(item);
        }
    }
    DiagnosticReport {
        runtime_version: version.to_owned(),
        service_endpoint: endpoint.to_owned(),
        checks,
    }
}

fn parse_diagnostic_check(raw: &Value) -> DiagnosticCheck {
    let severity = match raw["status"].as_str().unwrap_or("ok") {
        "ok" | "pass" => DiagnosticSeverity::Ok,
        "warn" | "warning" => DiagnosticSeverity::Warning,
        _ => DiagnosticSeverity::Error,
    };
    DiagnosticCheck {
        id: str_field(raw, "id"),
        title: non_empty_str(raw, "title").unwrap_or_else(|| str_field(raw, "name")),
        severity,
        summary: non_empty_str(raw, "detail").unwrap_or_else(|| str_field(raw, "message")),
        suggestion: non_empty_str(raw, "suggestion").or_else(|| non_empty_str(raw, "hint")),
    }
}

/// 解析全部 17 项 `ModelInfo` 协议字段。
pub(crate) fn parse_models(val: &Value) -> Vec<ModelSummary> {
    val.as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|m| {
                    let id = m["id"].as_str()?.to_owned();
                    Some(ModelSummary {
                        display_name: non_empty_str(m, "display_name")
                            .unwrap_or_else(|| id.clone()),
                        id,
                        active: bool_field(m, "active", false),
                        valid: bool_field(m, "valid", true),
                        compatible: bool_field(m, "compatible", true),
                        path: str_field(m, "path"),
                        spec_version: str_field(m, "spec_version"),
                        format_version: m["format_version"].as_u64().unwrap_or(2) as u32,
                        size_bytes: m["size_bytes"].as_u64().unwrap_or(0),
                        checkpoint_sha256: str_field(m, "checkpoint_sha256"),
                        incompatibility_reason: non_empty_str(m, "incompatibility_reason"),
                        required_capabilities: str_vec_field(m, "required_capabilities"),
                        source: str_field(m, "source"),
                        read_only: bool_field(m, "read_only", false),
                        min_runtime_version: str_field(m, "min_runtime_version"),
                        license: str_field(m, "license"),
                        lexicon_sha256_prefix: str_field(m, "lexicon_sha256_prefix"),
                        step: m["step"].as_u64().unwrap_or(0),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// 解析完整 `InstalledSaePatch` 协议字段并自适应格式化体积（`B` / `KiB` / `MiB`）。
pub(crate) fn parse_sae_patches(val: &Value) -> Vec<SaePatchSummary> {
    val.as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|p| {
                    let id = p["patch_id"].as_str()?.to_owned();
                    let bytes = p["size_bytes"]
                        .as_u64()
                        .or_else(|| p["file_size_bytes"].as_u64())
                        .unwrap_or(0);
                    Some(SaePatchSummary {
                        name: non_empty_str(p, "patch_name")
                            .or_else(|| non_empty_str(p, "display_name"))
                            .unwrap_or_else(|| id.clone()),
                        id,
                        target_model_id: str_field(p, "model_id"),
                        active: bool_field(p, "active", false),
                        size_label: format_byte_size(bytes),
                        source: non_empty_str(p, "source").unwrap_or_else(|| "external".to_owned()),
                        sites: str_vec_field(p, "sites"),
                        total_features: p["total_features"].as_u64().unwrap_or(0) as usize,
                        checkpoint_sha256: str_field(p, "checkpoint_sha256"),
                        size_bytes: bytes,
                        edits_json: non_empty_str(p, "edits_json"),
                        imported_at: non_empty_str(p, "imported_at"),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// 解析完整 OLP / ORP 扩展包元数据。
pub(crate) fn parse_packs(val: &Value, kind: ExtensionPackKind) -> Vec<ExtensionPackSummary> {
    let id_key = if kind == ExtensionPackKind::Lexicon { "lexicon_id" } else { "rule_id" };
    val.as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|p| {
                    let id = p[id_key].as_str()?.to_owned();
                    let has_tripped = p["health"]
                        .as_array()
                        .is_some_and(|hs| hs.iter().any(|h| bool_field(h, "tripped", false)));
                    let script_count = p["script_count"].as_u64().unwrap_or(0) as u32;
                    Some(ExtensionPackSummary {
                        name: non_empty_str(p, "display_name").unwrap_or_else(|| id.clone()),
                        id,
                        kind,
                        version: non_empty_str(p, "version").unwrap_or_else(|| "1.0".into()),
                        enabled: bool_field(p, "enabled", false),
                        entry_count: p["entry_count"]
                            .as_u64()
                            .or_else(|| p["script_count"].as_u64())
                            .unwrap_or(0) as u32,
                        order_index: p["order_index"].as_u64().map(|v| v as u32),
                        description: str_field(p, "description"),
                        role: str_field(p, "role"),
                        size_bytes: p["size_bytes"].as_u64().unwrap_or(0),
                        valid: bool_field(p, "valid", true),
                        error: non_empty_str(p, "error"),
                        has_tripped_script: has_tripped,
                        author: str_field(p, "author"),
                        license: str_field(p, "license"),
                        min_runtime_version: str_field(p, "min_runtime_version"),
                        domain_tags: str_vec_field(p, "domain_tags"),
                        permissions: str_vec_field(p, "permissions"),
                        path: str_field(p, "path"),
                        script_count,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

pub(crate) fn parse_schemes(val: &Value) -> Vec<SchemeSummary> {
    val.as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|s| {
                    let keymap = s["keymap"]
                        .as_array()
                        .map(|km| {
                            km.iter()
                                .filter_map(|k| {
                                    Some(KeyCapMeta {
                                        key: k["key"].as_str()?.to_owned(),
                                        initial: str_field(k, "initial"),
                                        finals: str_vec_field(k, "finals"),
                                    })
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    Some(SchemeSummary {
                        id: s["id"].as_str()?.to_owned(),
                        name: s["name"].as_str()?.to_owned(),
                        kind: str_field(s, "kind"),
                        description: str_field(s, "description"),
                        uses_semicolon: bool_field(s, "uses_semicolon", false),
                        zero_initial_hint: str_field(s, "zero_initial_hint"),
                        keymap,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

pub(crate) fn parse_app_modes(val: &Value) -> Vec<AppModeRule> {
    val["entries"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|a| {
                    let mode = a["override_mode"].as_str()?;
                    Some(AppModeRule {
                        app_id: a["app"].as_str()?.to_owned(),
                        mode: normalize_app_mode_for_ui(mode).to_owned(),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

pub(crate) fn fetch_raw_user_phrases(endpoint: &str) -> Vec<UserPhrase> {
    ipc::call_rpc(endpoint, &json!({"type": "get_user_phrases"}), IPC_SHORT)
        .ok()
        .and_then(|v| serde_json::from_value(v["phrases"].clone()).ok())
        .unwrap_or_default()
}

pub(crate) fn fetch_learned_phrases(endpoint: &str) -> Vec<LearnedPhraseEntry> {
    ipc::call_rpc(
        endpoint,
        &json!({"type": "list_learned_entries", "limit": 200}),
        IPC_SHORT,
    )
    .ok()
    .map(|v| parse_learned_entries(&v))
    .unwrap_or_default()
}

pub(crate) fn fetch_stats(endpoint: &str, range: StatsRange) -> StatsSnapshot {
    let Ok(v) = ipc::call_rpc(
        endpoint,
        &json!({"type": "get_stats", "range": range.as_key()}),
        IPC_SHORT,
    ) else {
        return StatsSnapshot { range, ..StatsSnapshot::default() };
    };
    parse_stats_report(&v, range)
}

pub(crate) fn normalize_app_mode_for_ui(mode: &str) -> &'static str {
    match mode {
        "en" | "ascii" => "ascii",
        "privacy_zdr" => "privacy_zdr",
        _ => "chinese",
    }
}

pub(crate) fn str_field(v: &Value, key: &str) -> String {
    v[key].as_str().unwrap_or("").to_owned()
}

pub(crate) fn str_vec_field(v: &Value, key: &str) -> Vec<String> {
    v[key]
        .as_array()
        .map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_owned)).collect())
        .unwrap_or_default()
}

pub(crate) fn non_empty_str(v: &Value, key: &str) -> Option<String> {
    v[key].as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned)
}

pub(crate) fn bool_field(v: &Value, key: &str, default: bool) -> bool {
    v[key].as_bool().unwrap_or(default)
}
