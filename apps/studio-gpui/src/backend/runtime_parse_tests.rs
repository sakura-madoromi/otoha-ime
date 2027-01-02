//! `backend::runtime_parse` 协议解析与诊断合并单元测试。
//!
//! 使用与 `otoha-daemon` / `otoha-protocol` 真实响应完全一致的 JSON 夹具，
//! 覆盖 `StatsReport`、`LearnedEntry` 与在线/离线诊断检查合并逻辑。

use serde_json::json;

use super::runtime_metrics::{parse_learned_entries, parse_stats_report};
use super::runtime_parse::{merge_diagnostic_checks, parse_app_modes};
use crate::state::{DiagnosticSeverity, StatsRange};

#[test]
fn parse_stats_report_reads_real_protocol_envelope() {
    let payload = json!({
        "type": "stats",
        "report": {
            "range": "7d",
            "overview": {
                "commits_total": 420,
                "chars_total": 2_400,
                "keystrokes_total": 4_800,
                "top1_hit_rate_pct": 87.5,
                "avg_latency_ms": 9.25
            },
            "sources": {
                "otoha_top1": 300,
                "otoha_alt": 40,
                "otoha_word": 20,
                "user_phrase": 30,
                "utility": 10,
                "rime_fallback": 0
            },
            "daily": [
                {
                    "day": "2026-12-27",
                    "chars": 1_100,
                    "commits": 200,
                    "cpm": 48.0,
                    "top1_hit_rate_pct": 86.0,
                    "avg_latency_ms": 9.8
                },
                {
                    "day": "2026-12-28",
                    "chars": 1_300,
                    "commits": 220,
                    "cpm": 52.0,
                    "top1_hit_rate_pct": 89.0,
                    "avg_latency_ms": 8.7
                }
            ],
            "models": [
                {
                    "model_id": "otoha-zh-q4_k_m",
                    "commits": 320,
                    "chars": 1_800,
                    "top1_hit_rate_pct": 90.0,
                    "neural_assist_rate_pct": 78.0,
                    "avg_margin": 1.2,
                    "p50_latency_ms": 8.0,
                    "p95_latency_ms": 14.0
                },
                {
                    "model_id": "otoha-zh-lite-q4",
                    "commits": 100,
                    "chars": 600,
                    "top1_hit_rate_pct": 80.0,
                    "neural_assist_rate_pct": 65.0,
                    "avg_margin": 0.9,
                    "p50_latency_ms": 5.5,
                    "p95_latency_ms": 9.5
                }
            ]
        }
    });

    let snap = parse_stats_report(&payload, StatsRange::Days7);
    assert_eq!(snap.range, StatsRange::Days7);
    assert_eq!(snap.total_chars, 2_400);
    assert_eq!(snap.total_keystrokes, 4_800);
    assert!((snap.chars_per_keystroke - 0.5).abs() < 1e-5);
    assert!((snap.top1_hit_rate - 0.875).abs() < 1e-5);
    assert!((snap.avg_latency_ms - 9.25).abs() < 1e-5);

    assert_eq!(snap.trend.len(), 2);
    assert_eq!(snap.trend[0].label, "2026-12-27");
    assert_eq!(snap.trend[0].chars, 1_100);
    assert_eq!(snap.trend[1].label, "2026-12-28");
    assert_eq!(snap.trend[1].chars, 1_300);

    assert_eq!(snap.model_distribution.len(), 2);
    assert_eq!(snap.model_distribution[0].label, "otoha-zh-q4_k_m");
    assert!((snap.model_distribution[0].ratio - 0.75).abs() < 1e-5);
    assert_eq!(snap.model_distribution[1].label, "otoha-zh-lite-q4");
    assert!((snap.model_distribution[1].ratio - 0.25).abs() < 1e-5);

    // 零值来源 `rime_fallback` 不渲染空条，其余 5 项占比之和为 1.0。
    assert_eq!(snap.source_distribution.len(), 5);
    let source_sum: f32 = snap.source_distribution.iter().map(|i| i.ratio).sum();
    assert!((source_sum - 1.0).abs() < 1e-5);
    assert_eq!(snap.source_distribution[0].label, "神经整句首选");
    assert_eq!(snap.source_distribution[0].count, 300);
}

#[test]
fn parse_learned_entries_reads_real_protocol_fields() {
    let payload = json!({
        "type": "learned_entries",
        "ok": true,
        "entries": [
            {
                "pinyin_key": "yinye",
                "word": "音葉",
                "abbr_key": "yy",
                "explicit_count": 7,
                "default_count": 3,
                "required_count": 2,
                "reject_count": 1,
                "consecutive_rejects": 0,
                "stage": "active",
                "origin": "explicit",
                "created_at": 1_798_761_600,
                "updated_at": 1_798_848_000
            },
            {
                "pinyin_key": "guancha",
                "word": "观察词",
                "abbr_key": "gc",
                "explicit_count": 1,
                "default_count": 0,
                "required_count": 3,
                "reject_count": 0,
                "consecutive_rejects": 0,
                "stage": "observing",
                "origin": "tab_cycle",
                "created_at": 0,
                "updated_at": 0
            }
        ]
    });

    let entries = parse_learned_entries(&payload);
    assert_eq!(entries.len(), 2);

    assert_eq!(entries[0].pinyin, "yinye");
    assert_eq!(entries[0].text, "音葉");
    assert_eq!(entries[0].freq, 7);
    assert_eq!(entries[0].required_count, 2);
    assert_eq!(entries[0].reject_count, 1);
    assert_eq!(entries[0].origin, "explicit");
    assert_eq!(entries[0].stage, "active");
    assert_eq!(entries[0].updated_at, 1_798_848_000);
    assert_eq!(entries[0].last_used, "2027-01-02");

    assert_eq!(entries[1].freq, 1);
    assert_eq!(entries[1].required_count, 3);
    assert_eq!(entries[1].stage, "observing");
    assert_eq!(entries[1].origin, "tab_cycle");
    assert_eq!(entries[1].last_used, "-");
}

#[test]
fn merge_diagnostic_checks_combines_daemon_and_frontend_and_deduplicates() {
    let daemon_diag = json!({
        "type": "diagnostics",
        "ok": true,
        "checks": [
            {
                "id": "model",
                "title": "OMP v2.0 神经整句模型包",
                "status": "ok",
                "detail": "otoha-zh-q4_k_m 已就绪",
                "hint": ""
            },
            {
                "id": "storage",
                "title": "本地隐私、习惯学习与用户短语",
                "status": "warn",
                "detail": "统计待首次写入",
                "hint": "输入一次后自动生成"
            }
        ]
    });
    let frontend = vec![
        json!({
            "id": "model",
            "title": "重复项应被去重",
            "status": "error",
            "detail": "不应覆盖守护进程结果"
        }),
        json!({
            "id": "fcitx5_env",
            "title": "Fcitx5 前端插件",
            "status": "warn",
            "detail": "未检测到 libotoha.so",
            "suggestion": "安装 fcitx5-otoha"
        }),
    ];

    let online = merge_diagnostic_checks(
        "/run/user/1000/otoha.sock",
        true,
        "0.5.0",
        Some(&daemon_diag),
        &frontend,
    );
    assert_eq!(online.runtime_version, "0.5.0");
    assert_eq!(online.checks.len(), 4);
    assert_eq!(online.checks[0].id, "runtime_ipc");
    assert_eq!(online.checks[0].severity, DiagnosticSeverity::Ok);
    assert_eq!(online.checks[1].id, "model");
    assert_eq!(online.checks[1].severity, DiagnosticSeverity::Ok);
    assert_eq!(online.checks[2].id, "storage");
    assert_eq!(online.checks[2].severity, DiagnosticSeverity::Warning);
    assert_eq!(online.checks[2].suggestion.as_deref(), Some("输入一次后自动生成"));
    assert_eq!(online.checks[3].id, "fcitx5_env");
    assert_eq!(online.checks[3].suggestion.as_deref(), Some("安装 fcitx5-otoha"));

    // 离线态无守护进程诊断时仍保留 IPC 错误项与前端体检项。
    let offline = merge_diagnostic_checks("/run/user/1000/otoha.sock", false, "", None, &frontend);
    assert_eq!(offline.checks[0].id, "runtime_ipc");
    assert_eq!(offline.checks[0].severity, DiagnosticSeverity::Error);
    assert_eq!(offline.checks.len(), 3);
}

#[test]
fn parse_app_modes_reads_entries_and_normalizes_override_mode() {
    let payload = json!({
        "type": "app_modes",
        "ok": true,
        "privacy_mode": false,
        "auto_app_mode_enabled": true,
        "entries": [
            {
                "app": "Alacritty",
                "zh_score": 0.0,
                "en_score": 5.0,
                "en_ratio": 1.0,
                "learned_mode": "en",
                "override_mode": "en",
                "effective_mode": "en",
                "updated_at": 1_798_848_000
            },
            {
                "app": "firefox",
                "zh_score": 8.0,
                "en_score": 1.0,
                "en_ratio": 0.11,
                "learned_mode": "zh",
                "effective_mode": "zh",
                "updated_at": 1_798_848_000
            },
            {
                "app": "obsidian",
                "zh_score": 3.0,
                "en_score": 2.0,
                "en_ratio": 0.4,
                "learned_mode": "neutral",
                "override_mode": "zh",
                "effective_mode": "zh",
                "updated_at": 1_798_848_000
            }
        ]
    });

    let rules = parse_app_modes(&payload);
    assert_eq!(rules.len(), 2);
    assert_eq!(rules[0].app_id, "Alacritty");
    assert_eq!(rules[0].mode, "ascii");
    assert_eq!(rules[1].app_id, "obsidian");
    assert_eq!(rules[1].mode, "chinese");
}
