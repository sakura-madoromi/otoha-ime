//! 在线签名更新目录、官方公告、版本历史与心跳预览领域模型。
//!
//! 从 `data::models::catalog` 拆出以保持每个模块 ≤ 350 行，
//! 并通过 `catalog` 与 `models` 统一重导出。

use serde::{Deserialize, Serialize};

use super::catalog::ExtensionPackKind;

/// 在线官方模型库条目（来自已验签 `CatalogPayload::models`）。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct OnlineModelEntry {
    /// 模型唯一标识符。
    pub model_id: String,
    /// 展示名称。
    pub display_name: String,
    /// 语义化版本号。
    pub version: String,
    /// 发布轨道（如 `"flagship"` / `"lite"` / `"beta"`）。
    pub track: String,
    /// 是否为全局首选推荐模型。
    pub preferred: bool,
    /// 是否为当前轨道推荐模型。
    pub recommended_for_track: bool,
    /// 是否已退役归档。
    pub deprecated: bool,
    /// 替代模型 ID（退役时给出）。
    pub superseded_by: Option<String>,
    /// 与当前运行时版本是否兼容。
    pub compatible: bool,
    /// 不兼容原因描述。
    pub incompatibility_reason: Option<String>,
    /// 安装包字节体积。
    pub size_bytes: u64,
    /// 简短摘要。
    pub summary: String,
    /// 更新说明 Markdown。
    pub notes_md: String,
    /// 最低要求运行时版本号。
    pub min_runtime_version: String,
    /// 许可证标识。
    pub license: String,
    /// 模型能力需求清单。
    pub required_capabilities: Vec<String>,
}

/// 在线官方 OLP 词库包 / ORP 规则包目录条目。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OnlinePackEntry {
    /// 包唯一标识符（`lexicon_id` 或 `rule_id`）。
    pub id: String,
    /// 包类别（词库或规则）。
    pub kind: ExtensionPackKind,
    /// 展示名称。
    pub display_name: String,
    /// 版本号。
    pub version: String,
    /// 词库角色（如 `"domain"` / `"patch"`；规则包为空）。
    pub role: String,
    /// 是否已退役归档。
    pub deprecated: bool,
    /// 下载包体积（字节）。
    pub size_bytes: u64,
    /// 与当前运行时版本是否兼容。
    pub compatible: bool,
    /// 简介摘要。
    pub summary: String,
    /// 领域标签（OLP 词库包）。
    pub domain_tags: Vec<String>,
    /// 申请权限清单（ORP 规则包）。
    pub permissions: Vec<String>,
    /// 许可证标识。
    #[serde(default)]
    pub license: String,
    /// 最低要求运行时版本。
    #[serde(default)]
    pub min_runtime_version: String,
    /// 词条数（OLP 目录可选提供）。
    #[serde(default)]
    pub entry_count: Option<u64>,
    /// 替代包 ID（退役时提供）。
    #[serde(default)]
    pub superseded_by: Option<String>,
}

/// 官方签名公告条目摘要。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnnouncementSummary {
    /// 公告唯一标识。
    pub id: String,
    /// 级别（`"info"` / `"warning"` / `"critical"`）。
    pub level: String,
    /// 标题。
    pub title: String,
    /// 正文内容。
    pub body: String,
    /// 可选行动按钮文案。
    pub action_label: Option<String>,
    /// 可选安全外链 URL。
    pub action_url: Option<String>,
    /// 是否允许用户关闭/折叠。
    pub dismissible: bool,
}

/// 历史应用版本发布条目摘要。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppReleaseHistoryItem {
    /// 语义化版本号。
    pub version: String,
    /// 发布通道（`"stable"` / `"beta"`）。
    pub channel: String,
    /// 发布日期 ISO 字符串。
    pub published_at: String,
    /// 是否为当前推荐首选版本。
    pub preferred: bool,
    /// 是否已撤回。
    pub yanked: bool,
    /// 是否含安全修复。
    pub security_fix: bool,
    /// Markdown 更新日志正文。
    pub notes_md: String,
    /// 可选发行说明外链。
    pub release_page_url: Option<String>,
    /// 可选非自托管 Linux 升级提示或命令。
    pub linux_hint: Option<String>,
    /// 可选 Git 短/完整提交哈希。
    #[serde(default)]
    pub git_commit: Option<String>,
    /// 当前平台对应安装包体积（字节，若存在资产）。
    #[serde(default)]
    pub asset_size_bytes: Option<u64>,
}

/// 严格 6 字段匿名活跃心跳载荷预览（零网络副作用）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TelemetryPreviewSummary {
    /// 可重置随机 UUIDv4（关闭态为占位说明）。
    pub client_id: String,
    /// 操作系统标识。
    pub os: String,
    /// CPU 架构标识。
    pub arch: String,
    /// Studio 版本号。
    pub app_version: String,
    /// 当前活跃模型 ID（无模型时为 `"none"`）。
    pub model_id: String,
    /// 更新通道名称。
    pub channel: String,
}

/// 更新中心与在线目录扩展状态（挂在 `StudioSnapshot::updater_ext`）。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdaterExtendedSummary {
    /// 后台是否自动更新已安装的 OLP/ORP 扩展包。
    pub auto_update_packs: bool,
    /// 模型自动更新范围：`"preferred"`（跟随官方推荐）或 `"current_track"`（保持当前轨道）。
    pub model_update_scope: String,
    /// 检测到首选程序更新时是否后台预下载安装包。
    pub auto_download_app_update: bool,
    /// 已验证目录签名体系（如 `"openpgp"`）。
    pub verified_sig_format: Option<String>,
    /// 已验证签名公钥 ID / 指纹后缀。
    pub verified_key_id: Option<String>,
    /// 已验证目录单调序列号。
    pub verified_catalog_seq: u64,
    /// 当前安装方式是否支持应用内自托管更新。
    pub can_auto_update_app: bool,
    /// 是否检测到高于当前版本的可更新应用发布。
    pub app_update_available: bool,
    /// 是否已配置有效的更新目录端点。
    pub endpoint_configured: bool,
    /// 当前生效的更新目录基址。
    pub effective_endpoint: String,
    /// 当前是否正在联网检查目录。
    pub checking: bool,
    /// 当前后台忙碌任务描述（如有）。
    pub busy_task: Option<String>,
    /// 后台周期轮询器是否处于活跃运行状态。
    pub background_poller_active: bool,
    /// 后台轮询周期（秒）。
    pub poll_interval_secs: u64,
    /// 上一版本模型 ID（用于模型页回滚提示）。
    pub previous_model_id: Option<String>,
    /// 最近一次自动更新切换激活的模型 ID。
    pub last_auto_updated_model_id: Option<String>,
    /// 首选应用版本是否含安全修复。
    pub preferred_app_security_fix: bool,
    /// 首选应用版本更新日志摘要 Markdown。
    pub preferred_app_notes_md: String,
    /// 首选应用版本发布说明外链。
    pub preferred_app_release_page_url: Option<String>,
    /// 最近一次更新或校验错误信息。
    pub last_error: Option<String>,
    /// 当前匿名心跳 UUID（仅开启遥测时存在）。
    pub client_id: Option<String>,
    /// 上次发送心跳的 UTC 日期。
    pub last_telemetry_utc_day: Option<String>,
    /// 严格 6 字段匿名心跳载荷预览。
    pub telemetry_preview: Option<TelemetryPreviewSummary>,
    /// 当前未折叠且匹配本机的官方公告列表（供全局横幅消费）。
    pub active_announcements: Vec<AnnouncementSummary>,
    /// 全部匹配本机的官方公告列表（含已折叠公告，供更新页回看）。
    pub all_matching_announcements: Vec<AnnouncementSummary>,
    /// 目录中的全部历史版本与更新说明表。
    pub app_releases: Vec<AppReleaseHistoryItem>,
    /// 目录中的官方在线模型列表。
    pub online_models: Vec<OnlineModelEntry>,
    /// 目录中的官方在线 OLP 词库包列表。
    pub online_lexicons: Vec<OnlinePackEntry>,
    /// 目录中的官方在线 ORP 规则包列表。
    pub online_rules: Vec<OnlinePackEntry>,
    /// 非自托管 Linux 安装渠道推荐的升级命令或说明。
    pub non_self_hosted_upgrade_cmd: Option<String>,
}
