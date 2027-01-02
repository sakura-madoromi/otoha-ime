//! 纯 Rust Studio 状态机与后端抽象契约（零 GPUI 依赖，支持无头单元测试）。
//!
//! 职责边界：
//! - `Route`：Studio 七个一级功能视图路由及序列化键；
//! - `StudioAction`：全部可由界面或托盘触发的显式变更指令（覆盖 7 大视图全量业务）；
//! - `StudioBackend`：解耦 `otoha-host` / `otoha-updater` 真实后端与测试桩 `MemoryBackend`；
//! - `StudioState`：维护路由、快照、界面偏好、局部 UI 状态与轻提示。

pub mod actions_ext;
#[cfg(test)]
mod memory_actions_ext;
#[cfg(test)]
pub mod memory_backend;
#[cfg(test)]
mod memory_fixtures;
pub mod prefs;
#[cfg(test)]
mod stage3_tests;
pub mod types;
pub mod types_catalog;
pub mod types_ext;
pub mod types_runtime;

use anyhow::Result;
use otoha_fluent::ToastTone;
use serde::{Deserialize, Serialize};

use crate::platform::TrayAction;
pub use actions_ext::{ExtendedConfigPatch, FluentUiPrefsPatch, StudioActionExt};
use prefs::StudioUiPrefs;
pub use types::{
    AppModeRule, DiagnosticCheck, DiagnosticReport, DiagnosticSeverity, ModelSummary,
    StudioConfigSummary, StudioSnapshot, scheme_display_name,
};
pub use types_catalog::{
    AnnouncementSummary, AppReleaseHistoryItem, OnlineModelEntry, OnlinePackEntry, OrpPackDetail,
    OrpScriptHealth, OrpSettingSchema, TelemetryPreviewSummary, UpdaterExtendedSummary,
};
pub use types_ext::{
    DailyTrendPoint, DistributionItem, ExtensionPackKind, ExtensionPackSummary, KeyCapMeta,
    LearnedPhraseEntry, LexiconTab, SaePatchSummary, SchemeSummary, StatsRange, StatsSnapshot,
    UpdateChannel, UpdaterProgress, UpdaterSnapshot, UserPhraseEntry,
};
pub use types_runtime::{
    AppModeEntrySummary, CustomKeymapSummary, DEFAULT_PUNCT_AUTO_COMMIT_KEYS,
    ExtendedConfigSummary, FUZZY_PINYIN_PAIRS, FullUserPhraseEntry, LearningStatusSummary,
    LexiconInfoSummary, ToolsConfigSummary,
};

/// Otoha Studio 一级功能视图路由。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Route {
    /// 推理引擎与本地模型包管理。
    Models,
    /// 输入方案与双拼键位视图。
    Schemes,
    /// 自定义词库与短语管理。
    Lexicon,
    /// 输入与推理数据统计。
    Stats,
    /// Magpie 风格全局偏好设置。
    #[default]
    Preferences,
    /// 软件与模型更新中心。
    Updates,
    /// 系统体检与后台守护进程诊断。
    Diagnostics,
}

impl Route {
    /// 返回稳定路由键名（用于命令行 `--tab`、单实例协议与侧栏 ID）。
    pub fn as_key(self) -> &'static str {
        match self {
            Self::Models => "models",
            Self::Schemes => "schemes",
            Self::Lexicon => "lexicon",
            Self::Stats => "stats",
            Self::Preferences => "preferences",
            Self::Updates => "updates",
            Self::Diagnostics => "diagnostics",
        }
    }

    /// 按路由键名解析 `Route`。
    pub fn from_key(key: &str) -> Option<Self> {
        match key.trim() {
            "models" => Some(Self::Models),
            "schemes" => Some(Self::Schemes),
            "lexicon" => Some(Self::Lexicon),
            "stats" => Some(Self::Stats),
            "preferences" => Some(Self::Preferences),
            "updates" => Some(Self::Updates),
            "diagnostics" => Some(Self::Diagnostics),
            _ => None,
        }
    }
}

/// 由界面控件或托盘动作派发给 `StudioState` 的强类型业务意图。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StudioAction {
    /// 刷新全量状态快照与诊断项。
    Refresh,
    /// 更新神经推理总开关。
    SetEnabled(bool),
    /// 更新未完音节续写预览开关。
    SetPartialCompletion(bool),
    /// 更新繁体中文输出开关。
    SetTraditional(bool),
    /// 更新全局隐私无痕（ZDR）开关。
    SetPrivacyMode(bool),
    /// 更新密码框自动无痕策略开关。
    SetAutoPrivacyOnPassword(bool),
    /// 调整每页候选词数量（自动夹紧至 `3..=9`）。
    SetCandidatePageSize(u8),
    /// 调整神经解码束宽（自动夹紧至 `2..=8`）。
    SetBeamWidth(u8),
    /// 热切换输入方案。
    SetInputScheme(String),
    /// 保存自定义双拼三声母映射键（`sh`/`ch`/`zh`）。
    SaveCustomKeymap {
        /// `sh` 声母键（单字符小写 ASCII）。
        sh_key: String,
        /// `ch` 声母键（单字符小写 ASCII）。
        ch_key: String,
        /// `zh` 声母键（单字符小写 ASCII）。
        zh_key: String,
    },
    /// 切换本地模型包。
    SwitchModel(String),
    /// 从本地路径导入 OMP 模型 / SAE 补丁 / OLP / ORP 包。
    ImportLocalAsset(String),
    /// 激活指定 SAE 微调补丁。
    ActivateSaePatch(String),
    /// 停用指定 SAE 微调补丁。
    DeactivateSaePatch(String),
    /// 删除指定 SAE 微调补丁。
    RemoveSaePatch(String),
    /// 启停指定 OLP 词库包或 ORP 规则包。
    TogglePack {
        /// 扩展包唯一标识。
        id: String,
        /// 目标启用状态。
        enabled: bool,
    },
    /// 提交首次联网更新与匿名心跳隐私同意决策。
    SubmitUpdateConsent {
        /// 是否允许联网检查更新。
        allow_updates: bool,
        /// 是否允许每日一次匿名可重置心跳。
        allow_telemetry: bool,
    },
    /// 立即向更新目录发起一次签名检查。
    CheckUpdatesNow,
    /// 修改更新偏好（发布通道、自动追新、匿名心跳、自定义镜像基址）。
    UpdateUpdaterSettings {
        /// 目标发布通道。
        channel: UpdateChannel,
        /// 是否自动追新首选模型。
        auto_update_model: bool,
        /// 是否允许匿名心跳。
        telemetry_enabled: bool,
        /// 可选自定义镜像基址（`None` 恢复官方默认）。
        custom_endpoint: Option<String>,
    },
    /// 下载并热切换到推荐最新模型包。
    DownloadLatestModel,
    /// 回滚至上一槽位模型包。
    RollbackModel,
    /// 解除模型手动钉选以恢复自动追新。
    UnpinModel,
    /// 下载并校验应用更新包至本地暂存槽。
    DownloadAppUpdate,
    /// 应用已通过签名校验的暂存应用更新包。
    ApplyStagedAppUpdate,
    /// 新增一条用户自定义短语。
    AddUserPhrase {
        /// 触发编码。
        code: String,
        /// 展开文本。
        text: String,
    },
    /// 删除指定用户自定义短语。
    RemoveUserPhrase {
        /// 触发编码。
        code: String,
        /// 展开文本。
        text: String,
    },
    /// 遗忘指定自学习词条。
    ForgetLearnedPhrase(String),
    /// 清空全部本地自学习词条。
    ClearLearnedPhrases,
    /// 切换统计时间窗并重新聚合指标。
    SetStatsRange(StatsRange),
    /// 重置本地输入与推理统计数据。
    ResetStats,
    /// 新增或覆盖一条应用模式规则。
    UpsertAppMode(AppModeRule),
    /// 删除指定应用模式规则。
    RemoveAppMode(String),
    /// 重启后台 `otoha-runtime` 守护进程。
    RestartRuntime,
    /// Stage 3 扩展业务指令（完整偏好、方案、矩阵、模型/扩展包、词库、更新与导出）。
    Ext(Box<StudioActionExt>),
}

/// 顶部或底部轻提示横幅状态。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StudioToast {
    /// 提示正文。
    pub message: String,
    /// 语义色板级别。
    pub tone: ToastTone,
}

/// Studio 后端服务契约，隔离真实控制面（`otoha-host` + `otoha-updater`）与内存测试桩。
pub trait StudioBackend: Send + Sync {
    /// 拉取最新全量状态快照（含守护进程状态、模型、方案、词库、统计、更新与诊断）。
    fn fetch_snapshot(&self) -> Result<StudioSnapshot>;
    /// 执行单项业务变更动作，并返回刷新后的快照。
    fn apply_action(&self, action: &StudioAction) -> Result<StudioSnapshot>;
    /// 请求平台服务宿主重启后台 `otoha-runtime` 守护进程，并返回重启后的状态快照。
    fn restart_runtime(&self) -> Result<StudioSnapshot>;
}

/// Studio 主状态容器，封装路由、快照、界面偏好、局部视图交互态与提示消息。
pub struct StudioState {
    /// 当前激活的一级视图路由。
    pub route: Route,
    /// 最新后端状态快照。
    pub snapshot: StudioSnapshot,
    /// 本地界面私有偏好。
    pub prefs: StudioUiPrefs,
    /// 当前展示的轻提示横幅。
    pub toast: Option<StudioToast>,
    /// 诊断页「已通过检查项」折叠区是否展开。
    pub diagnostics_passed_expanded: bool,
    /// 双拼键位图当前点选查看的键帽字符（如 `"u"`、`"v"`）。
    pub selected_keycap: Option<String>,
    /// 词库与短语页当前子标签。
    pub lexicon_tab: LexiconTab,
    /// 词库页当前搜索过滤关键词。
    pub lexicon_filter: String,
    /// 词库页「清空全部自学习词条」二次确认态。
    pub confirm_clear_learned: bool,
    /// 统计页「重置统计」二次确认态。
    pub confirm_reset_stats: bool,
}

impl StudioState {
    /// 以初始偏好与后端快照构造状态容器。
    pub fn load(backend: &dyn StudioBackend, prefs: StudioUiPrefs) -> Self {
        let (snapshot, toast) = match backend.fetch_snapshot() {
            Ok(snap) => (snap, None),
            Err(err) => (
                StudioSnapshot::default(),
                Some(StudioToast {
                    message: format!("无法连接 OtohaRuntime：{err}"),
                    tone: ToastTone::Warning,
                }),
            ),
        };
        Self {
            route: Route::Preferences,
            snapshot,
            prefs,
            toast,
            diagnostics_passed_expanded: false,
            selected_keycap: Some("u".to_owned()),
            lexicon_tab: LexiconTab::UserPhrases,
            lexicon_filter: String::new(),
            confirm_clear_learned: false,
            confirm_reset_stats: false,
        }
    }

    /// 切换当前一级视图路由，并重置跨页临时确认态。
    pub fn navigate(&mut self, route: Route) {
        self.route = route;
        self.confirm_clear_learned = false;
        self.confirm_reset_stats = false;
    }

    /// 切换左侧导航栏折叠态。
    pub fn toggle_sidebar(&mut self) {
        self.prefs.sidebar_collapsed = !self.prefs.sidebar_collapsed;
    }

    /// 执行后端业务动作并同步更新本地快照与轻提示。
    pub fn dispatch(&mut self, backend: &dyn StudioBackend, action: StudioAction) {
        if let StudioAction::Ext(ref ext) = action
            && let StudioActionExt::UpdateFluentUiPrefs(patch) = ext.as_ref()
        {
            patch.apply_to(&mut self.prefs);
            self.toast = Some(StudioToast { message: "流畅候选框偏好已更新".into(), tone: ToastTone::Info });
            return;
        }
        let result = match &action {
            StudioAction::Refresh => backend.fetch_snapshot(),
            StudioAction::RestartRuntime => backend.restart_runtime(),
            other => backend.apply_action(other),
        };
        match result {
            Ok(next) => {
                self.snapshot = next;
                self.confirm_clear_learned = false;
                self.confirm_reset_stats = false;
                if let Some((msg, tone)) = success_toast_for(&action) {
                    self.toast = Some(StudioToast { message: msg.to_owned(), tone });
                }
            }
            Err(err) => {
                self.toast = Some(StudioToast { message: format!("操作失败：{err}"), tone: ToastTone::Error });
            }
        }
    }

    /// 将系统托盘快捷动作映射为标准 `StudioAction` 并立即派发。
    pub fn dispatch_tray(&mut self, backend: &dyn StudioBackend, tray_action: TrayAction) {
        let cfg = &self.snapshot.config;
        let action = match tray_action {
            TrayAction::TogglePrivacy => StudioAction::SetPrivacyMode(!cfg.privacy_mode),
            TrayAction::ToggleEnabled => StudioAction::SetEnabled(!cfg.enabled),
            TrayAction::TogglePartialCompletion => StudioAction::SetPartialCompletion(!cfg.partial_completion_enabled),
            TrayAction::ToggleTraditional => StudioAction::SetTraditional(!cfg.traditional_chinese),
            TrayAction::SwitchScheme(id) => StudioAction::SetInputScheme(id),
            TrayAction::SwitchModel(id) => StudioAction::SwitchModel(id),
            TrayAction::RestartRuntime => StudioAction::RestartRuntime,
        };
        self.dispatch(backend, action);
    }
}

fn success_toast_for(action: &StudioAction) -> Option<(&'static str, ToastTone)> {
    match action {
        StudioAction::RestartRuntime => Some(("后台推理守护进程已重启并重新连接", ToastTone::Signal)),
        StudioAction::ImportLocalAsset(_) => Some(("本地资源包已导入并完成校验", ToastTone::Signal)),
        StudioAction::CheckUpdatesNow => Some(("已完成签名更新目录检查", ToastTone::Info)),
        StudioAction::DownloadAppUpdate => Some(("应用更新包已下载并校验就绪", ToastTone::Signal)),
        StudioAction::ApplyStagedAppUpdate => Some(("已提交暂存更新包，请按提示重启应用", ToastTone::Signal)),
        StudioAction::DownloadLatestModel => Some(("最新推荐模型已下载并切换激活", ToastTone::Signal)),
        StudioAction::RollbackModel => Some(("已回滚至上一版本本地模型槽位", ToastTone::Info)),
        StudioAction::ClearLearnedPhrases => Some(("已清空全部本地自学习词条", ToastTone::Info)),
        StudioAction::ResetStats => Some(("本地统计数据已重置", ToastTone::Info)),
        _ => None,
    }
}
