//! 离线守护进程 JSON 响应解析器（模型、SAE、扩展包、方案、短语、统计与诊断）。
//!
//! 从 `backend::runtime_rpc` 拆出以保持每个模块精炼（≤ 300 行），
//! 纯值映射与只读查询，不包含写副作用。

use std::time::Duration;

use otoha_host::{ipc, service};
use otoha_protocol::types::UserPhrase;
use serde_json::{Value, json};

use crate::state::{
    AppModeRule, DailyTrendPoint, DiagnosticCheck, DiagnosticReport, DiagnosticSeverity,
    DistributionItem, ExtensionPackKind, ExtensionPackSummary, KeyCapMeta, LearnedPhraseEntry,
    ModelSummary, SaePatchSummary, SchemeSummary, StatsRange, StatsSnapshot, StudioSnapshot,
    UserPhraseEntry,
};

const IPC_SHORT: Duration = Duration::from_secs(4);

pub(super) fn build_offline_snapshot(endpoint: &str, range: StatsRange) -> StudioSnapshot {
    StudioSnapshot {
        runtime_online: false,
        stats: StatsSnapshot { range, ..StatsSnapshot::default() },
        diagnostics: build_diagnostics(endpoint, false, ""),
        ..StudioSnapshot::default()
    }
}

pub(super) fn build_diagnostics(endpoint: &str, online: bool, version: &str) -> DiagnosticReport {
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
    for raw in service::collect_frontend_doctor_checks() {
        let severity = match raw["status"].as_str().unwrap_or("ok") {
            "ok" | "pass" => DiagnosticSeverity::Ok,
            "warn" | "warning" => DiagnosticSeverity::Warning,
            _ => DiagnosticSeverity::Error,
        };
        checks.push(DiagnosticCheck {
            id: str_field(&raw, "id"),
            title: non_empty_str(&raw, "title").unwrap_or_else(|| str_field(&raw, "name")),
            severity,
            summary: non_empty_str(&raw, "detail").unwrap_or_else(|| str_field(&raw, "message")),
            suggestion: non_empty_str(&raw, "suggestion").or_else(|| non_empty_str(&raw, "hint")),
        });
    }
    DiagnosticReport {
        runtime_version: version.to_owned(),
        service_endpoint: endpoint.to_owned(),
        checks,
    }
}

pub(super) fn parse_models(val: &Value) -> Vec<ModelSummary> {
    val.as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|m| {
                    Some(ModelSummary {
                        id: m["id"].as_str()?.to_owned(),
                        active: bool_field(m, "active", false),
                        valid: bool_field(m, "valid", true),
                        compatible: bool_field(m, "compatible", true),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

pub(super) fn parse_sae_patches(val: &Value) -> Vec<SaePatchSummary> {
    val.as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|p| {
                    let id = p["patch_id"].as_str()?.to_owned();
                    let bytes = p["file_size_bytes"].as_u64().unwrap_or(0);
                    Some(SaePatchSummary {
                        name: non_empty_str(p, "display_name").unwrap_or_else(|| id.clone()),
                        id,
                        target_model_id: str_field(p, "model_id"),
                        active: bool_field(p, "active", false),
                        size_label: format!("{:.1} MiB", bytes as f64 / (1024.0 * 1024.0)),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

pub(super) fn parse_packs(val: &Value, kind: ExtensionPackKind) -> Vec<ExtensionPackSummary> {
    let id_key = if kind == ExtensionPackKind::Lexicon { "lexicon_id" } else { "rule_id" };
    val.as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|p| {
                    let id = p[id_key].as_str()?.to_owned();
                    Some(ExtensionPackSummary {
                        name: non_empty_str(p, "display_name").unwrap_or_else(|| id.clone()),
                        id,
                        kind,
                        version: non_empty_str(p, "version").unwrap_or_else(|| "1.0".into()),
                        enabled: bool_field(p, "enabled", false),
                        entry_count: p["entry_count"].as_u64().unwrap_or(0) as u32,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

pub(super) fn parse_schemes(val: &Value) -> Vec<SchemeSummary> {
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
                                        finals: k["finals"]
                                            .as_array()
                                            .map(|f| {
                                                f.iter()
                                                    .filter_map(|x| x.as_str().map(str::to_owned))
                                                    .collect()
                                            })
                                            .unwrap_or_default(),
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

pub(super) fn fetch_app_modes(endpoint: &str) -> Vec<AppModeRule> {
    ipc::call_rpc(endpoint, &json!({"type": "list_app_modes"}), IPC_SHORT)
        .ok()
        .and_then(|v| v["apps"].as_array().cloned())
        .map(|arr| {
            arr.into_iter()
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

pub(super) fn fetch_raw_user_phrases(endpoint: &str) -> Vec<UserPhrase> {
    ipc::call_rpc(endpoint, &json!({"type": "get_user_phrases"}), IPC_SHORT)
        .ok()
        .and_then(|v| serde_json::from_value(v["phrases"].clone()).ok())
        .unwrap_or_default()
}

pub(super) fn fetch_user_phrases(endpoint: &str) -> Vec<UserPhraseEntry> {
    fetch_raw_user_phrases(endpoint)
        .into_iter()
        .map(|p| UserPhraseEntry {
            code: p.code,
            text: p.text,
            weight: p.weight.max(0) as u32,
        })
        .collect()
}

pub(super) fn fetch_learned_phrases(endpoint: &str) -> Vec<LearnedPhraseEntry> {
    ipc::call_rpc(
        endpoint,
        &json!({"type": "list_learned_entries", "limit": 200}),
        IPC_SHORT,
    )
    .ok()
    .and_then(|v| v["entries"].as_array().cloned())
    .map(|arr| {
        arr.into_iter()
            .filter_map(|e| {
                Some(LearnedPhraseEntry {
                    pinyin: e["pinyin_key"].as_str()?.to_owned(),
                    text: e["word"].as_str()?.to_owned(),
                    freq: e["count"].as_u64().unwrap_or(1) as u32,
                    last_used: str_field(&e, "last_used"),
                })
            })
            .collect()
    })
    .unwrap_or_default()
}

pub(super) fn fetch_stats(endpoint: &str, range: StatsRange) -> StatsSnapshot {
    let Ok(v) = ipc::call_rpc(
        endpoint,
        &json!({"type": "get_stats", "range": range.as_key()}),
        IPC_SHORT,
    ) else {
        return StatsSnapshot { range, ..StatsSnapshot::default() };
    };
    let s = &v["stats"];
    let total_chars = s["total_chars"].as_u64().unwrap_or(0);
    let total_keystrokes = s["total_keystrokes"].as_u64().unwrap_or(0);
    let trend = s["daily_trend"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|p| {
                    Some(DailyTrendPoint {
                        label: p["date"].as_str()?.to_owned(),
                        chars: p["chars"].as_u64().unwrap_or(0),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    StatsSnapshot {
        range,
        total_chars,
        total_keystrokes,
        chars_per_keystroke: if total_keystrokes > 0 {
            total_chars as f32 / total_keystrokes as f32
        } else {
            0.0
        },
        top1_hit_rate: s["top1_hit_rate"].as_f64().unwrap_or(0.0) as f32,
        avg_latency_ms: s["avg_latency_ms"].as_f64().unwrap_or(0.0) as f32,
        trend,
        model_distribution: parse_dist(&s["model_distribution"]),
        source_distribution: parse_dist(&s["source_distribution"]),
    }
}

fn parse_dist(val: &Value) -> Vec<DistributionItem> {
    val.as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|d| {
                    Some(DistributionItem {
                        label: d["label"].as_str()?.to_owned(),
                        count: d["count"].as_u64().unwrap_or(0),
                        ratio: d["ratio"].as_f64().unwrap_or(0.0) as f32,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

pub(super) fn normalize_app_mode_for_ui(mode: &str) -> &'static str {
    match mode {
        "en" | "ascii" => "ascii",
        "privacy_zdr" => "privacy_zdr",
        _ => "chinese",
    }
}

pub(super) fn str_field(v: &Value, key: &str) -> String {
    v[key].as_str().unwrap_or("").to_owned()
}

pub(super) fn non_empty_str(v: &Value, key: &str) -> Option<String> {
    v[key].as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned)
}

pub(super) fn bool_field(v: &Value, key: &str, default: bool) -> bool {
    v[key].as_bool().unwrap_or(default)
}
