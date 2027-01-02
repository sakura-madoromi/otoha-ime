//! Studio 纯 Rust 领域数据模型集合（零 GPUI 依赖）。
//!
//! 按业务域拆分为五个清晰子模块并统一重导出：
//! - `config`：运行时配置、应用模式、快捷工具与双拼方案模型；
//! - `catalog`：本地与在线模型、SAE 补丁、扩展包、公告与版本历史模型；
//! - `lexicon`：用户短语、内置词库与自学习状态模型；
//! - `stats`：打字与推理统计指标及系统诊断报告模型；
//! - `snapshot`：全量视图快照与更新中心核心状态快照。

pub mod catalog;
pub mod config;
pub mod lexicon;
pub mod snapshot;
pub mod stats;

pub use catalog::{
    AnnouncementSummary, AppReleaseHistoryItem, ExtensionPackKind, ExtensionPackSummary,
    ModelSummary, OnlineModelEntry, OnlinePackEntry, OrpPackDetail, OrpScriptHealth,
    OrpSettingSchema, SaePatchSummary, TelemetryPreviewSummary, UpdaterExtendedSummary,
};
pub use config::{
    AppModeEntrySummary, AppModeRule, CustomKeymapSummary, DEFAULT_PUNCT_AUTO_COMMIT_KEYS,
    ExtendedConfigSummary, FUZZY_PINYIN_PAIRS, KeyCapMeta, SchemeSummary, StudioConfigSummary,
    ToolsConfigSummary, scheme_display_name,
};
pub use lexicon::{
    FullUserPhraseEntry, LearnedPhraseEntry, LearningStatusSummary, LexiconInfoSummary,
    LexiconTab, UserPhraseEntry,
};
pub use snapshot::{StudioSnapshot, UpdateChannel, UpdaterProgress, UpdaterSnapshot};
pub use stats::{
    DailyTrendPoint, DiagnosticCheck, DiagnosticReport, DiagnosticSeverity, DistributionItem,
    StatsRange, StatsSnapshot,
};
