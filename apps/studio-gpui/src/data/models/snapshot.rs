//! 全量视图快照（`StudioSnapshot`）与更新中心核心状态快照（`UpdaterSnapshot`）。
//!
//! 作为后端 `StudioBackend::fetch_snapshot` 产出的唯一只读状态根对象，
//! 聚合守护进程在线态、配置、模型/扩展包、词库、统计、更新中心与系统诊断。

use serde::{Deserialize, Serialize};

use super::catalog::{
    ExtensionPackSummary, ModelSummary, OrpPackDetail, SaePatchSummary, UpdaterExtendedSummary,
};
use super::config::{
    AppModeEntrySummary, CustomKeymapSummary, SchemeSummary, StudioConfigSummary,
};
use super::lexicon::{
    FullUserPhraseEntry, LearnedPhraseEntry, LearningStatusSummary, LexiconInfoSummary,
    UserPhraseEntry,
};
use super::stats::{DiagnosticReport, StatsSnapshot};

/// 在线更新发布通道。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum UpdateChannel {
    /// 稳定版发布通道。
    #[default]
    Stable,
    /// 测试版预览通道。
    Beta,
}

impl UpdateChannel {
    /// 返回通道序列化键值。
    pub fn as_key(self) -> &'static str {
        match self {
            Self::Stable => "stable",
            Self::Beta => "beta",
        }
    }
}

/// 下载或安装阶段实时进度状态。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UpdaterProgress {
    /// 阶段描述（如 `"下载应用更新包"`）。
    pub stage: String,
    /// 归一化进度 `0.0..=1.0`。
    pub ratio: f32,
    /// 附加明细（如 `"18.4 / 29.0 MiB"`）。
    pub detail: String,
}

/// 更新中心状态快照（严格遵循先授权后联网的隐私门控）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UpdaterSnapshot {
    /// 当前运行版本。
    pub current_version: String,
    /// 用户是否已完成首次联网授权决策（为 `false` 前不发起网络请求）。
    pub consent_decided: bool,
    /// 是否允许检查并拉取签名更新目录。
    pub update_check_enabled: bool,
    /// 是否允许每日至多一次匿名可重置 UUID 心跳。
    pub telemetry_enabled: bool,
    /// 检测到兼容首选模型更新时是否自动追新。
    pub auto_update_model: bool,
    /// 当前订阅通道（`Stable` / `Beta`）。
    pub channel: UpdateChannel,
    /// 可选自定义镜像基址（空表示官方默认）。
    pub custom_endpoint: Option<String>,
    /// 用户手动切换模型后记录的钉选 ID（防止自动覆盖）。
    pub pinned_model_id: Option<String>,
    /// 目录中检测到的最新应用版本。
    pub latest_app_version: Option<String>,
    /// 已下载并通过签名校验、等待应用的暂存版本号。
    pub staged_app_version: Option<String>,
    /// 目录中推荐的最新模型包 ID。
    pub latest_model_id: Option<String>,
    /// 是否存在上一版本模型槽位可供回滚。
    pub can_rollback_model: bool,
    /// 上次检查时间描述。
    pub last_checked_at: Option<String>,
    /// 进行中的下载或校验进度。
    pub progress: Option<UpdaterProgress>,
}

impl Default for UpdaterSnapshot {
    fn default() -> Self {
        Self {
            current_version: "0.5.0".to_owned(),
            consent_decided: false,
            update_check_enabled: false,
            telemetry_enabled: false,
            auto_update_model: true,
            channel: UpdateChannel::Stable,
            custom_endpoint: None,
            pinned_model_id: None,
            latest_app_version: None,
            staged_app_version: None,
            latest_model_id: None,
            can_rollback_model: false,
            last_checked_at: None,
            progress: None,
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
