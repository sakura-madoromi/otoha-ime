//! `data::rpc` 协议解析、诊断合并与扩展配置补丁序列化单元测试。
//!
//! 使用与 `otoha-daemon` / `otoha-protocol` 真实响应一致的 JSON 夹具，
//! 覆盖统计报表、自学习词条、诊断合并、应用模式、扩展配置、SAE/扩展包与补丁生成。

use serde_json::json;

use crate::data::rpc::config::{
    custom_keymap_to_protocol, parse_custom_keymap, parse_extended_config, parse_learning_status,
    parse_lexicon_info, parse_observed_app_modes, parse_orp_details,
};
use crate::data::rpc::metrics::{parse_learned_entries, parse_stats_report};
use crate::data::rpc::parse::{
    merge_diagnostic_checks, parse_app_modes, parse_packs, parse_sae_patches,
};
use crate::data::rpc::patch_json::build_config_patch_json;
use crate::data::{DiagnosticSeverity, ExtendedConfigPatch, ExtensionPackKind, StatsRange};

#[test]
fn parse_stats_report_reads_real_protocol_envelope() {
    let payload = json!({
        "type": "stats",
        "report": {
            "range": "7d",
            "overview": {
                "commits_total": 420, "chars_total": 2_400, "keystrokes_total": 4_800,
                "top1_hit_rate_pct": 87.5, "avg_latency_ms": 9.25
            },
            "sources": {
                "otoha_top1": 300, "otoha_alt": 40, "otoha_word": 20,
                "user_phrase": 30, "utility": 10, "rime_fallback": 0
            },
            "daily": [
                {"day": "2026-12-27", "chars": 1_100, "commits": 200, "cpm": 48.0, "top1_hit_rate_pct": 86.0, "avg_latency_ms": 9.8},
                {"day": "2026-12-28", "chars": 1_300, "commits": 220, "cpm": 52.0, "top1_hit_rate_pct": 89.0, "avg_latency_ms": 8.7}
            ],
            "models": [
                {"model_id": "otoha-zh-q4_k_m", "commits": 320, "chars": 1_800, "top1_hit_rate_pct": 90.0, "neural_assist_rate_pct": 78.0, "avg_margin": 1.2, "p50_latency_ms": 8.0, "p95_latency_ms": 14.0},
                {"model_id": "otoha-zh-lite-q4", "commits": 100, "chars": 600, "top1_hit_rate_pct": 80.0, "neural_assist_rate_pct": 65.0, "avg_margin": 0.9, "p50_latency_ms": 5.5, "p95_latency_ms": 9.5}
            ]
        }
    });

    let snap = parse_stats_report(&payload, StatsRange::Days7);
    assert_eq!((snap.range, snap.total_chars, snap.total_keystrokes), (StatsRange::Days7, 2_400, 4_800));
    assert!((snap.chars_per_keystroke - 0.5).abs() < 1e-5);
    assert!((snap.top1_hit_rate - 0.875).abs() < 1e-5);
    assert!((snap.avg_latency_ms - 9.25).abs() < 1e-5);
    assert_eq!(snap.trend.len(), 2);
    assert_eq!((snap.trend[0].label.as_str(), snap.trend[0].chars), ("2026-12-27", 1_100));
    assert_eq!((snap.trend[1].label.as_str(), snap.trend[1].chars), ("2026-12-28", 1_300));
    assert_eq!(snap.model_distribution.len(), 2);
    assert_eq!(snap.model_distribution[0].label, "otoha-zh-q4_k_m");
    assert!((snap.model_distribution[0].ratio - 0.75).abs() < 1e-5);
    assert_eq!(snap.model_distribution[1].label, "otoha-zh-lite-q4");
    assert!((snap.model_distribution[1].ratio - 0.25).abs() < 1e-5);
    // 零值来源 rime_fallback 不渲染空条，其余 5 项占比之和为 1.0。
    assert_eq!(snap.source_distribution.len(), 5);
    let source_sum: f32 = snap.source_distribution.iter().map(|i| i.ratio).sum();
    assert!((source_sum - 1.0).abs() < 1e-5);
    assert_eq!((snap.source_distribution[0].label.as_str(), snap.source_distribution[0].count), ("神经整句首选", 300));
}

#[test]
fn parse_learned_entries_reads_real_protocol_fields() {
    let payload = json!({
        "type": "learned_entries",
        "ok": true,
        "entries": [
            {
                "pinyin_key": "yinye", "word": "音葉", "abbr_key": "yy",
                "explicit_count": 7, "default_count": 3, "required_count": 2,
                "reject_count": 1, "consecutive_rejects": 0, "stage": "active",
                "origin": "explicit", "created_at": 1_798_761_600, "updated_at": 1_798_848_000
            },
            {
                "pinyin_key": "guancha", "word": "观察词", "abbr_key": "gc",
                "explicit_count": 1, "default_count": 0, "required_count": 3,
                "reject_count": 0, "consecutive_rejects": 0, "stage": "observing",
                "origin": "tab_cycle", "created_at": 0, "updated_at": 0
            }
        ]
    });

    let entries = parse_learned_entries(&payload);
    assert_eq!(entries.len(), 2);
    assert_eq!((entries[0].pinyin.as_str(), entries[0].text.as_str(), entries[0].freq), ("yinye", "音葉", 7));
    assert_eq!((entries[0].required_count, entries[0].reject_count), (2, 1));
    assert_eq!((entries[0].origin.as_str(), entries[0].stage.as_str()), ("explicit", "active"));
    assert_eq!((entries[0].updated_at, entries[0].last_used.as_str()), (1_798_848_000, "2027-01-02"));
    assert_eq!((entries[1].freq, entries[1].required_count, entries[1].stage.as_str(), entries[1].origin.as_str(), entries[1].last_used.as_str()), (1, 3, "observing", "tab_cycle", "-"));
}

#[test]
fn merge_diagnostic_checks_combines_daemon_and_frontend_and_deduplicates() {
    let daemon_diag = json!({
        "type": "diagnostics", "ok": true,
        "checks": [
            {"id": "model", "title": "OMP v2.0 神经整句模型包", "status": "ok", "detail": "otoha-zh-q4_k_m 已就绪", "hint": ""},
            {"id": "storage", "title": "本地隐私、习惯学习与用户短语", "status": "warn", "detail": "统计待首次写入", "hint": "输入一次后自动生成"}
        ]
    });
    let frontend = vec![
        json!({"id": "model", "title": "重复项应被去重", "status": "error", "detail": "不应覆盖守护进程结果"}),
        json!({"id": "fcitx5_env", "title": "Fcitx5 前端插件", "status": "warn", "detail": "未检测到 libotoha.so", "suggestion": "安装 fcitx5-otoha"}),
    ];

    let online = merge_diagnostic_checks("/run/user/1000/otoha.sock", true, "0.5.0", Some(&daemon_diag), &frontend);
    assert_eq!((online.runtime_version.as_str(), online.checks.len()), ("0.5.0", 4));
    assert_eq!((online.checks[0].id.as_str(), online.checks[0].severity), ("runtime_ipc", DiagnosticSeverity::Ok));
    assert_eq!((online.checks[1].id.as_str(), online.checks[1].severity), ("model", DiagnosticSeverity::Ok));
    assert_eq!((online.checks[2].id.as_str(), online.checks[2].severity), ("storage", DiagnosticSeverity::Warning));
    assert_eq!(online.checks[2].suggestion.as_deref(), Some("输入一次后自动生成"));
    assert_eq!((online.checks[3].id.as_str(), online.checks[3].suggestion.as_deref()), ("fcitx5_env", Some("安装 fcitx5-otoha")));

    let offline = merge_diagnostic_checks("/run/user/1000/otoha.sock", false, "", None, &frontend);
    assert_eq!((offline.checks[0].id.as_str(), offline.checks[0].severity, offline.checks.len()), ("runtime_ipc", DiagnosticSeverity::Error, 3));
}

#[test]
fn parse_app_modes_reads_entries_and_normalizes_override_mode() {
    let payload = json!({
        "type": "app_modes", "ok": true, "privacy_mode": false, "auto_app_mode_enabled": true,
        "entries": [
            {"app": "Alacritty", "zh_score": 0.0, "en_score": 5.0, "en_ratio": 1.0, "learned_mode": "en", "override_mode": "en", "effective_mode": "en", "updated_at": 1_798_848_000},
            {"app": "firefox", "zh_score": 8.0, "en_score": 1.0, "en_ratio": 0.11, "learned_mode": "zh", "effective_mode": "zh", "updated_at": 1_798_848_000},
            {"app": "obsidian", "zh_score": 3.0, "en_score": 2.0, "en_ratio": 0.4, "learned_mode": "neutral", "override_mode": "zh", "effective_mode": "zh", "updated_at": 1_798_848_000}
        ]
    });

    let rules = parse_app_modes(&payload);
    assert_eq!(rules.len(), 2);
    assert_eq!((rules[0].app_id.as_str(), rules[0].mode.as_str()), ("Alacritty", "ascii"));
    assert_eq!((rules[1].app_id.as_str(), rules[1].mode.as_str()), ("obsidian", "chinese"));
}

#[test]
fn parse_extended_config_reads_all_stage3_fields() {
    let raw = json!({
        "punct_auto_commit": false, "punct_auto_commit_keys": [",", ";"],
        "smart_number_punct": false, "comma_period_paging": true, "select_char_brackets": false,
        "brace_punct_mode": "double_corner", "double_pinyin_preedit_mode": "compact",
        "candidate_underline": false, "adaptive_candidate_count": false, "tab_beam_width": 12,
        "sentence_cycle_key": "grave", "sentence_cycle_diff_badge": false,
        "sentence_cycle_hint_margin": 1.75, "sentence_cycle_hint_delay_ms": 650,
        "chunk_grid_enabled": false, "chunk_grid_trigger_key": "shift_tab",
        "chunk_repredict_mode": "explicit", "chunk_low_margin_threshold": 0.9,
        "stats_enabled": false, "learning_enabled": false, "context_disambiguation_enabled": false,
        "auto_app_mode_enabled": false, "excluded_apps": ["keepassxc"], "stats_excluded_apps": ["signal-desktop"],
        "abbr_pinyin_enabled": false, "fuzzy_pinyin_mask": 0x0503, "typo_1edit_enabled": true,
        "beam_prune_gap": 4.2, "beam_prune_gap_auto": false, "max_segmentation_paths": 2,
        "second_sentence_margin": 0.8, "second_sentence_margin_auto": false, "max_word_candidates": 6,
        "effective_beam_width": 6, "model_recommended_beam_width": 5,
        "tools_enabled": { "calculator": false, "lunar": false, "emoji": true }
    });

    let cfg = parse_extended_config(&raw);
    assert!(!cfg.punct_auto_commit && cfg.punct_auto_commit_keys == vec![",", ";"]);
    assert!(!cfg.adaptive_candidate_count && cfg.tab_beam_width == 12);
    assert_eq!((cfg.brace_punct_mode.as_str(), cfg.double_pinyin_preedit_mode.as_str()), ("double_corner", "compact"));
    assert_eq!((cfg.sentence_cycle_key.as_str(), cfg.chunk_grid_trigger_key.as_str(), cfg.chunk_repredict_mode.as_str()), ("grave", "shift_tab", "explicit"));
    assert_eq!(cfg.excluded_apps, vec!["keepassxc"]);
    assert_eq!(cfg.stats_excluded_apps, vec!["signal-desktop"]);
    assert_eq!((cfg.fuzzy_pinyin_mask, cfg.typo_1edit_enabled, cfg.max_segmentation_paths, cfg.max_word_candidates), (0x0503, true, 2, 6));
    assert!(!cfg.tools_enabled.calculator && !cfg.tools_enabled.lunar && cfg.tools_enabled.emoji);
}

#[test]
fn parse_lexicon_learning_keymap_and_app_modes() {
    let lex = parse_lexicon_info(&json!({
        "loaded": true, "path": "embedded", "size_bytes": 1_048_576, "sha256_prefix": "deadbeef",
        "syllables": 412, "single_chars": 8_100, "phrases_2_4": 95_000, "s2t_entries": 4_200, "emoji_entries": 1_500
    }))
    .unwrap();
    assert!(lex.loaded && lex.phrases_2_4 == 95_000);

    let learn = parse_learning_status(&json!({
        "learning_enabled": true, "privacy_mode": false, "db_exists": true, "db_bytes": 40_960,
        "phrase_count": 30, "active_count": 20, "observing_count": 10, "bigram_count": 12,
        "tombstone_count": 2, "db_path": "/tmp/learning.db"
    }))
    .unwrap();
    assert_eq!((learn.active_count, learn.observing_count), (20, 10));

    let km = parse_custom_keymap(&json!({
        "type": "custom_keymap",
        "keymap": {
            "id": "custom", "name": "我的双拼", "description": "定制",
            "zero_initial_mode": "o_or_self_prefix", "sh_key": "u", "ch_key": "i", "zh_key": "v",
            "finals": { "ang": ["h"], "ing": ["k", ";"] }
        }
    }))
    .unwrap();
    let proto = custom_keymap_to_protocol(&km).unwrap();
    assert_eq!(proto.sh_key, 'u');
    assert_eq!(proto.finals["ing"], vec!['k', ';']);

    let observed = parse_observed_app_modes(&json!({
        "entries": [{
            "app": "code", "zh_score": 1.0, "en_score": 9.0, "en_ratio": 0.9,
            "learned_mode": "en", "override_mode": null, "effective_mode": "en", "updated_at": 1_798_848_000
        }]
    }));
    assert_eq!(observed.len(), 1);
    assert_eq!(observed[0].learned_mode, "en");
    assert!(observed[0].override_mode.is_none());
}

#[test]
fn parse_sae_packs_orp_details_and_patch_json() {
    let sae = parse_sae_patches(&json!([{
        "patch_id": "dev-v1", "model_id": "otoha-zh-q4_k_m", "patch_name": "开发术语",
        "active": true, "size_bytes": 2 * 1024 * 1024
    }]));
    assert_eq!((sae[0].name.as_str(), sae[0].size_label.as_str()), ("开发术语", "2.0 MiB"));

    let raw_rules = json!([{
        "rule_id": "orp-smart", "display_name": "智能规则", "version": "1.2.0",
        "description": "自动标点", "script_count": 3, "size_bytes": 4096,
        "enabled": true, "order_index": 0, "valid": true,
        "settings": [{
            "key": "max_len", "type": "int", "default": 12, "min": 1, "max": 64,
            "options": [], "label": "最大长度", "description": "单次触发上限"
        }],
        "effective_settings": { "max_len": 20 },
        "health": [{ "script_id": "main.rhai", "enabled": true, "tripped": true, "trip_reason": "timeout" }]
    }]);

    let packs = parse_packs(&raw_rules, ExtensionPackKind::Rule);
    assert!(packs[0].has_tripped_script && packs[0].entry_count == 3 && packs[0].order_index == Some(0));

    let details = parse_orp_details(&raw_rules);
    assert_eq!((details[0].settings[0].key.as_str(), details[0].effective_settings["max_len"].as_str()), ("max_len", "20"));
    assert!(details[0].health[0].tripped);

    let patch = build_config_patch_json("/nonexistent.sock", &ExtendedConfigPatch::FuzzyPinyinMask(0xFFFF));
    assert_eq!(patch["fuzzy_pinyin_mask"], 0x07FF);
}
