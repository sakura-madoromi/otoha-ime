//! Studio 前端只读数据快照与诊断领域类型定义。
//!
//! 集中维护与 `otoha-protocol` 对齐的强类型视图模型：
//! - `DiagnosticSeverity`、`DiagnosticCheck`、`DiagnosticReport`；
//! - `ModelSummary`、`AppModeRule`、`StudioConfigSummary`、`StudioSnapshot`；
//! - `scheme_display_name` 输入方案中文展示映射。

use serde::{Deserialize, Serialize};

use super::types_catalog::{OrpPackDetail, UpdaterExtendedSummary};
use super::types_ext::{
    ExtensionPackSummary, LearnedPhraseEntry, SaePatchSummary, SchemeSummary, StatsSnapshot,
    UpdaterSnapshot, UserPhraseEntry,
};
use super::types_runtime::{
    AppModeEntrySummary, CustomKeymapSummary, ExtendedConfigSummary, FullUserPhraseEntry,
    LearningStatusSummary, LexiconInfoSummary,
};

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

/// 本地已安装模型包摘要。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelSummary {
    /// 模型唯一标识符。
    pub id: String,
    /// 是否为当前激活模型。
    pub active: bool,
    /// 校验和与文件完整性是否通过。
    pub valid: bool,
    /// 与当前推理引擎版本是否兼容。
    pub compatible: bool,
}

/// 应用级自动模式覆盖规则（如终端默认英文、密码框强制隐私无痕）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppModeRule {
    /// 目标应用进程名或窗口类标识（如 `Alacritty`、`org.keepassxc.KeePassXC`）。
    pub app_id: String,
    /// 目标策略标签（`"ascii"` / `"chinese"` / `"privacy_zdr"`）。
    pub mode: String,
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
    /// 敏感输入框自动触发无痕策略（对应 PR #11 `ComposeNoRecord`）。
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

/// Studio 全量视图快照，由后端聚合守护进程状态与本地更新元数据后产出。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct StudioSnapshot {
    /// 后台 `otoha-runtime` 守护进程是否在线可达。
    pub runtime_online: bool,
    /// 当前模型是否已加载就绪。
    pub model_ready: bool,
    /// 当前激活模型 ID（未安装或未加载时为 `None`）。
    pub active_model_id: Option<String>,
    /// 若检测到新版本则包含语义化版本号（如 `"0.6.0"`）。
    pub available_update_version: Option<String>,
    /// 核心配置摘要。
    pub config: StudioConfigSummary,
    /// 已发现本地模型包列表。
    pub models: Vec<ModelSummary>,
    /// 本地已导入的 SAE 微调补丁列表。
    pub sae_patches: Vec<SaePatchSummary>,
    /// 已安装的 OLP 词库包与 ORP 规则包列表。
    pub packs: Vec<ExtensionPackSummary>,
    /// 更新中心快照（含隐私授权、版本检测、钉选与下载进度）。
    pub updater: UpdaterSnapshot,
    /// 可用输入方案与双拼键帽图谱元数据。
    pub schemes: Vec<SchemeSummary>,
    /// 用户自定义短语列表。
    pub user_phrases: Vec<UserPhraseEntry>,
    /// 本地自学习短语列表。
    pub learned_phrases: Vec<LearnedPhraseEntry>,
    /// 瘦身版输入与推理统计数据快照。
    pub stats: StatsSnapshot,
    /// 最近一次系统诊断结果。
    pub diagnostics: DiagnosticReport,
    /// 后台守护进程版本号（离线时为空）。
    #[serde(default)]
    pub runtime_version: String,
    /// 守护进程版本与 Studio 版本是否失配（仅在线时有效）。
    #[serde(default)]
    pub version_mismatch: bool,
    /// 已观测与手动钉选的完整应用初始模式清单。
    #[serde(default)]
    pub observed_app_modes: Vec<AppModeEntrySummary>,
    /// 完整 27 键自定义双拼定义。
    #[serde(default)]
    pub custom_keymap: Option<CustomKeymapSummary>,
    /// 内置经典 OLEX 词库详情。
    #[serde(default)]
    pub lexicon_info: Option<LexiconInfoSummary>,
    /// 本地自学习 SQLite 库状态摘要。
    #[serde(default)]
    pub learning_status: Option<LearningStatusSummary>,
    /// 完整用户自定义短语列表（含 ID、权重、方案过滤、单条启停）。
    #[serde(default)]
    pub user_phrases_full: Vec<FullUserPhraseEntry>,
    /// 已安装 ORP 规则包的动态参数定义、生效值与熔断状态。
    #[serde(default)]
    pub orp_details: Vec<OrpPackDetail>,
    /// 更新中心扩展状态（在线模型/包目录、OpenPGP 验签、公告、历史版本、心跳预览）。
    #[serde(default)]
    pub updater_ext: UpdaterExtendedSummary,
    /// 最近一次统计脱敏导出文本（JSON 或 CSV）。
    #[serde(default)]
    pub last_export_content: Option<String>,
}

impl StudioSnapshot {
    /// 返回用于托盘与页头展示的当前模型标签。
    pub fn active_model_label(&self) -> &str {
        self.active_model_id
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or("未安装模型包")
    }
}
