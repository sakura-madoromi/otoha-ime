//! 只读用户主动保存的前端选项，不把运行时状态或打字历史写回配置。
use otoha_inference::{
    composer::UserPhraseLookup,
    config::{ConfigPatch, RuntimeConfig, ToolsConfig, UserPhrase},
};
use std::{io::Read, path::PathBuf};

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub scheme: String,
    pub theme: String,
    pub reduced_motion: bool,
    pub scale: u16,
    pub font_size: f32,
    pub width: u16,
    pub page_size: u8,
    pub traditional: bool,
    pub compact: bool,
    pub comma_paging: bool,
    pub typo: bool,
    pub fuzzy: u16,
    pub learn_words: bool,
    pub sentence_prefix: bool,
    pub remember_apps: bool,
    pub no_windows: bool,
    pub no_tools: bool,
    pub tools_enabled: ToolsConfig,
    pub no_abbr: bool,
    pub no_brackets: bool,
    pub no_smart_number: bool,
    pub no_auto_punct: bool,
    pub punct_keys: Option<Vec<String>>,
    pub cycle_key: String,
    pub auto_theme: bool,
    pub ascii_punct: bool,
    pub no_underline: bool,
    pub brace: u8,
    pub phrases: Vec<UserPhrase>,
    pub advanced: Advanced,
}

// 只接收 Studio 已接通的运行时选项，不能借配置补丁开启前文或统计。
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Advanced {
    pub chunk_grid_enabled: Option<bool>,
    pub chunk_grid_trigger_key: Option<String>,
    pub chunk_repredict_mode: Option<otoha_inference::config::ChunkRepredictMode>,
    pub chunk_low_margin_threshold: Option<f32>,
    pub beam_width: Option<usize>,
    pub beam_prune_gap: Option<f32>,
    pub beam_prune_gap_auto: Option<bool>,
    pub max_segmentation_paths: Option<usize>,
    pub second_sentence_margin: Option<f32>,
    pub second_sentence_margin_auto: Option<bool>,
    pub partial_completion_enabled: Option<bool>,
    pub max_word_candidates: Option<usize>,
}
pub fn home() -> Option<PathBuf> {
    let root = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    (root.is_absolute() && !root.to_string_lossy().starts_with(r"\\"))
        .then(|| root.join("OtohaTSF"))
}
impl Preferences {
    pub fn read() -> Self {
        home().map(|dir| Self::read_from(&dir)).unwrap_or_default()
    }
    pub fn read_from(dir: &std::path::Path) -> Self {
        std::fs::File::open(dir.join("settings.json"))
            .ok()
            .and_then(|file| serde_json::from_reader::<_, Self>(file.take(262145)).ok())
            .unwrap_or_default()
    }
    pub fn tools(&self) -> ToolsConfig {
        if self.no_tools {
            // 兼容只有总开关的旧配置，首次保存后改用九个独立开关。
            ToolsConfig {
                datetime: false,
                uuid: false,
                calculator: false,
                unicode: false,
                emoji: false,
                lunar: false,
                converter: false,
                random: false,
                symbols: false,
            }
        } else {
            self.tools_enabled.clone()
        }
    }
    pub fn runtime(&self) -> RuntimeConfig {
        let mut cfg = RuntimeConfig {
            learning_enabled: false,
            stats_enabled: false,
            auto_app_mode_enabled: false,
            context_disambiguation_enabled: self.sentence_prefix,
            tools_enabled: self.tools(),
            input_scheme: if self.scheme.is_empty() {
                "full_pinyin".into()
            } else {
                self.scheme.clone()
            },
            traditional_chinese: self.traditional,
            candidate_page_size: self.size() as usize,
            typo_1edit_enabled: self.typo,
            abbr_pinyin_enabled: !self.no_abbr,
            fuzzy_pinyin_mask: self.fuzzy & 2047,
            candidate_underline: !self.no_underline,
            comma_period_paging: self.comma_paging,
            select_char_brackets: !self.no_brackets,
            smart_number_punct: !self.no_smart_number,
            punct_auto_commit: !self.no_auto_punct,
            sentence_cycle_key: self.cycle_key.clone(),
            double_pinyin_preedit_mode: if self.compact {
                "compact".into()
            } else {
                "expanded".into()
            },
            ..Default::default()
        };
        if let Some(keys) = &self.punct_keys {
            cfg.punct_auto_commit_keys.clone_from(keys);
        }
        let a = &self.advanced;
        cfg.apply_patch(ConfigPatch {
            chunk_grid_enabled: a.chunk_grid_enabled,
            chunk_grid_trigger_key: a.chunk_grid_trigger_key.clone(),
            chunk_repredict_mode: a.chunk_repredict_mode,
            chunk_low_margin_threshold: a.chunk_low_margin_threshold,
            beam_width: a.beam_width,
            beam_prune_gap: a.beam_prune_gap,
            beam_prune_gap_auto: a.beam_prune_gap_auto,
            max_segmentation_paths: a.max_segmentation_paths,
            second_sentence_margin: a.second_sentence_margin,
            second_sentence_margin_auto: a.second_sentence_margin_auto,
            partial_completion_enabled: a.partial_completion_enabled,
            max_word_candidates: a.max_word_candidates,
            ..Default::default()
        });
        cfg.sanitize();
        cfg
    }
    pub fn size(&self) -> u8 {
        if (3..=9).contains(&self.page_size) {
            self.page_size
        } else {
            RuntimeConfig::default().candidate_page_size as u8
        }
    }
}
impl UserPhraseLookup for Preferences {
    fn lookup(&self, code: &str, scheme: &str) -> Vec<UserPhrase> {
        let mut found: Vec<_> = self
            .phrases
            .iter()
            .filter(|p| {
                p.enabled
                    && p.code == code
                    && !p.text.is_empty()
                    && p.text.len() <= 512
                    && !p.text.chars().any(char::is_control)
                    && (p.scheme_filter.is_empty()
                        || p.scheme_filter == "all"
                        || p.scheme_filter == scheme)
            })
            .cloned()
            .collect();
        found.sort_by_key(|p| std::cmp::Reverse(p.weight));
        found.truncate(9);
        found
    }
}
