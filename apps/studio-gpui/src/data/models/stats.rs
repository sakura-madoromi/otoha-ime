//! 打字推理统计完整报表（`StatsReport`）与快照领域模型。
//!
//! 严格对齐 `crates/core/otoha-storage/src/stats/report.rs` 的全部 38 项 `StatsOverview` 指标、
//! 6 项 `SourceBreakdown`、3 组直方图（延迟 12 桶 / 分差 8 桶 / 句长 6 桶）、每日/24 小时序列
//! 及模型/方案横评行，同时保留 `StatsSnapshot` 兼容字段供平滑过渡。

use serde::{Deserialize, Serialize};

use super::config::scheme_display_name;
pub use super::diagnostics::{
    DailyTrendPoint, DiagnosticCheck, DiagnosticReport, DiagnosticSeverity, DistributionItem,
};

/// 历史 Rime 方案 ID 别名（用于统计报表与分享卡片兼容旧记录展示）。
pub const LEGACY_SCHEME_LABELS: &[(&str, &str)] = &[
    ("otoha_double_pinyin_flypy", "小鹤双拼"),
    ("otoha_rime_ice", "全拼"),
];

/// 将输入方案 ID 格式化为中文显示名（兼容现役 9 方案与历史 Rime 别名）。
pub fn format_stats_scheme_label(id: &str, mark_legacy: bool) -> String {
    let mapped = scheme_display_name(id);
    if mapped != id {
        return mapped.to_owned();
    }
    for &(legacy_id, label) in LEGACY_SCHEME_LABELS {
        if id == legacy_id {
            return if mark_legacy {
                format!("{label}（旧）")
            } else {
                label.to_owned()
            };
        }
    }
    id.to_owned()
}

/// 统计视图时间窗选项。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum StatsRange {
    /// 今日统计。
    Today,
    /// 最近 7 天。
    #[default]
    Days7,
    /// 最近 30 天。
    Days30,
    /// 历史全部累计。
    All,
}

impl StatsRange {
    /// 返回分段控制器稳定键值。
    pub fn as_key(self) -> &'static str {
        match self {
            Self::Today => "today",
            Self::Days7 => "7d",
            Self::Days30 => "30d",
            Self::All => "all",
        }
    }

    /// 按键值解析时间窗。
    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "today" => Some(Self::Today),
            "7d" => Some(Self::Days7),
            "30d" => Some(Self::Days30),
            "all" => Some(Self::All),
            _ => None,
        }
    }
}

/// 统计总览指标（镜像 `otoha_storage::stats::report::StatsOverview` 全部 38 项字段）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StatsOverview {
    /// 总上屏次数。
    pub commits_total: u64,
    /// 总上屏汉字/字符数。
    pub chars_total: u64,
    /// 总拼音音节数。
    pub syllables_total: u64,
    /// 总有效击键数。
    pub keystrokes_total: u64,
    /// 总退格回改次数。
    pub backspaces_total: u64,
    /// 总 Esc 放弃输入次数。
    pub aborts_total: u64,
    /// 标点一键顶屏上屏次数。
    pub punct_commits_total: u64,
    /// 累计活跃打字秒数。
    pub active_seconds: f64,
    /// 平均字速（字/分）。
    pub cpm: f64,
    /// 平均击键速率（键/分）。
    pub kpm: f64,
    /// 10 秒滑窗峰值字速（字/分）。
    pub peak_cpm: f64,
    /// 10 秒滑窗峰值击键速率（键/分）。
    pub peak_kpm: f64,
    /// 平均码长（键/字）。
    pub avg_code_length: f64,
    /// 退格回改率（`0..=100`）。
    pub backspace_rate_pct: f64,
    /// 放弃输入率（`0..=100`）。
    pub abort_rate_pct: f64,
    /// 标点顶屏占比（`0..=100`）。
    pub punct_commit_rate_pct: f64,
    /// 神经整句首选命中率（`0..=100`）。
    pub top1_hit_rate_pct: f64,
    /// 神经辅助上屏率（`0..=100`）。
    pub neural_assist_rate_pct: f64,
    /// Top1–Top2 平均置信度分差（nats）。
    pub avg_margin: f64,
    /// 低分差轮换提示展示次数。
    pub hint_shown_total: u64,
    /// Tab 整句轮换触发次数。
    pub tab_cycles_total: u64,
    /// Tab 整句轮换救回成功次数。
    pub tab_rescues_total: u64,
    /// Tab 整句救回率（`0..=100`）。
    pub tab_rescue_rate_pct: f64,
    /// 神经推理调用总次数。
    pub predict_calls: u64,
    /// LRU 预测缓存命中次数。
    pub cache_hits: u64,
    /// 预测缓存命中率（`0..=100`）。
    pub cache_hit_rate_pct: f64,
    /// 多路径切分调用次数。
    pub multipath_calls: u64,
    /// 多路径切分占比（`0..=100`）。
    pub multipath_rate_pct: f64,
    /// 平均推理延迟（毫秒）。
    pub avg_latency_ms: f64,
    /// P50 推理延迟（毫秒）。
    pub p50_latency_ms: f64,
    /// P90 推理延迟（毫秒）。
    pub p90_latency_ms: f64,
    /// P95 推理延迟（毫秒）。
    pub p95_latency_ms: f64,
    /// P99 推理延迟（毫秒）。
    pub p99_latency_ms: f64,
    /// Beam 解码总步数。
    pub beam_steps_total: u64,
    /// 自适应剪枝跳过步数。
    pub beam_steps_pruned: u64,
    /// 自适应剪枝节流率（`0..=100`）。
    pub beam_pruned_pct: f64,
    /// 历史累计活跃天数。
    pub active_days: u64,
    /// 截至今日/昨日的连续打字天数。
    pub streak_days: u64,
}

/// 候选取词来源构成（6 项）。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SourceBreakdown {
    /// 神经整句首选上屏次数。
    pub otoha_top1: u64,
    /// 神经整句次选/轮换上屏次数。
    pub otoha_alt: u64,
    /// 神经候选词/前缀上屏次数。
    pub otoha_word: u64,
    /// 用户自定义短语上屏次数。
    pub user_phrase: u64,
    /// 内置实用工具上屏次数。
    pub utility: u64,
    /// 经典词库回退上屏次数。
    pub rime_fallback: u64,
}

impl SourceBreakdown {
    /// 返回 6 类候选来源总上屏次数。
    pub fn total(&self) -> u64 {
        self.otoha_top1
            .saturating_add(self.otoha_alt)
            .saturating_add(self.otoha_word)
            .saturating_add(self.user_phrase)
            .saturating_add(self.utility)
            .saturating_add(self.rime_fallback)
    }
}

/// 单日统计趋势采样点（完整协议行）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DailyPoint {
    /// 日期（`YYYY-MM-DD`）。
    pub day: String,
    /// 当日上屏字数。
    pub chars: u64,
    /// 当日上屏次数。
    pub commits: u64,
    /// 当日平均字速（字/分）。
    pub cpm: f64,
    /// 当日首选命中率（`0..=100`）。
    pub top1_hit_rate_pct: f64,
    /// 当日平均推理延迟（毫秒）。
    pub avg_latency_ms: f64,
}

/// 24 小时活跃节律分桶点。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HourlyPoint {
    /// 本地小时索引（`0..=23`）。
    pub hour: u32,
    /// 该时段累计上屏字数。
    pub chars: u64,
    /// 该时段累计上屏次数。
    pub commits: u64,
}

/// 模型包个人实测对比行。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModelStatsRow {
    /// 模型包唯一标识。
    pub model_id: String,
    /// 上屏次数。
    pub commits: u64,
    /// 上屏字数。
    pub chars: u64,
    /// 首选命中率（`0..=100`）。
    pub top1_hit_rate_pct: f64,
    /// 神经辅助率（`0..=100`）。
    pub neural_assist_rate_pct: f64,
    /// 平均置信度分差（nats）。
    pub avg_margin: f64,
    /// P50 推理延迟（毫秒）。
    pub p50_latency_ms: f64,
    /// P95 推理延迟（毫秒）。
    pub p95_latency_ms: f64,
}

/// 输入方案效率横评行。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SchemeStatsRow {
    /// 方案 ID（含历史 Rime 方案别名）。
    pub scheme: String,
    /// 上屏次数。
    pub commits: u64,
    /// 上屏字数。
    pub chars: u64,
    /// 平均字速（字/分）。
    pub cpm: f64,
    /// 平均击键速率（键/分）。
    pub kpm: f64,
    /// 平均码长（键/字）。
    pub avg_code_length: f64,
    /// 首选命中率（`0..=100`）。
    pub top1_hit_rate_pct: f64,
}

/// 完整零明文统计报表（1:1 对齐 `otoha_storage::stats::report::StatsReport`）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StatsReport {
    /// 统计时间窗键名（`"today"` / `"7d"` / `"30d"` / `"all"`）。
    pub range: String,
    /// 全部 38 项聚合核心与分位指标。
    pub overview: StatsOverview,
    /// 6 类候选取词来源构成。
    pub sources: SourceBreakdown,
    /// 12 桶推理延迟直方图（`<2ms` .. `200+ms`）。
    pub latency_histogram: [u64; 12],
    /// 8 桶置信度分差直方图（`<0.2` .. `>=6.0`）。
    pub margin_histogram: [u64; 8],
    /// 6 桶上屏句长直方图（1 字 / 2 字 / 3 字 / 4–6 字 / 7–12 字 / 13+ 字）。
    pub length_histogram: [u64; 6],
    /// 按日聚合趋势序列。
    pub daily: Vec<DailyPoint>,
    /// 24 小时活跃分布序列（`0..24`）。
    pub hourly: Vec<HourlyPoint>,
    /// 各模型包个人实测横评行。
    pub models: Vec<ModelStatsRow>,
    /// 各输入方案效率横评行。
    pub schemes: Vec<SchemeStatsRow>,
}

/// 输入与推理统计快照（内含完整 12 模块 `report: StatsReport` 并保留精简兼容字段）。
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct StatsSnapshot {
    /// 当前聚合时间窗。
    pub range: StatsRange,
    /// 总上屏汉字/字符数。
    pub total_chars: u64,
    /// 总有效拼音击键数。
    pub total_keystrokes: u64,
    /// 平均击键效率（字/键）。
    pub chars_per_keystroke: f32,
    /// 第一候选项命中率（`0.0..=1.0`）。
    pub top1_hit_rate: f32,
    /// 平均神经推理延迟（毫秒）。
    pub avg_latency_ms: f32,
    /// 近 7–30 天上屏字数趋势序列。
    pub trend: Vec<DailyTrendPoint>,
    /// 各本地模型使用占比分布。
    pub model_distribution: Vec<DistributionItem>,
    /// 候选来源（神经整句 / 自定义短语 / 自学习 / 基础词库）分布。
    pub source_distribution: Vec<DistributionItem>,
    /// 平均输入速度（字符/分钟）。
    #[serde(default)]
    pub cpm: f32,
    /// P95 神经推理延迟（毫秒）。
    #[serde(default)]
    pub p95_latency_ms: f32,
    /// 统计当前是否因隐私模式或关闭 `stats_enabled` 而暂停。
    #[serde(default)]
    pub stats_paused: bool,
    /// 完整零明文统计报表（供 12 模块仪表板与纯 Rust 分享卡片直接消费）。
    #[serde(default)]
    pub report: StatsReport,
}
