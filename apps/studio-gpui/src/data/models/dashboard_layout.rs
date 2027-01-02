//! 可自定义统计仪表板 12 模块目录、3 套预设与布局归一化逻辑。
//!
//! 1:1 对齐旧版 `apps/studio/src/composables/useDashboardLayout.ts`，
//! 供 `StudioUiPrefs.dashboard_layout` 持久化与 Wave 2 `DashboardView` / `DashboardCustomizer` 消费。

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

/// 统计仪表板内置布局预设标识。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DashboardPresetId {
    /// 精简核心 5 模块预设。
    Minimal,
    /// 效率分析 8 模块预设。
    Efficiency,
    /// 神经全量 12 模块预设。
    NeuralFull,
}

impl DashboardPresetId {
    /// 返回预设稳定键名。
    pub fn as_key(self) -> &'static str {
        match self {
            Self::Minimal => "minimal",
            Self::Efficiency => "efficiency",
            Self::NeuralFull => "neural_full",
        }
    }

    /// 按键名解析预设标识。
    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "minimal" => Some(Self::Minimal),
            "efficiency" => Some(Self::Efficiency),
            "neural_full" => Some(Self::NeuralFull),
            _ => None,
        }
    }
}

/// 单个统计模块在 12 列网格中的持久化布局配置项。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WidgetLayoutItem {
    /// 模块唯一标识（对应 `WIDGET_CATALOG` 中的 `id`）。
    pub id: String,
    /// 是否在仪表板中展示。
    pub enabled: bool,
    /// 12 列网格中占据的列宽（须落在 `allowed_spans` 内）。
    pub span: u8,
}

/// 单个统计模块的静态元数据定义。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WidgetMeta {
    /// 模块唯一标识。
    pub id: &'static str,
    /// 中文标题。
    pub title: &'static str,
    /// 模块说明文案。
    pub description: &'static str,
    /// 所属分组（`"speed"` / `"neural"` / `"compare"`）。
    pub category: &'static str,
    /// 默认列宽（`4` / `6` / `8` / `12`）。
    pub default_span: u8,
    /// 允许切换的列宽列表。
    pub allowed_spans: &'static [u8],
}

/// 全部 12 个统计模块的静态目录（顺序与旧版 `WIDGET_CATALOG` 严格一致）。
pub const WIDGET_CATALOG: &[WidgetMeta] = &[
    WidgetMeta {
        id: "speed_kpi",
        title: "打字与击键速度",
        description: "CPM（字/分）、KPM（键/分）以及 10 秒滑窗峰值爆发速率",
        category: "speed",
        default_span: 4,
        allowed_spans: &[4, 6, 12],
    },
    WidgetMeta {
        id: "efficiency_kpi",
        title: "码长与手感效率",
        description: "平均码长（键/字）、退格回改率、Esc 放弃率与标点一键顶屏率",
        category: "speed",
        default_span: 4,
        allowed_spans: &[4, 6, 12],
    },
    WidgetMeta {
        id: "neural_kpi",
        title: "神经引擎核心指标",
        description: "整句首选命中率、神经辅助率、LRU 缓存命中与多路径切分占比",
        category: "neural",
        default_span: 4,
        allowed_spans: &[4, 6, 12],
    },
    WidgetMeta {
        id: "daily_trend",
        title: "每日输入与命中趋势",
        description: "按日统计上屏字数、首选命中率与平均 CPM 折线/柱状图",
        category: "speed",
        default_span: 8,
        allowed_spans: &[6, 8, 12],
    },
    WidgetMeta {
        id: "source_breakdown",
        title: "候选取词来源构成",
        description: "首选整句、备选轮换、词组前缀、自定义短语、实用工具与经典词库占比",
        category: "neural",
        default_span: 4,
        allowed_spans: &[4, 6, 12],
    },
    WidgetMeta {
        id: "margin_confidence",
        title: "神经置信度与轮换漏斗",
        description: "Top1–Top2 分差直方图、低分差 ⇥ 提示触发与 Tab 轮换救回率",
        category: "neural",
        default_span: 6,
        allowed_spans: &[6, 8, 12],
    },
    WidgetMeta {
        id: "latency_histogram",
        title: "推理延迟与剪枝省算力",
        description: "12 桶延迟直方图、P50/P90/P95/P99 分位仪与自适应 Beam 剪枝节流率",
        category: "neural",
        default_span: 6,
        allowed_spans: &[6, 8, 12],
    },
    WidgetMeta {
        id: "sentence_length",
        title: "输入句长分布",
        description: "1 字、2 字、3 字、4–6 字、7–12 字与 13+ 字长句占比分布",
        category: "speed",
        default_span: 6,
        allowed_spans: &[4, 6, 12],
    },
    WidgetMeta {
        id: "hourly_heatmap",
        title: "24 小时活跃节律",
        description: "全天各时段输入字数热力分布矩阵",
        category: "speed",
        default_span: 6,
        allowed_spans: &[6, 8, 12],
    },
    WidgetMeta {
        id: "model_compare",
        title: "模型包个人实测对比",
        description: "不同本地模型包在真实日常输入中的命中率、分差与延迟横评",
        category: "compare",
        default_span: 6,
        allowed_spans: &[6, 12],
    },
    WidgetMeta {
        id: "scheme_compare",
        title: "全拼与双拼效率横评",
        description: "全拼与各套双拼方案的真实 CPM、KPM、平均码长与首选率对比",
        category: "compare",
        default_span: 6,
        allowed_spans: &[6, 12],
    },
    WidgetMeta {
        id: "milestone_export",
        title: "活跃里程碑与脱敏导出",
        description: "累计活跃天数、连续打字天数及纯数值 JSON/CSV 脱敏报表导出",
        category: "compare",
        default_span: 12,
        allowed_spans: &[6, 12],
    },
];

const MINIMAL_IDS: &[&str] = &[
    "speed_kpi",
    "efficiency_kpi",
    "neural_kpi",
    "daily_trend",
    "source_breakdown",
];

const EFFICIENCY_IDS: &[&str] = &[
    "speed_kpi",
    "efficiency_kpi",
    "neural_kpi",
    "daily_trend",
    "sentence_length",
    "hourly_heatmap",
    "scheme_compare",
    "milestone_export",
];

/// 按模块 ID 查找静态元数据。
pub fn widget_meta(id: &str) -> Option<&'static WidgetMeta> {
    WIDGET_CATALOG.iter().find(|m| m.id == id)
}

/// 生成指定预设对应的完整 12 项布局清单。
pub fn build_dashboard_preset(preset: DashboardPresetId) -> Vec<WidgetLayoutItem> {
    WIDGET_CATALOG
        .iter()
        .map(|meta| {
            let enabled = match preset {
                DashboardPresetId::Minimal => MINIMAL_IDS.contains(&meta.id),
                DashboardPresetId::Efficiency => EFFICIENCY_IDS.contains(&meta.id),
                DashboardPresetId::NeuralFull => true,
            };
            WidgetLayoutItem {
                id: meta.id.to_owned(),
                enabled,
                span: meta.default_span,
            }
        })
        .collect()
}

/// 对任意持久化布局数组执行严格归一化：
/// - 空数组回落至 `minimal` 预设；
/// - 丢弃未知或重复 ID；
/// - 将非法 `span` 修正为 `default_span`；
/// - 将缺失模块按目录顺序以 `enabled: false` 补齐至全部 12 项。
pub fn normalize_layout(raw: &[WidgetLayoutItem]) -> Vec<WidgetLayoutItem> {
    if raw.is_empty() {
        return build_dashboard_preset(DashboardPresetId::Minimal);
    }
    let mut seen: HashSet<&'static str> = HashSet::with_capacity(WIDGET_CATALOG.len());
    let mut out = Vec::with_capacity(WIDGET_CATALOG.len());
    for item in raw {
        let Some(meta) = widget_meta(&item.id) else {
            continue;
        };
        if !seen.insert(meta.id) {
            continue;
        }
        let span = if meta.allowed_spans.contains(&item.span) {
            item.span
        } else {
            meta.default_span
        };
        out.push(WidgetLayoutItem {
            id: meta.id.to_owned(),
            enabled: item.enabled,
            span,
        });
    }
    if out.is_empty() {
        return build_dashboard_preset(DashboardPresetId::Minimal);
    }
    for meta in WIDGET_CATALOG {
        if !seen.contains(meta.id) {
            out.push(WidgetLayoutItem {
                id: meta.id.to_owned(),
                enabled: false,
                span: meta.default_span,
            });
        }
    }
    out
}

/// 检测当前启用模块集合是否完全匹配三套内置预设之一；不匹配则返回 `None`（自定义）。
pub fn detect_dashboard_preset(items: &[WidgetLayoutItem]) -> Option<DashboardPresetId> {
    let enabled: HashSet<&str> = items
        .iter()
        .filter(|i| i.enabled)
        .map(|i| i.id.as_str())
        .collect();
    if enabled.len() == MINIMAL_IDS.len() && MINIMAL_IDS.iter().all(|id| enabled.contains(*id)) {
        return Some(DashboardPresetId::Minimal);
    }
    if enabled.len() == WIDGET_CATALOG.len() {
        return Some(DashboardPresetId::NeuralFull);
    }
    if enabled.len() == EFFICIENCY_IDS.len()
        && EFFICIENCY_IDS.iter().all(|id| enabled.contains(*id))
    {
        return Some(DashboardPresetId::Efficiency);
    }
    None
}

/// 切换指定模块的启用状态。
pub fn toggle_widget(items: &mut [WidgetLayoutItem], id: &str) {
    if let Some(target) = items.iter_mut().find(|x| x.id == id) {
        target.enabled = !target.enabled;
    }
}

/// 显式设置指定模块的启用状态。
pub fn set_widget_enabled(items: &mut [WidgetLayoutItem], id: &str, enabled: bool) {
    if let Some(target) = items.iter_mut().find(|x| x.id == id) {
        target.enabled = enabled;
    }
}

/// 按 `allowed_spans` 顺序轮切指定模块的列宽。
pub fn cycle_widget_span(items: &mut [WidgetLayoutItem], id: &str) {
    let Some(meta) = widget_meta(id) else {
        return;
    };
    let Some(target) = items.iter_mut().find(|x| x.id == id) else {
        return;
    };
    let idx = meta
        .allowed_spans
        .iter()
        .position(|&s| s == target.span)
        .unwrap_or(0);
    target.span = meta.allowed_spans[(idx + 1) % meta.allowed_spans.len()];
}

/// 设置指定模块的列宽（仅当目标列宽位于 `allowed_spans` 时生效）。
pub fn set_widget_span(items: &mut [WidgetLayoutItem], id: &str, span: u8) {
    let Some(meta) = widget_meta(id) else {
        return;
    };
    if !meta.allowed_spans.contains(&span) {
        return;
    }
    if let Some(target) = items.iter_mut().find(|x| x.id == id) {
        target.span = span;
    }
}

/// 将模块 `from_id` 移动至 `to_id` 所在位置。
pub fn move_widget(items: &mut Vec<WidgetLayoutItem>, from_id: &str, to_id: &str) {
    if from_id == to_id {
        return;
    }
    let Some(from_idx) = items.iter().position(|x| x.id == from_id) else {
        return;
    };
    let Some(to_idx) = items.iter().position(|x| x.id == to_id) else {
        return;
    };
    let moved = items.remove(from_idx);
    items.insert(to_idx, moved);
}
