//! 扩展配置、内置词库、习惯学习、应用模式、自定义双拼与 ORP 动态参数解析/构建器。
//!
//! 从 `backend::runtime_parse` 与 `backend::runtime_rpc` 拆出以保持每个模块 ≤ 350 行。

use std::collections::BTreeMap;

use anyhow::{Result, anyhow};
use otoha_protocol::types::{DoublePinyinDef, ZeroInitialMode};
use serde_json::Value;

use super::parse::{bool_field, non_empty_str, str_field};
use crate::data::{
    AppModeEntrySummary, CustomKeymapSummary, ExtendedConfigSummary, FullUserPhraseEntry,
    LearningStatusSummary, LexiconInfoSummary, OrpPackDetail, OrpScriptHealth, OrpSettingSchema,
    ToolsConfigSummary,
};

/// 解析完整扩展 `RuntimeConfig` 字段。
pub(crate) fn parse_extended_config(cfg: &Value) -> ExtendedConfigSummary {
    let def = ExtendedConfigSummary::default();
    let tools_val = &cfg["tools_enabled"];
    let mut tools = ToolsConfigSummary::default();
    for key in [
        "datetime", "uuid", "calculator", "unicode", "emoji", "lunar", "converter", "random",
        "symbols",
    ] {
        if let Some(v) = tools_val[key].as_bool() {
            tools.set_by_key(key, v);
        }
    }
    let punct_keys = cfg["punct_auto_commit_keys"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_else(|| def.punct_auto_commit_keys.clone());
    let str_vec = |key: &str| -> Vec<String> {
        cfg[key]
            .as_array()
            .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect())
            .unwrap_or_default()
    };
    let f32_or = |key: &str, fallback: f32| cfg[key].as_f64().map(|v| v as f32).unwrap_or(fallback);
    let u8_or = |key: &str, fallback: u8| cfg[key].as_u64().map(|v| v as u8).unwrap_or(fallback);

    ExtendedConfigSummary {
        punct_auto_commit: bool_field(cfg, "punct_auto_commit", def.punct_auto_commit),
        punct_auto_commit_keys: punct_keys,
        smart_number_punct: bool_field(cfg, "smart_number_punct", def.smart_number_punct),
        comma_period_paging: bool_field(cfg, "comma_period_paging", def.comma_period_paging),
        select_char_brackets: bool_field(cfg, "select_char_brackets", def.select_char_brackets),
        brace_punct_mode: non_empty_str(cfg, "brace_punct_mode").unwrap_or(def.brace_punct_mode),
        double_pinyin_preedit_mode: non_empty_str(cfg, "double_pinyin_preedit_mode")
            .unwrap_or(def.double_pinyin_preedit_mode),
        candidate_underline: bool_field(cfg, "candidate_underline", def.candidate_underline),
        adaptive_candidate_count: bool_field(
            cfg,
            "adaptive_candidate_count",
            def.adaptive_candidate_count,
        ),
        tab_beam_width: u8_or("tab_beam_width", def.tab_beam_width).min(16),
        sentence_cycle_key: non_empty_str(cfg, "sentence_cycle_key")
            .unwrap_or(def.sentence_cycle_key),
        sentence_cycle_diff_badge: bool_field(
            cfg,
            "sentence_cycle_diff_badge",
            def.sentence_cycle_diff_badge,
        ),
        sentence_cycle_hint_margin: f32_or(
            "sentence_cycle_hint_margin",
            def.sentence_cycle_hint_margin,
        ),
        sentence_cycle_hint_delay_ms: cfg["sentence_cycle_hint_delay_ms"]
            .as_u64()
            .map(|v| v as u32)
            .unwrap_or(def.sentence_cycle_hint_delay_ms),
        chunk_grid_enabled: bool_field(cfg, "chunk_grid_enabled", def.chunk_grid_enabled),
        chunk_grid_trigger_key: non_empty_str(cfg, "chunk_grid_trigger_key")
            .unwrap_or(def.chunk_grid_trigger_key),
        chunk_repredict_mode: non_empty_str(cfg, "chunk_repredict_mode")
            .unwrap_or(def.chunk_repredict_mode),
        chunk_low_margin_threshold: f32_or(
            "chunk_low_margin_threshold",
            def.chunk_low_margin_threshold,
        ),
        auto_punct_enabled: bool_field(cfg, "auto_punct_enabled", def.auto_punct_enabled),
        auto_punct_commit_key: non_empty_str(cfg, "auto_punct_commit_key")
            .unwrap_or(def.auto_punct_commit_key),
        auto_punct_ghost_preview: bool_field(
            cfg,
            "auto_punct_ghost_preview",
            def.auto_punct_ghost_preview,
        ),
        model_supports_auto_punct: bool_field(
            cfg,
            "model_supports_auto_punct",
            def.model_supports_auto_punct,
        ),
        stats_enabled: bool_field(cfg, "stats_enabled", def.stats_enabled),
        learning_enabled: bool_field(cfg, "learning_enabled", def.learning_enabled),
        context_disambiguation_enabled: bool_field(
            cfg,
            "context_disambiguation_enabled",
            def.context_disambiguation_enabled,
        ),
        auto_app_mode_enabled: bool_field(cfg, "auto_app_mode_enabled", def.auto_app_mode_enabled),
        excluded_apps: str_vec("excluded_apps"),
        stats_excluded_apps: str_vec("stats_excluded_apps"),
        abbr_pinyin_enabled: bool_field(cfg, "abbr_pinyin_enabled", def.abbr_pinyin_enabled),
        fuzzy_pinyin_mask: cfg["fuzzy_pinyin_mask"].as_u64().unwrap_or(0) as u16,
        typo_1edit_enabled: bool_field(cfg, "typo_1edit_enabled", def.typo_1edit_enabled),
        beam_prune_gap: f32_or("beam_prune_gap", def.beam_prune_gap),
        beam_prune_gap_auto: bool_field(cfg, "beam_prune_gap_auto", def.beam_prune_gap_auto),
        max_segmentation_paths: u8_or("max_segmentation_paths", def.max_segmentation_paths),
        second_sentence_margin: f32_or("second_sentence_margin", def.second_sentence_margin),
        second_sentence_margin_auto: bool_field(
            cfg,
            "second_sentence_margin_auto",
            def.second_sentence_margin_auto,
        ),
        max_word_candidates: u8_or("max_word_candidates", def.max_word_candidates),
        effective_beam_width: u8_or("effective_beam_width", def.effective_beam_width),
        model_recommended_beam_width: u8_or(
            "model_recommended_beam_width",
            def.model_recommended_beam_width,
        ),
        effective_beam_prune_gap: f32_or("effective_beam_prune_gap", def.effective_beam_prune_gap),
        effective_second_sentence_margin: f32_or(
            "effective_second_sentence_margin",
            def.effective_second_sentence_margin,
        ),
        tools_enabled: tools,
    }
}

/// 解析内置 OLEX 词库详情（`status.lexicon`）。
pub(crate) fn parse_lexicon_info(val: &Value) -> Option<LexiconInfoSummary> {
    if val.is_null() || !val.is_object() {
        return None;
    }
    Some(LexiconInfoSummary {
        loaded: bool_field(val, "loaded", false),
        path: str_field(val, "path"),
        size_bytes: val["size_bytes"].as_u64().unwrap_or(0),
        sha256_prefix: str_field(val, "sha256_prefix"),
        syllables: val["syllables"].as_u64().unwrap_or(0),
        single_chars: val["single_chars"].as_u64().unwrap_or(0),
        phrases_2_4: val["phrases_2_4"].as_u64().unwrap_or(0),
        s2t_entries: val["s2t_entries"].as_u64().unwrap_or(0),
        emoji_entries: val["emoji_entries"].as_u64().unwrap_or(0),
    })
}

/// 解析本地习惯学习库状态摘要（`snapshot.learning` 或 `status.learning`）。
pub(crate) fn parse_learning_status(val: &Value) -> Option<LearningStatusSummary> {
    if val.is_null() || !val.is_object() {
        return None;
    }
    Some(LearningStatusSummary {
        learning_enabled: bool_field(val, "learning_enabled", true),
        privacy_mode: bool_field(val, "privacy_mode", false),
        db_exists: bool_field(val, "db_exists", false),
        db_bytes: val["db_bytes"].as_u64().unwrap_or(0),
        phrase_count: val["phrase_count"].as_u64().unwrap_or(0),
        active_count: val["active_count"].as_u64().unwrap_or(0),
        observing_count: val["observing_count"].as_u64().unwrap_or(0),
        bigram_count: val["bigram_count"].as_u64().unwrap_or(0),
        tombstone_count: val["tombstone_count"].as_u64().unwrap_or(0),
        db_path: str_field(val, "db_path"),
    })
}

/// 解析 `list_app_modes` 响应中的完整观测条目数组。
pub(crate) fn parse_observed_app_modes(val: &Value) -> Vec<AppModeEntrySummary> {
    val["entries"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|e| {
                    Some(AppModeEntrySummary {
                        app: e["app"].as_str()?.to_owned(),
                        zh_score: e["zh_score"].as_f64().unwrap_or(0.0),
                        en_score: e["en_score"].as_f64().unwrap_or(0.0),
                        en_ratio: e["en_ratio"].as_f64().unwrap_or(0.0),
                        learned_mode: str_field(e, "learned_mode"),
                        override_mode: non_empty_str(e, "override_mode"),
                        effective_mode: str_field(e, "effective_mode"),
                        updated_at: e["updated_at"].as_i64().unwrap_or(0),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// 解析 `get_custom_keymap` 返回的完整 27 键双拼定义。
pub(crate) fn parse_custom_keymap(val: &Value) -> Option<CustomKeymapSummary> {
    let km = if val.get("keymap").is_some() { &val["keymap"] } else { val };
    if !km.is_object() {
        return None;
    }
    let finals = km["finals"]
        .as_object()
        .map(|obj| {
            obj.iter()
                .map(|(k, v)| {
                    let keys = v
                        .as_array()
                        .map(|a| a.iter().filter_map(|c| c.as_str().map(str::to_owned)).collect())
                        .unwrap_or_default();
                    (k.clone(), keys)
                })
                .collect()
        })
        .unwrap_or_default();
    Some(CustomKeymapSummary {
        id: non_empty_str(km, "id").unwrap_or_else(|| "custom".to_owned()),
        name: non_empty_str(km, "name").unwrap_or_else(|| "自定义双拼".to_owned()),
        description: str_field(km, "description"),
        zero_initial_mode: non_empty_str(km, "zero_initial_mode")
            .unwrap_or_else(|| "flypy_zrm".to_owned()),
        sh_key: non_empty_str(km, "sh_key").unwrap_or_else(|| "u".to_owned()),
        ch_key: non_empty_str(km, "ch_key").unwrap_or_else(|| "i".to_owned()),
        zh_key: non_empty_str(km, "zh_key").unwrap_or_else(|| "v".to_owned()),
        finals,
    })
}

/// 将前端 `CustomKeymapSummary` 转为协议结构 `DoublePinyinDef`。
pub(crate) fn custom_keymap_to_protocol(k: &CustomKeymapSummary) -> Result<DoublePinyinDef> {
    let first_char = |s: &str, name: &str| {
        s.chars().next().ok_or_else(|| anyhow!("{name} 键不能为空"))
    };
    let zero_initial_mode = match k.zero_initial_mode.as_str() {
        "o_or_self_prefix" => ZeroInitialMode::OOrSelfPrefix,
        "fixed_o" => ZeroInitialMode::FixedO,
        _ => ZeroInitialMode::FlypyZrm,
    };
    let mut finals = BTreeMap::new();
    for (fin, keys) in &k.finals {
        let chars: Vec<char> = keys
            .iter()
            .filter_map(|s| s.chars().next().map(|c| c.to_ascii_lowercase()))
            .collect();
        if !chars.is_empty() {
            finals.insert(fin.clone(), chars);
        }
    }
    // `ve` 未单独配置 `ue` 时自动镜像回写，保证 `jue/que/xue/yue` 与 `nve/lve` 正常切分。
    if let Some(ve_keys) = finals.get("ve").cloned()
        && !ve_keys.is_empty()
        && finals.get("ue").is_none_or(|v| v.is_empty())
    {
        finals.insert("ue".to_owned(), ve_keys);
    }
    Ok(DoublePinyinDef {
        id: if k.id.trim().is_empty() { "custom".to_owned() } else { k.id.clone() },
        name: if k.name.trim().is_empty() { "自定义双拼".to_owned() } else { k.name.clone() },
        description: k.description.clone(),
        zero_initial_mode,
        sh_key: first_char(&k.sh_key, "sh")?,
        ch_key: first_char(&k.ch_key, "ch")?,
        zh_key: first_char(&k.zh_key, "zh")?,
        finals,
    })
}

/// 解析 `rule_packs.packs` 中的动态设置项模式、生效值与脚本健康状态。
pub(crate) fn parse_orp_details(val: &Value) -> Vec<OrpPackDetail> {
    val.as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|p| {
                    let rule_id = p["rule_id"].as_str()?.to_owned();
                    let settings = p["settings"]
                        .as_array()
                        .map(|items| {
                            items
                                .iter()
                                .filter_map(|s| {
                                    Some(OrpSettingSchema {
                                        key: s["key"].as_str()?.to_owned(),
                                        value_type: str_field(s, "type"),
                                        default_json: s["default"].to_string(),
                                        min: s["min"].as_f64(),
                                        max: s["max"].as_f64(),
                                        options: s["options"]
                                            .as_array()
                                            .map(|o| {
                                                o.iter()
                                                    .filter_map(|x| x.as_str().map(str::to_owned))
                                                    .collect()
                                            })
                                            .unwrap_or_default(),
                                        label: str_field(s, "label"),
                                        description: str_field(s, "description"),
                                    })
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    let effective_settings = p["effective_settings"]
                        .as_object()
                        .map(|obj| obj.iter().map(|(k, v)| (k.clone(), v.to_string())).collect())
                        .unwrap_or_default();
                    let health = p["health"]
                        .as_array()
                        .map(|items| {
                            items
                                .iter()
                                .filter_map(|h| {
                                    Some(OrpScriptHealth {
                                        script_id: h["script_id"].as_str()?.to_owned(),
                                        enabled: bool_field(h, "enabled", true),
                                        tripped: bool_field(h, "tripped", false),
                                        trip_reason: non_empty_str(h, "trip_reason"),
                                    })
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    Some(OrpPackDetail { rule_id, settings, effective_settings, health })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// 将 `FullUserPhraseEntry` 列表映射到 `UserPhrase`。
pub(crate) fn to_protocol_user_phrases(
    items: &[FullUserPhraseEntry],
) -> Vec<otoha_protocol::types::UserPhrase> {
    items
        .iter()
        .map(|p| otoha_protocol::types::UserPhrase {
            id: p.id.clone(),
            code: p.code.trim().to_owned(),
            text: p.text.trim().to_owned(),
            weight: p.weight,
            scheme_filter: p.scheme_filter.clone(),
            enabled: p.enabled,
        })
        .collect()
}
