//! 运行时配置、快捷工具、应用模式与输入方案领域模型。
//!
//! 字段名与 `otoha-protocol` 的运行时配置与应用模式协议保持一致，
//! 供偏好设置页、输入方案页、托盘菜单与守护进程 RPC 解析器共享。

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// 标点一键顶屏默认 8 键集合（与 `RuntimeConfig::default()` 一致）。
pub const DEFAULT_PUNCT_AUTO_COMMIT_KEYS: &[&str] = &[",", ".", ";", ":", "!", "?", "\\", "^"];

/// V2.1 11 位模糊音掩码标签（bit 0..=10：6 组声母 + 5 组韵母）。
pub const FUZZY_PINYIN_PAIRS: &[(u16, &str, &str)] = &[
    (1 << 0, "z / zh", "声母"),
    (1 << 1, "c / ch", "声母"),
    (1 << 2, "s / sh", "声母"),
    (1 << 3, "l / n", "声母"),
    (1 << 4, "f / h", "声母"),
    (1 << 5, "r / l", "声母"),
    (1 << 6, "an / ang", "韵母"),
    (1 << 7, "en / eng", "韵母"),
    (1 << 8, "in / ing", "韵母"),
    (1 << 9, "ian / iang", "韵母"),
    (1 << 10, "uan / uang", "韵母"),
];

/// 返回输入方案 ID 对应的中文显示名称。
pub fn scheme_display_name(id: &str) -> &str {
    match id {
        "full_pinyin" => "全拼",
        "flypy" => "小鹤双拼",
        "zrm" => "自然码双拼",
        "mspy" => "微软双拼",
        "sogou" => "搜狗双拼",
        "abc" => "智能 ABC 双拼",
        "ziguang" => "紫光双拼",
        "jiajia" => "拼音加加双拼",
        "custom" => "自定义双拼",
        other => other,
    }
}

/// 应用级自动模式覆盖规则（如终端默认英文、密码框强制隐私无痕）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppModeRule {
    /// 目标应用进程名或窗口类标识（如 `Alacritty`、`org.keepassxc.KeePassXC`）。
    pub app_id: String,
    /// 目标策略标签（`"ascii"` / `"chinese"` / `"privacy_zdr"`）。
    pub mode: String,
}

/// 完整应用初始中英文模式观测与覆盖摘要（镜像 `otoha_protocol::types::AppModeEntry`）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppModeEntrySummary {
    /// 应用标识（进程名或窗口类）。
    pub app: String,
    /// 累计中文倾向分值。
    pub zh_score: f64,
    /// 累计英文倾向分值。
    pub en_score: f64,
    /// 英文倾向占比（`0.0..=1.0`）。
    pub en_ratio: f64,
    /// 自动学习结论：`"zh"` / `"en"` / `"neutral"`。
    pub learned_mode: String,
    /// 用户手动钉选覆盖：`"zh"` / `"en"` 或 `None`（跟随自动）。
    pub override_mode: Option<String>,
    /// 综合生效初始模式：`"zh"` / `"en"`。
    pub effective_mode: String,
    /// 最近更新 Unix 秒。
    pub updated_at: i64,
}

/// 单个双拼键帽的声母与韵母映射元数据。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyCapMeta {
    /// 按键字符（小写 `a`–`z` 或 `;`）。
    pub key: String,
    /// 对应的声母（空字符串表示无独立声母映射）。
    pub initial: String,
    /// 对应的韵母列表（如 `["iu"]`、`["ang"]`）。
    pub finals: Vec<String>,
}

/// 输入方案展示摘要（全拼或双拼）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SchemeSummary {
    /// 方案唯一标识。
    pub id: String,
    /// 中文展示名称。
    pub name: String,
    /// `"full_pinyin"` 或 `"double_pinyin"`。
    pub kind: String,
    /// 方案简明说明。
    pub description: String,
    /// 是否使用分号 `;` 参与韵母编码。
    pub uses_semicolon: bool,
    /// 零声母规则说明。
    pub zero_initial_hint: String,
    /// 双拼键帽映射表（全拼为空）。
    pub keymap: Vec<KeyCapMeta>,
}

/// 完整自定义双拼键位定义（镜像 `otoha_protocol::types::DoublePinyinDef`）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomKeymapSummary {
    /// 方案标识（固定 `"custom"`）。
    pub id: String,
    /// 展示名称。
    pub name: String,
    /// 描述文案。
    pub description: String,
    /// 零声母规则：`"flypy_zrm"` / `"o_or_self_prefix"` / `"fixed_o"`。
    pub zero_initial_mode: String,
    /// `sh` 声母键（单字符小写 ASCII）。
    pub sh_key: String,
    /// `ch` 声母键（单字符小写 ASCII）。
    pub ch_key: String,
    /// `zh` 声母键（单字符小写 ASCII）。
    pub zh_key: String,
    /// 韵母到按键列表映射（如 `"ang" -> ["h"]`）。
    pub finals: BTreeMap<String, Vec<String>>,
}

/// Rust 原生 9 项内置快捷工具开关（镜像 `otoha_protocol::types::ToolsConfig`）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolsConfigSummary {
    /// 日期时间展开（`rq` / `sj` / `=date`）。
    pub datetime: bool,
    /// UUID 生成。
    pub uuid: bool,
    /// 科学计算器。
    pub calculator: bool,
    /// Unicode 码点查询与反查。
    pub unicode: bool,
    /// Emoji 联想面板。
    pub emoji: bool,
    /// 农历与节气查询。
    pub lunar: bool,
    /// 单位/进制换算。
    pub converter: bool,
    /// 随机密码与随机数生成。
    pub random: bool,
    /// 特殊符号面板。
    pub symbols: bool,
}

impl Default for ToolsConfigSummary {
    fn default() -> Self {
        Self {
            datetime: true, uuid: true, calculator: true, unicode: true, emoji: true,
            lunar: true, converter: true, random: true, symbols: true,
        }
    }
}

impl ToolsConfigSummary {
    /// 按协议键名更新单个快捷工具开关；未知键返回 `false`。
    pub fn set_by_key(&mut self, key: &str, value: bool) -> bool {
        match key {
            "datetime" => self.datetime = value,
            "uuid" => self.uuid = value,
            "calculator" => self.calculator = value,
            "unicode" => self.unicode = value,
            "emoji" => self.emoji = value,
            "lunar" => self.lunar = value,
            "converter" => self.converter = value,
            "random" => self.random = value,
            "symbols" => self.symbols = value,
            _ => return false,
        }
        true
    }
}

/// 偏好设置页与托盘共享的核心配置摘要。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StudioConfigSummary {
    /// 神经整句推理总开关。
    pub enabled: bool,
    /// 未完音节续写预览开关。
    pub partial_completion_enabled: bool,
    /// 繁体中文输出开关。
    pub traditional_chinese: bool,
    /// 全局隐私无痕模式（ZDR，不记录上下文、不自学习、不写统计）。
    pub privacy_mode: bool,
    /// 敏感输入框自动触发无痕策略（对应 `ComposeNoRecord`）。
    pub auto_privacy_on_password: bool,
    /// 候选词页大小（`3..=9`）。
    pub candidate_page_size: u8,
    /// 神经解码束宽（`2..=8`）。
    pub beam_width: u8,
    /// 当前输入方案标识。
    pub input_scheme: String,
    /// 应用模式覆盖规则表。
    pub app_modes: Vec<AppModeRule>,
    /// 完整扩展运行时配置（标点、矩阵、模糊音、高级解码、9 项快捷工具等）。
    #[serde(default)]
    pub extended: ExtendedConfigSummary,
}

impl Default for StudioConfigSummary {
    fn default() -> Self {
        Self {
            enabled: true,
            partial_completion_enabled: true,
            traditional_chinese: false,
            privacy_mode: false,
            auto_privacy_on_password: true,
            candidate_page_size: 5,
            beam_width: 4,
            input_scheme: "full_pinyin".to_owned(),
            app_modes: Vec::new(),
            extended: ExtendedConfigSummary::default(),
        }
    }
}

/// 扩展运行时配置摘要（挂在 `StudioConfigSummary::extended` 下保持向后兼容）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ExtendedConfigSummary {
    /// 高频标点一键顶屏总开关。
    pub punct_auto_commit: bool,
    /// 允许一键顶屏的 ASCII 标点集合（至多 8 项）。
    pub punct_auto_commit_keys: Vec<String>,
    /// 数字后紧跟 `.` 或 `:` 时自动输出半角标点。
    pub smart_number_punct: bool,
    /// 是否保留 `,` / `.` 作为候选翻页键。
    pub comma_period_paging: bool,
    /// 是否启用 `[` / `]` 以词定字。
    pub select_char_brackets: bool,
    /// 中文标点态花括号映射样式：`"corner"` / `"double_corner"` / `"halfwidth"`。
    pub brace_punct_mode: String,
    /// 双拼顶部预编辑风格：`"expanded"` / `"compact"`。
    pub double_pinyin_preedit_mode: String,
    /// 是否为神经预测候选绘制底线下划线标识。
    pub candidate_underline: bool,
    /// 整句轮换键：`"tab"` / `"grave"` / `"off"`。
    pub sentence_cycle_key: String,
    /// 是否展示整句轮换差异角标。
    pub sentence_cycle_diff_badge: bool,
    /// 整句轮换提示分差阈值（`0.0..=3.0`）。
    pub sentence_cycle_hint_margin: f32,
    /// 整句轮换提示延迟（毫秒，`0..=2000`）。
    pub sentence_cycle_hint_delay_ms: u32,
    /// 是否启用二维多粒度词组修订矩阵。
    pub chunk_grid_enabled: bool,
    /// 修订矩阵触发键：`"ctrl_down"` / `"tab"` / `"down"` / `"shift_tab"` / `"off"`。
    pub chunk_grid_trigger_key: String,
    /// 修订矩阵确认后的重预测策略：`"lock_left_auto"` / `"explicit"`。
    pub chunk_repredict_mode: String,
    /// 修订矩阵低置信度分差阈值（`0.0..=5.0`）。
    pub chunk_low_margin_threshold: f32,
    /// 是否启用本地零明文打字统计。
    pub stats_enabled: bool,
    /// 是否启用本地输入习惯学习。
    pub learning_enabled: bool,
    /// 是否启用前文上下文消歧（纯内存、零落盘）。
    pub context_disambiguation_enabled: bool,
    /// 是否启用按应用自动学习初始中英文模式。
    pub auto_app_mode_enabled: bool,
    /// 隐私直通应用列表（完全跳过输入法引擎与统计）。
    pub excluded_apps: Vec<String>,
    /// 仅排除统计的应用列表。
    pub stats_excluded_apps: Vec<String>,
    /// 全拼简码与简全混拼开关。
    pub abbr_pinyin_enabled: bool,
    /// V2.1 11 位模糊音掩码。
    pub fuzzy_pinyin_mask: u16,
    /// V2.1 全拼邻键 1-edit 纠错开关。
    pub typo_1edit_enabled: bool,
    /// 自适应 Beam 剪枝阈值（`0.0..=12.0`）。
    pub beam_prune_gap: f32,
    /// 是否自动跟随模型清单推荐的剪枝阈值。
    pub beam_prune_gap_auto: bool,
    /// 最大切分路径数（`1..=4`）。
    pub max_segmentation_paths: u8,
    /// 第二整句展示分差上限（`0.0..=3.0`）。
    pub second_sentence_margin: f32,
    /// 是否自动跟随模型清单推荐的第二整句分差上限。
    pub second_sentence_margin_auto: bool,
    /// 最大词候选数（`0..=8`）。
    pub max_word_candidates: u8,
    /// 当前实际生效的束宽（只读派生）。
    pub effective_beam_width: u8,
    /// 当前模型清单推荐的束宽（只读派生）。
    pub model_recommended_beam_width: u8,
    /// 当前实际生效的剪枝阈值（只读派生）。
    pub effective_beam_prune_gap: f32,
    /// 当前实际生效的第二整句分差上限（只读派生）。
    pub effective_second_sentence_margin: f32,
    /// 9 项内置快捷工具开关。
    pub tools_enabled: ToolsConfigSummary,
}

impl Default for ExtendedConfigSummary {
    fn default() -> Self {
        Self {
            punct_auto_commit: true,
            punct_auto_commit_keys: DEFAULT_PUNCT_AUTO_COMMIT_KEYS.iter().map(|s| (*s).to_owned()).collect(),
            smart_number_punct: true,
            comma_period_paging: false,
            select_char_brackets: true,
            brace_punct_mode: "corner".to_owned(),
            double_pinyin_preedit_mode: "expanded".to_owned(),
            candidate_underline: true,
            sentence_cycle_key: "tab".to_owned(),
            sentence_cycle_diff_badge: true,
            sentence_cycle_hint_margin: 1.0,
            sentence_cycle_hint_delay_ms: 400,
            chunk_grid_enabled: true,
            chunk_grid_trigger_key: "ctrl_down".to_owned(),
            chunk_repredict_mode: "lock_left_auto".to_owned(),
            chunk_low_margin_threshold: 0.35,
            stats_enabled: true,
            learning_enabled: true,
            context_disambiguation_enabled: true,
            auto_app_mode_enabled: true,
            excluded_apps: Vec::new(),
            stats_excluded_apps: Vec::new(),
            abbr_pinyin_enabled: true,
            fuzzy_pinyin_mask: 0,
            typo_1edit_enabled: false,
            beam_prune_gap: 5.5,
            beam_prune_gap_auto: true,
            max_segmentation_paths: 3,
            second_sentence_margin: 1.1,
            second_sentence_margin_auto: true,
            max_word_candidates: 4,
            effective_beam_width: 5,
            model_recommended_beam_width: 5,
            effective_beam_prune_gap: 5.5,
            effective_second_sentence_margin: 1.1,
            tools_enabled: ToolsConfigSummary::default(),
        }
    }
}
