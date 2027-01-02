//! `backend::runtime_config_ext` 与扩展包/SAE 协议解析单元测试。

use serde_json::json;

use super::runtime_config_ext::{
    custom_keymap_to_protocol, parse_custom_keymap, parse_extended_config, parse_learning_status,
    parse_lexicon_info, parse_observed_app_modes, parse_orp_details,
};
use super::runtime_parse::{parse_packs, parse_sae_patches};
use super::runtime_patch_json::build_config_patch_json;
use crate::state::{ExtendedConfigPatch, ExtensionPackKind};

#[test]
fn parse_extended_config_reads_all_stage3_fields() {
    let raw = json!({
        "punct_auto_commit": false,
        "punct_auto_commit_keys": [",", ";"],
        "smart_number_punct": false,
        "comma_period_paging": true,
        "select_char_brackets": false,
        "brace_punct_mode": "double_corner",
        "double_pinyin_preedit_mode": "compact",
        "candidate_underline": false,
        "sentence_cycle_key": "grave",
        "sentence_cycle_diff_badge": false,
        "sentence_cycle_hint_margin": 1.75,
        "sentence_cycle_hint_delay_ms": 650,
        "chunk_grid_enabled": false,
        "chunk_grid_trigger_key": "shift_tab",
        "chunk_repredict_mode": "explicit",
        "chunk_low_margin_threshold": 0.9,
        "stats_enabled": false,
        "learning_enabled": false,
        "context_disambiguation_enabled": false,
        "auto_app_mode_enabled": false,
        "excluded_apps": ["keepassxc"],
        "stats_excluded_apps": ["signal-desktop"],
        "abbr_pinyin_enabled": false,
        "fuzzy_pinyin_mask": 0x0503,
        "typo_1edit_enabled": true,
        "beam_prune_gap": 4.2,
        "beam_prune_gap_auto": false,
        "max_segmentation_paths": 2,
        "second_sentence_margin": 0.8,
        "second_sentence_margin_auto": false,
        "max_word_candidates": 6,
        "effective_beam_width": 6,
        "model_recommended_beam_width": 5,
        "tools_enabled": { "calculator": false, "lunar": false, "emoji": true }
    });

    let cfg = parse_extended_config(&raw);
    assert!(!cfg.punct_auto_commit);
    assert_eq!(cfg.punct_auto_commit_keys, vec![",", ";"]);
    assert_eq!(cfg.brace_punct_mode, "double_corner");
    assert_eq!(cfg.double_pinyin_preedit_mode, "compact");
    assert_eq!(cfg.sentence_cycle_key, "grave");
    assert_eq!(cfg.chunk_grid_trigger_key, "shift_tab");
    assert_eq!(cfg.chunk_repredict_mode, "explicit");
    assert_eq!(cfg.excluded_apps, vec!["keepassxc"]);
    assert_eq!(cfg.stats_excluded_apps, vec!["signal-desktop"]);
    assert_eq!(cfg.fuzzy_pinyin_mask, 0x0503);
    assert!(cfg.typo_1edit_enabled);
    assert_eq!(cfg.max_segmentation_paths, 2);
    assert_eq!(cfg.max_word_candidates, 6);
    assert!(!cfg.tools_enabled.calculator);
    assert!(!cfg.tools_enabled.lunar);
    assert!(cfg.tools_enabled.emoji);
}

#[test]
fn parse_lexicon_learning_keymap_and_app_modes() {
    let lex = parse_lexicon_info(&json!({
        "loaded": true,
        "path": "embedded",
        "size_bytes": 1_048_576,
        "sha256_prefix": "deadbeef",
        "syllables": 412,
        "single_chars": 8_100,
        "phrases_2_4": 95_000,
        "s2t_entries": 4_200,
        "emoji_entries": 1_500
    }))
    .unwrap();
    assert!(lex.loaded);
    assert_eq!(lex.phrases_2_4, 95_000);

    let learn = parse_learning_status(&json!({
        "learning_enabled": true,
        "privacy_mode": false,
        "db_exists": true,
        "db_bytes": 40_960,
        "phrase_count": 30,
        "active_count": 20,
        "observing_count": 10,
        "bigram_count": 12,
        "tombstone_count": 2,
        "db_path": "/tmp/learning.db"
    }))
    .unwrap();
    assert_eq!(learn.active_count, 20);
    assert_eq!(learn.observing_count, 10);

    let km = parse_custom_keymap(&json!({
        "type": "custom_keymap",
        "keymap": {
            "id": "custom",
            "name": "我的双拼",
            "description": "定制",
            "zero_initial_mode": "o_or_self_prefix",
            "sh_key": "u",
            "ch_key": "i",
            "zh_key": "v",
            "finals": { "ang": ["h"], "ing": ["k", ";"] }
        }
    }))
    .unwrap();
    let proto = custom_keymap_to_protocol(&km).unwrap();
    assert_eq!(proto.sh_key, 'u');
    assert_eq!(proto.finals["ing"], vec!['k', ';']);

    let observed = parse_observed_app_modes(&json!({
        "entries": [{
            "app": "code",
            "zh_score": 1.0,
            "en_score": 9.0,
            "en_ratio": 0.9,
            "learned_mode": "en",
            "override_mode": null,
            "effective_mode": "en",
            "updated_at": 1_798_848_000
        }]
    }));
    assert_eq!(observed.len(), 1);
    assert_eq!(observed[0].learned_mode, "en");
    assert!(observed[0].override_mode.is_none());
}

#[test]
fn parse_sae_packs_orp_details_and_patch_json() {
    let sae = parse_sae_patches(&json!([{
        "patch_id": "dev-v1",
        "model_id": "otoha-zh-q4_k_m",
        "patch_name": "开发术语",
        "active": true,
        "size_bytes": 2 * 1024 * 1024
    }]));
    assert_eq!(sae[0].name, "开发术语");
    assert_eq!(sae[0].size_label, "2.0 MiB");

    let raw_rules = json!([{
        "rule_id": "orp-smart",
        "display_name": "智能规则",
        "version": "1.2.0",
        "description": "自动标点",
        "script_count": 3,
        "size_bytes": 4096,
        "enabled": true,
        "order_index": 0,
        "valid": true,
        "settings": [{
            "key": "max_len",
            "type": "int",
            "default": 12,
            "min": 1,
            "max": 64,
            "options": [],
            "label": "最大长度",
            "description": "单次触发上限"
        }],
        "effective_settings": { "max_len": 20 },
        "health": [{
            "script_id": "main.rhai",
            "enabled": true,
            "tripped": true,
            "trip_reason": "timeout"
        }]
    }]);

    let packs = parse_packs(&raw_rules, ExtensionPackKind::Rule);
    assert!(packs[0].has_tripped_script);
    assert_eq!(packs[0].entry_count, 3);
    assert_eq!(packs[0].order_index, Some(0));

    let details = parse_orp_details(&raw_rules);
    assert_eq!(details[0].settings[0].key, "max_len");
    assert_eq!(details[0].effective_settings["max_len"], "20");
    assert!(details[0].health[0].tripped);

    let patch = build_config_patch_json("/nonexistent.sock", &ExtendedConfigPatch::FuzzyPinyinMask(0xFFFF));
    assert_eq!(patch["fuzzy_pinyin_mask"], 0x07FF);
}
