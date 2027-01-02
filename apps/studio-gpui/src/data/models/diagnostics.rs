//! 系统诊断报告与精简统计兼容条目模型。
//!
//! 从 `data::models::stats` 拆出以保持单文件 ≤ 350 行，并通过 `stats` 与 `models` 统一重导出。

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

/// 每日输出字数趋势采样点（精简视图兼容结构）。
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
