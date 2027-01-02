//! 打字推理统计快照与系统诊断报告领域模型。
//!
//! 承载零明文聚合统计指标（时间窗、每日趋势、模型/来源分布）与系统体检条目，
//! 供数据统计页、系统诊断页及协议解析器消费。

use serde::{Deserialize, Serialize};

/// 单项系统体检状态级别。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DiagnosticSeverity {
    /// 检查通过，状态正常。
    Ok,
    /// 存在需关注的非致命提醒。
    Warning,
    /// 检查失败，需人工干预或重启服务。
    Error,
}

/// 单条系统诊断检查项。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagnosticCheck {
    /// 检查项唯一键。
    pub id: String,
    /// 检查项标题。
    pub title: String,
    /// 检查状态级别。
    pub severity: DiagnosticSeverity,
    /// 简明诊断说明或定位路径。
    pub summary: String,
    /// 可选修复建议文案。
    pub suggestion: Option<String>,
}

/// 系统诊断汇总报告。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagnosticReport {
    /// 后台守护进程版本号（离线时为空）。
    pub runtime_version: String,
    /// 守护进程 Socket 路径或服务单元描述。
    pub service_endpoint: String,
    /// 全部体检条目。
    pub checks: Vec<DiagnosticCheck>,
}

impl DiagnosticReport {
    /// 统计通过、警告与异常条目数量 `(ok, warning, error)`。
    pub fn counts(&self) -> (usize, usize, usize) {
        let mut ok = 0;
        let mut warn = 0;
        let mut err = 0;
        for c in &self.checks {
            match c.severity {
                DiagnosticSeverity::Ok => ok += 1,
                DiagnosticSeverity::Warning => warn += 1,
                DiagnosticSeverity::Error => err += 1,
            }
        }
        (ok, warn, err)
    }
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

/// 每日输出字数趋势采样点。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DailyTrendPoint {
    /// 横轴日期或时段标签（如 `"12-27"`）。
    pub label: String,
    /// 对应上屏字数。
    pub chars: u64,
}

/// 分类占比分布项（模型使用分布 / 候选来源分布）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DistributionItem {
    /// 分类名称。
    pub label: String,
    /// 对应命中或上屏次数。
    pub count: u64,
    /// 归一化占比 `0.0..=1.0`。
    pub ratio: f32,
}

/// 瘦身版输入与推理统计快照（固定布局核心指标）。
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
}
