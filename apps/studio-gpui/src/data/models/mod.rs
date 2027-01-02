//! Studio 纯 Rust 领域数据模型集合（零 GPUI 依赖）。
//!
//! 按业务域拆分为清晰子模块并统一重导出：
//! - `config` / `keymap`：运行时配置、应用模式、快捷工具与双拼方案模型；
//! - `catalog`：本地与在线模型、SAE 补丁、扩展包、公告与版本历史模型；
//! - `lexicon`：用户短语、TSV 导出校验、内置词库与自学习状态模型；
//! - `stats` / `dashboard_layout`：完整 38 指标统计报表、12 模块仪表板布局与系统诊断报告；
//! - `trace`：OpenPGP 加密输入诊断语料采集模型与校验辅助；
//! - `snapshot`：全量视图快照、实时下载进度与更新中心核心状态快照。

pub mod catalog;
pub mod config;
pub mod dashboard_layout;
pub mod diagnostics;
pub mod keymap;
pub mod lexicon;
pub mod snapshot;
pub mod stats;
pub mod trace;
pub mod updater_models;

pub use catalog::{
    AnnouncementSummary, AppReleaseHistoryItem, ExtensionPackKind, ExtensionPackSummary,
    ModelSummary, OnlineModelEntry, OnlinePackEntry, OrpPackDetail, OrpScriptHealth,
    OrpSettingSchema, SaePatchSummary, TelemetryPreviewSummary, UpdaterExtendedSummary,
    format_byte_size,
};
pub use config::{
    AppModeEntrySummary, AppModeRule, CustomKeymapSummary, DEFAULT_PUNCT_AUTO_COMMIT_KEYS,
    ExtendedConfigSummary, FUZZY_PINYIN_PAIRS, KeyCapMeta, SchemeSummary, StudioConfigSummary,
    ToolsConfigSummary, import_keymap_template, mirror_ve_to_ue, normalize_double_pinyin_final,
    scheme_display_name,
};
pub use dashboard_layout::{
    DashboardPresetId, WIDGET_CATALOG, WidgetLayoutItem, WidgetMeta, build_dashboard_preset,
    cycle_widget_span, detect_dashboard_preset, move_widget, normalize_layout, set_widget_enabled,
    set_widget_span, toggle_widget, widget_meta,
};
pub use lexicon::{
    FullUserPhraseEntry, LearnedPhraseEntry, LearningStatusSummary, LexiconInfoSummary,
    LexiconTab, UserPhraseEntry, escape_backup_text, format_user_phrases_tsv,
    learned_origin_label, validate_user_phrase,
};
pub use snapshot::{
    LiveProgress, StudioSnapshot, UpdateChannel, UpdaterProgress, UpdaterSnapshot,
};
pub use stats::{
    DailyPoint, DailyTrendPoint, DiagnosticCheck, DiagnosticReport, DiagnosticSeverity,
    DistributionItem, HourlyPoint, LEGACY_SCHEME_LABELS, ModelStatsRow, SchemeStatsRow,
    SourceBreakdown, StatsOverview, StatsRange, StatsReport, StatsSnapshot,
    format_stats_scheme_label,
};
pub use trace::{
    MAX_TRACE_BLOCKED_KEYWORDS, MAX_TRACE_KEYWORD_UTF8_BYTES, MAX_TRACE_PUBLIC_KEY_BYTES,
    TRACE_CONSENT_MANIFEST_VERSION, TraceCaptureConfig, TraceCaptureConfigPatch, TraceKeyInfo,
    TraceStatus, contains_pgp_private_key_block, format_fingerprint_grouped,
    gpg_batch_decrypt_command, mask_keyword, validate_blocked_keywords, validate_public_key_bytes,
};
