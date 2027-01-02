//! 纯 Rust 数据层：领域模型、动作契约、状态机、偏好持久化、分享卡片、守护进程 RPC 与更新器。
//!
//! 本模块支持完全无头单元测试与跨平台控制面复用：
//! - `models`：配置、双拼模板、在线目录、词库短语、完整 38 指标统计、仪表板布局、Trace 采集与全量快照；
//! - `actions`：`StudioAction` 及扩展业务指令；
//! - `prefs`：`studio_ui.json` 原子持久化（含 `dashboard_layout` 归一化）；
//! - `share_card`：纯 Rust SVG 分享卡片、`resvg` 2× PNG 光栅化与安全落盘；
//! - `rpc` / `updater`：对接本机 `otoha-host` 与 `otoha-updater` 的真实控制面后端；
//! - `testing`（仅 `#[cfg(test)]`）：`MemoryBackend` 测试桩、夹具与全覆盖单测。

pub mod actions;
pub mod models;
pub mod prefs;
pub mod rpc;
pub mod share_card;
#[cfg(test)]
pub mod testing;
pub mod updater;

use anyhow::Result;
use otoha_fluent_widgets::widgets::ToastTone;
use serde::{Deserialize, Serialize};

use crate::platform::TrayAction;

pub use actions::{
    ExtendedConfigPatch, FluentUiPrefsPatch, StudioAction, StudioActionExt, success_toast_for,
};
pub use models::{
    AnnouncementSummary, AppModeEntrySummary, AppModeRule, AppReleaseHistoryItem,
    CustomKeymapSummary, DEFAULT_PUNCT_AUTO_COMMIT_KEYS, DailyPoint, DailyTrendPoint,
    DashboardPresetId, DiagnosticCheck, DiagnosticReport, DiagnosticSeverity, DistributionItem,
    ExtendedConfigSummary, ExtensionPackKind, ExtensionPackSummary, FUZZY_PINYIN_PAIRS,
    FullUserPhraseEntry, HourlyPoint, KeyCapMeta, LEGACY_SCHEME_LABELS, LearnedPhraseEntry,
    LearningStatusSummary, LexiconInfoSummary, LexiconTab, LiveProgress,
    MAX_TRACE_BLOCKED_KEYWORDS, MAX_TRACE_KEYWORD_UTF8_BYTES, MAX_TRACE_PUBLIC_KEY_BYTES,
    ModelStatsRow, ModelSummary, OnlineModelEntry, OnlinePackEntry, OrpPackDetail,
    OrpScriptHealth, OrpSettingSchema, SaePatchSummary, SchemeStatsRow, SchemeSummary,
    SourceBreakdown, StatsOverview, StatsRange, StatsReport, StatsSnapshot, StudioConfigSummary,
    StudioSnapshot, TRACE_CONSENT_MANIFEST_VERSION, TelemetryPreviewSummary, ToolsConfigSummary,
    TraceCaptureConfig, TraceCaptureConfigPatch, TraceKeyInfo, TraceStatus, UpdateChannel,
    UpdaterExtendedSummary, UpdaterProgress, UpdaterSnapshot, UserPhraseEntry, WIDGET_CATALOG,
    WidgetLayoutItem, WidgetMeta, build_dashboard_preset, contains_pgp_private_key_block,
    cycle_widget_span, detect_dashboard_preset, escape_backup_text, format_byte_size,
    format_fingerprint_grouped, format_stats_scheme_label, format_user_phrases_tsv,
    gpg_batch_decrypt_command, import_keymap_template, learned_origin_label, mask_keyword,
    mirror_ve_to_ue, move_widget, normalize_double_pinyin_final, normalize_layout,
    scheme_display_name, set_widget_enabled, set_widget_span, toggle_widget,
    validate_blocked_keywords, validate_public_key_bytes, validate_user_phrase, widget_meta,
};
pub use prefs::{PersistedThemeMode, StudioUiPrefs};
pub use rpc::LinuxRuntimeBackend;
pub use share_card::{
    CARD_LANDSCAPE, CARD_PORTRAIT, MAX_SHARE_CARD_BYTES, PNG_MAGIC, ShareCardAspect,
    ShareCardDimensions, ShareCardOptions, ShareCardTheme, build_share_card_svg,
    format_readable_model_name, rasterize_share_card_png, sanitize_signature, share_card_filename,
    validate_share_card_payload, write_unique_share_card,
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
    /// 输入与推理数据统计（仪表板）。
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

    /// 按路由键名解析 `Route`（同时兼容 `"dashboard"` 与 `"stats"`）。
    pub fn from_key(key: &str) -> Option<Self> {
        match key.trim() {
            "models" => Some(Self::Models),
            "schemes" => Some(Self::Schemes),
            "lexicon" => Some(Self::Lexicon),
            "stats" | "dashboard" => Some(Self::Stats),
            "preferences" => Some(Self::Preferences),
            "updates" => Some(Self::Updates),
            "diagnostics" => Some(Self::Diagnostics),
            _ => None,
        }
    }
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
    /// 拉取最新全量状态快照（含守护进程状态、模型、方案、词库、统计、Trace、更新与诊断）。
    fn fetch_snapshot(&self) -> Result<StudioSnapshot>;
    /// 执行单项业务变更动作，并返回刷新后的快照。
    fn apply_action(&self, action: &StudioAction) -> Result<StudioSnapshot>;
    /// 请求平台服务宿主重启后台 `otoha-runtime` 守护进程，并返回重启后的状态快照。
    fn restart_runtime(&self) -> Result<StudioSnapshot>;
    /// 非阻塞读取当前进行中的下载/导入实时进度（用于异步任务期间 UI 实时渲染进度条）。
    fn live_progress(&self) -> Option<LiveProgress> {
        None
    }
}

/// Studio 主状态容器，封装路由、快照、竞态代次、界面偏好、局部视图交互态与提示消息。
pub struct StudioState {
    /// 当前激活的一级视图路由。
    pub route: Route,
    /// 最新后端状态快照。
    pub snapshot: StudioSnapshot,
    /// 写操作单调递增代次（防后台 8s 轮询的旧快照覆盖最新写操作结果）。
    pub snapshot_epoch: u64,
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
            snapshot_epoch: 0,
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

    /// 在异步 8 秒轮询返回后应用快照：仅当 `snapshot_epoch` 仍与发起时一致时覆盖，避免竞态回退。
    pub fn apply_polled_snapshot(&mut self, expected_epoch: u64, next: StudioSnapshot) -> bool {
        if self.snapshot_epoch != expected_epoch {
            return false;
        }
        self.snapshot = next;
        true
    }

    /// 递增写操作代次并返回最新代次（供异步控制器在启动写任务前调用）。
    pub fn bump_snapshot_epoch(&mut self) -> u64 {
        self.snapshot_epoch = self.snapshot_epoch.wrapping_add(1);
        self.snapshot_epoch
    }

    /// 执行后端业务动作并同步更新本地快照、写代次与轻提示。
    pub fn dispatch(&mut self, backend: &dyn StudioBackend, action: StudioAction) {
        if let StudioAction::Ext(ref ext) = action
            && let StudioActionExt::UpdateFluentUiPrefs(patch) = ext.as_ref()
        {
            patch.apply_to(&mut self.prefs);
            self.toast = Some(StudioToast {
                message: "流畅候选框偏好已更新".into(),
                tone: ToastTone::Info,
            });
            return;
        }
        if !matches!(action, StudioAction::Refresh) {
            self.bump_snapshot_epoch();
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
                self.toast = Some(StudioToast {
                    message: format!("操作失败：{err}"),
                    tone: ToastTone::Error,
                });
            }
        }
    }

    /// 将系统托盘快捷动作映射为标准 `StudioAction` 并立即派发。
    pub fn dispatch_tray(&mut self, backend: &dyn StudioBackend, tray_action: TrayAction) {
        let cfg = &self.snapshot.config;
        let action = match tray_action {
            TrayAction::TogglePrivacy => StudioAction::SetPrivacyMode(!cfg.privacy_mode),
            TrayAction::ToggleEnabled => StudioAction::SetEnabled(!cfg.enabled),
            TrayAction::TogglePartialCompletion => {
                StudioAction::SetPartialCompletion(!cfg.partial_completion_enabled)
            }
            TrayAction::ToggleTraditional => {
                StudioAction::SetTraditional(!cfg.traditional_chinese)
            }
            TrayAction::SwitchScheme(id) => StudioAction::SetInputScheme(id),
            TrayAction::SwitchModel(id) => StudioAction::SwitchModel(id),
            TrayAction::RestartRuntime => StudioAction::RestartRuntime,
        };
        self.dispatch(backend, action);
    }
}
