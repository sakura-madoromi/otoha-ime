//! Wave 1 协议对齐单元测试：38 项 StatsReport、17 字段 ModelInfo、ORP 合并、`ve -> ue` 镜像、
//! 仪表板布局归一化、TSV 备份列序/转义、自动标点与 `snapshot_epoch` 防竞态。

use std::collections::BTreeMap;

use serde_json::{Value, json};

use super::memory_backend::MemoryBackend;
use crate::data::rpc::assets::is_sae_patch_path;
use crate::data::rpc::config::{custom_keymap_to_protocol, parse_extended_config};
use crate::data::rpc::ext::merge_orp_settings_patch;
use crate::data::rpc::metrics::parse_stats_report;
use crate::data::rpc::parse::{parse_models, parse_sae_patches};
use crate::data::rpc::patch_json::build_config_patch_json;
use crate::data::{
    CustomKeymapSummary, DashboardPresetId, ExtendedConfigPatch, FullUserPhraseEntry, KeyCapMeta,
    Route, SchemeSummary, StatsRange, StudioAction, StudioActionExt, StudioConfigSummary,
    StudioState, StudioUiPrefs, WIDGET_CATALOG, WidgetLayoutItem, build_dashboard_preset,
    cycle_widget_span, detect_dashboard_preset, escape_backup_text, format_byte_size,
    format_stats_scheme_label, format_user_phrases_tsv, import_keymap_template, move_widget,
    normalize_layout, success_toast_for, validate_user_phrase,
};

#[test]
fn parse_stats_report_populates_all_38_overview_fields_histograms_and_legacy_schemes() {
    let payload: Value = serde_json::from_str(
        r#"{
        "type": "stats",
        "report": {
            "range": "30d",
            "overview": {
                "commits_total": 1200, "chars_total": 8400, "syllables_total": 8450,
                "keystrokes_total": 17200, "backspaces_total": 640, "aborts_total": 35,
                "punct_commits_total": 290, "active_seconds": 9600.5,
                "cpm": 52.5, "kpm": 107.5, "peak_cpm": 98.4, "peak_kpm": 201.2,
                "avg_code_length": 2.05, "backspace_rate_pct": 3.72,
                "abort_rate_pct": 2.83, "punct_commit_rate_pct": 24.17,
                "top1_hit_rate_pct": 91.25, "neural_assist_rate_pct": 96.4,
                "avg_margin": 1.84, "hint_shown_total": 44, "tab_cycles_total": 19,
                "tab_rescues_total": 14, "tab_rescue_rate_pct": 73.68,
                "predict_calls": 4200, "cache_hits": 1680, "cache_hit_rate_pct": 40.0,
                "multipath_calls": 310, "multipath_rate_pct": 7.38,
                "avg_latency_ms": 7.85, "p50_latency_ms": 6.4, "p90_latency_ms": 11.2,
                "p95_latency_ms": 13.8, "p99_latency_ms": 24.5,
                "beam_steps_total": 28000, "beam_steps_pruned": 11200, "beam_pruned_pct": 40.0,
                "active_days": 22, "streak_days": 9
            },
            "sources": {
                "otoha_top1": 900, "otoha_alt": 80, "otoha_word": 60,
                "user_phrase": 70, "utility": 40, "rime_fallback": 50
            },
            "latency_histogram": [1,2,3,4,5,6,7,8,9,10,11,12],
            "margin_histogram": [2,4,6,8,10,12,14,16],
            "length_histogram": [10,20,30,40,50,60],
            "daily": [
                {"day": "2027-01-01", "chars": 4100, "commits": 590, "cpm": 51.0, "top1_hit_rate_pct": 90.5, "avg_latency_ms": 8.0},
                {"day": "2027-01-02", "chars": 4300, "commits": 610, "cpm": 54.0, "top1_hit_rate_pct": 92.0, "avg_latency_ms": 7.7}
            ],
            "hourly": [
                {"hour": 9, "chars": 1500, "commits": 210},
                {"hour": 21, "chars": 2800, "commits": 400}
            ],
            "models": [
                {"model_id": "otoha-v2.1-flash-1230-w4dec-i8", "commits": 1200, "chars": 8400, "top1_hit_rate_pct": 91.25, "neural_assist_rate_pct": 96.4, "avg_margin": 1.84, "p50_latency_ms": 6.4, "p95_latency_ms": 13.8}
            ],
            "schemes": [
                {"scheme": "otoha_double_pinyin_flypy", "commits": 700, "chars": 5000, "cpm": 56.0, "kpm": 110.0, "avg_code_length": 1.96, "top1_hit_rate_pct": 92.0},
                {"scheme": "otoha_rime_ice", "commits": 500, "chars": 3400, "cpm": 47.0, "kpm": 103.0, "avg_code_length": 2.20, "top1_hit_rate_pct": 90.1}
            ]
        }
    }"#,
    )
    .unwrap();

    let snap = parse_stats_report(&payload, StatsRange::Days30);
    let rep = &snap.report;
    let ov = &rep.overview;
    assert_eq!(ov.commits_total, 1200);
    assert_eq!(ov.chars_total, 8400);
    assert_eq!(ov.syllables_total, 8450);
    assert_eq!(ov.keystrokes_total, 17200);
    assert_eq!(ov.backspaces_total, 640);
    assert_eq!(ov.aborts_total, 35);
    assert_eq!(ov.punct_commits_total, 290);
    assert!((ov.active_seconds - 9600.5).abs() < 1e-6);
    assert!((ov.peak_cpm - 98.4).abs() < 1e-6);
    assert!((ov.peak_kpm - 201.2).abs() < 1e-6);
    assert!((ov.avg_code_length - 2.05).abs() < 1e-6);
    assert!((ov.backspace_rate_pct - 3.72).abs() < 1e-6);
    assert!((ov.abort_rate_pct - 2.83).abs() < 1e-6);
    assert!((ov.punct_commit_rate_pct - 24.17).abs() < 1e-6);
    assert!((ov.neural_assist_rate_pct - 96.4).abs() < 1e-6);
    assert!((ov.avg_margin - 1.84).abs() < 1e-6);
    assert_eq!((ov.hint_shown_total, ov.tab_cycles_total, ov.tab_rescues_total), (44, 19, 14));
    assert!((ov.tab_rescue_rate_pct - 73.68).abs() < 1e-6);
    assert_eq!((ov.predict_calls, ov.cache_hits, ov.multipath_calls), (4200, 1680, 310));
    assert!((ov.p50_latency_ms - 6.4).abs() < 1e-6);
    assert!((ov.p90_latency_ms - 11.2).abs() < 1e-6);
    assert!((ov.p95_latency_ms - 13.8).abs() < 1e-6);
    assert!((ov.p99_latency_ms - 24.5).abs() < 1e-6);
    assert_eq!((ov.beam_steps_total, ov.beam_steps_pruned), (28000, 11200));
    assert!((ov.beam_pruned_pct - 40.0).abs() < 1e-6);
    assert_eq!((ov.active_days, ov.streak_days), (22, 9));

    assert_eq!(rep.sources.total(), 1200);
    assert_eq!(rep.latency_histogram, [1,2,3,4,5,6,7,8,9,10,11,12]);
    assert_eq!(rep.margin_histogram, [2,4,6,8,10,12,14,16]);
    assert_eq!(rep.length_histogram, [10,20,30,40,50,60]);
    assert_eq!(rep.daily.len(), 2);
    assert_eq!(rep.hourly.len(), 24);
    assert_eq!(rep.hourly[9].chars, 1500);
    assert_eq!(rep.hourly[21].chars, 2800);
    assert_eq!(rep.models.len(), 1);
    assert_eq!(rep.schemes.len(), 2);
    assert_eq!(format_stats_scheme_label("otoha_double_pinyin_flypy", false), "小鹤双拼");
    assert_eq!(format_stats_scheme_label("otoha_rime_ice", true), "全拼（旧）");
}

#[test]
fn dashboard_layout_presets_and_normalization_match_spec() {
    let min = build_dashboard_preset(DashboardPresetId::Minimal);
    assert_eq!(min.len(), WIDGET_CATALOG.len());
    assert_eq!(min.iter().filter(|w| w.enabled).count(), 5);
    assert_eq!(detect_dashboard_preset(&min), Some(DashboardPresetId::Minimal));

    let eff = build_dashboard_preset(DashboardPresetId::Efficiency);
    assert_eq!(eff.iter().filter(|w| w.enabled).count(), 8);
    assert_eq!(detect_dashboard_preset(&eff), Some(DashboardPresetId::Efficiency));

    let full = build_dashboard_preset(DashboardPresetId::NeuralFull);
    assert_eq!(full.iter().filter(|w| w.enabled).count(), 12);
    assert_eq!(detect_dashboard_preset(&full), Some(DashboardPresetId::NeuralFull));

    // 空输入回落精简默认；未知 ID 与重复 ID 去重；非法列宽修正为默认列宽。
    assert_eq!(normalize_layout(&[]), min);
    let dirty = vec![
        WidgetLayoutItem { id: "unknown_widget".into(), enabled: true, span: 6 },
        WidgetLayoutItem { id: "daily_trend".into(), enabled: true, span: 4 }, // 非法（允许 6/8/12）
        WidgetLayoutItem { id: "daily_trend".into(), enabled: false, span: 12 }, // 重复忽略
        WidgetLayoutItem { id: "speed_kpi".into(), enabled: true, span: 6 },
    ];
    let mut norm = normalize_layout(&dirty);
    assert_eq!(norm.len(), 12);
    assert_eq!((norm[0].id.as_str(), norm[0].span, norm[0].enabled), ("daily_trend", 8, true));
    assert_eq!((norm[1].id.as_str(), norm[1].span, norm[1].enabled), ("speed_kpi", 6, true));
    assert!(!norm[2].enabled);

    cycle_widget_span(&mut norm, "daily_trend");
    assert_eq!(norm[0].span, 12);
    move_widget(&mut norm, "speed_kpi", "daily_trend");
    assert_eq!(norm[0].id, "speed_kpi");
}

#[test]
fn orp_settings_merge_preserves_sibling_keys() {
    let current = json!({
        "config": {
            "rule_pack_settings": {
                "orp-smart": {
                    "enable_quotes": true,
                    "max_len": 16,
                    "mode": "strict"
                }
            }
        }
    });
    let mut updates = BTreeMap::new();
    updates.insert("enable_quotes".to_owned(), Value::Bool(false));
    let patch = merge_orp_settings_patch(&current, "orp-smart", &updates);
    let obj = &patch["rule_pack_settings"]["orp-smart"];
    assert_eq!(obj["enable_quotes"], false);
    assert_eq!(obj["max_len"], 16);
    assert_eq!(obj["mode"], "strict");
}

#[test]
fn custom_keymap_mirrors_ve_to_ue_and_sets_jiajia_zero_initial_mode() {
    let jiajia = SchemeSummary {
        id: "jiajia".into(),
        name: "拼音加加双拼".into(),
        kind: "double_pinyin".into(),
        description: String::new(),
        uses_semicolon: false,
        zero_initial_hint: String::new(),
        keymap: vec![
            KeyCapMeta { key: "u".into(), initial: "sh".into(), finals: vec!["u".into()] },
            KeyCapMeta { key: "i".into(), initial: "ch".into(), finals: vec!["i".into()] },
            KeyCapMeta { key: "v".into(), initial: "zh".into(), finals: vec!["ui".into()] },
            KeyCapMeta { key: "x".into(), initial: "x".into(), finals: vec!["üe".into()] },
        ],
    };
    let imported = import_keymap_template(&jiajia);
    assert_eq!(imported.zero_initial_mode, "o_or_self_prefix");
    assert_eq!(imported.finals["ve"], vec!["x"]);
    assert_eq!(imported.finals["ue"], vec!["x"]);

    let mut finals = BTreeMap::new();
    finals.insert("ve".to_owned(), vec!["t".to_owned()]);
    let km = CustomKeymapSummary {
        id: "custom".into(),
        name: "我的方案".into(),
        description: String::new(),
        zero_initial_mode: "flypy_zrm".into(),
        sh_key: "u".into(),
        ch_key: "i".into(),
        zh_key: "v".into(),
        finals,
    };
    let proto = custom_keymap_to_protocol(&km).unwrap();
    assert_eq!(proto.finals["ve"], vec!['t']);
    assert_eq!(proto.finals["ue"], vec!['t']);
}

#[test]
fn model_17_fields_sae_size_auto_punct_tsv_and_epoch_work() {
    let models = parse_models(&json!([{
        "id": "otoha-v2.1-flash-1230-w4dec-i8",
        "path": "/home/u/.local/share/otoha/models/flash",
        "spec_version": "2.1",
        "display_name": "Otoha V2.1 Flash 1230",
        "min_runtime_version": "0.5.0",
        "compatible": true,
        "incompatibility_reason": null,
        "required_capabilities": ["dag_v2_1", "auto_punct_v1"],
        "license": "Apache-2.0",
        "lexicon_sha256_prefix": "abc123",
        "format_version": 2,
        "checkpoint_sha256": "deadbeef0123456789",
        "step": 42000,
        "size_bytes": 58_720_256,
        "active": true,
        "valid": true,
        "source": "bundled",
        "read_only": true
    }]));
    assert_eq!(models.len(), 1);
    assert_eq!(models[0].title(), "Otoha V2.1 Flash 1230");
    assert!(models[0].supports_dag() && models[0].is_bundled());
    assert_eq!((models[0].format_version, models[0].step, models[0].size_bytes), (2, 42000, 58_720_256));

    let sae = parse_sae_patches(&json!([{
        "patch_id": "emb-1", "model_id": "m1", "patch_name": "内置特征",
        "source": "embedded", "sites": ["l3", "l6"], "total_features": 256,
        "checkpoint_sha256": "abcdef1234567890", "size_bytes": 49_152, "active": true
    }]));
    assert_eq!((sae[0].source.as_str(), sae[0].total_features, sae[0].size_label.as_str()), ("embedded", 256, "48.0 KiB"));
    assert_eq!(format_byte_size(512), "512 B");
    assert!(is_sae_patch_path("/tmp/foo.sae_patch.safetensors"));
    assert!(is_sae_patch_path("/tmp/bar.safetensors"));

    // 默认 beam_width = 0 (自动) 与 candidate_page_size = 7，auto_punct 完整解析与补丁。
    let def_cfg = StudioConfigSummary::default();
    assert_eq!((def_cfg.beam_width, def_cfg.candidate_page_size), (0, 7));
    let ext = parse_extended_config(&json!({
        "auto_punct_enabled": true, "auto_punct_commit_key": "shift_space",
        "auto_punct_ghost_preview": false, "model_supports_auto_punct": true
    }));
    assert!(ext.auto_punct_enabled && ext.model_supports_auto_punct && !ext.auto_punct_ghost_preview);
    assert_eq!(ext.auto_punct_commit_key, "shift_space");
    let ap_patch = build_config_patch_json("/none.sock", &ExtendedConfigPatch::AutoPunctCommitKey("shift_space".into()));
    assert_eq!(ap_patch["auto_punct_commit_key"], "shift_space");

    // TSV 备份列序 text\tcode\tweight 与转义。
    assert_eq!(escape_backup_text("a\\b\nc\td\re"), "a\\\\b\\nc\\tde");
    let tsv = format_user_phrases_tsv(&[FullUserPhraseEntry {
        id: "1".into(), code: "addr".into(), text: "第一行\n第二行\tA\\B".into(),
        weight: 200, scheme_filter: String::new(), enabled: true,
    }]);
    assert_eq!(tsv, "第一行\\n第二行\\tA\\\\B\taddr\t200");
    assert_eq!(validate_user_phrase(" AbC;1 ", "短语").unwrap(), ("abc;1".into(), "短语".into()));
    assert!(validate_user_phrase("bad space", "x").is_err());

    // Route dashboard 别名 + snapshot_epoch 防旧轮询覆盖 + Toast 覆盖。
    assert_eq!(Route::from_key("dashboard"), Some(Route::Stats));
    let backend = MemoryBackend::sample_online();
    let mut state = StudioState::load(&backend, StudioUiPrefs::default());
    let stale_epoch = state.snapshot_epoch;
    let stale_snap = state.snapshot.clone();
    state.dispatch(&backend, StudioAction::SetBeamWidth(0));
    assert_eq!(state.snapshot.config.beam_width, 0);
    assert!(state.snapshot_epoch > stale_epoch);
    assert!(!state.apply_polled_snapshot(stale_epoch, stale_snap));
    assert!(success_toast_for(&StudioAction::SwitchModel("m1".into())).is_some());
    assert!(success_toast_for(&StudioAction::Ext(Box::new(StudioActionExt::FlushTraceNow))).is_some());
}
