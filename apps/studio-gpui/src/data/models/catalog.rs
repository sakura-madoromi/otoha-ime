//! 模型包、SAE 补丁、扩展包目录、官方公告、版本历史与心跳预览模型。
//!
//! 对齐 `otoha-protocol` 的模型/扩展包与更新目录结构，纯 Rust 无 GPUI 依赖，
//! 供「推理引擎」「检查更新」及全局公告横幅消费。

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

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

/// 本地 SAE 微调补丁摘要。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaePatchSummary {
    /// 补丁唯一标识。
    pub id: String,
    /// 展示名称。
    pub name: String,
    /// 绑定的基础模型 ID。
    pub target_model_id: String,
    /// 当前是否处于激活挂载状态。
    pub active: bool,
    /// 磁盘占用说明（如 `"4.2 MiB"`）。
    pub size_label: String,
}

/// 扩展包类别（OLP 词库包 / ORP 规则包）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExtensionPackKind {
    /// 官方或本地词库包（OLP）。
    Lexicon,
    /// 规则与宏脚本包（ORP）。
    Rule,
}

/// OLP / ORP 扩展包摘要。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtensionPackSummary {
    /// 扩展包唯一标识。
    pub id: String,
    /// 展示名称。
    pub name: String,
    /// 类别（词库包或规则包）。
    pub kind: ExtensionPackKind,
    /// 版本号字符串。
    pub version: String,
    /// 是否已启用。
    pub enabled: bool,
    /// 包含词条或规则条目数。
    pub entry_count: u32,
    /// 叠加执行优先级序号（启用时有效，越小越优先）。
    #[serde(default)]
    pub order_index: Option<u32>,
    /// 简短描述。
    #[serde(default)]
    pub description: String,
    /// 词库角色（OLP 专用，如 `"domain"` / `"patch"`）。
    #[serde(default)]
    pub role: String,
    /// 包文件体积（字节）。
    #[serde(default)]
    pub size_bytes: u64,
    /// 完整性校验是否通过。
    #[serde(default)]
    pub valid: bool,
    /// 可选校验或加载错误描述。
    #[serde(default)]
    pub error: Option<String>,
    /// 是否存在已触发熔断的 ORP 脚本。
    #[serde(default)]
    pub has_tripped_script: bool,
}

/// 在线官方模型库条目（来自已验签 `CatalogPayload::models`）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OnlineModelEntry {
    /// 模型唯一标识符。
    pub model_id: String,
    /// 展示名称。
    pub display_name: String,
    /// 语义化版本号。
    pub version: String,
    /// 发布轨道（如 `"balanced"` / `"lite"` / `"accurate"`）。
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
}

/// ORP 规则包动态设置项定义。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OrpSettingSchema {
    /// 参数键名。
    pub key: String,
    /// 参数类型（`"bool"` / `"int"` / `"float"` / `"string"` / `"enum"`）。
    pub value_type: String,
    /// 默认值 JSON 字符串。
    pub default_json: String,
    /// 数值下限。
    pub min: Option<f64>,
    /// 数值上限。
    pub max: Option<f64>,
    /// 枚举可选项列表。
    pub options: Vec<String>,
    /// 展示标签。
    pub label: String,
    /// 说明文案。
    pub description: String,
}

/// ORP 规则包内单个脚本的健康与熔断状态。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrpScriptHealth {
    /// 脚本标识。
    pub script_id: String,
    /// 是否启用。
    pub enabled: bool,
    /// 是否已触发异常熔断。
    pub tripped: bool,
    /// 熔断原因说明。
    pub trip_reason: Option<String>,
}

/// 已安装 ORP 规则包的动态参数与健康度详情。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OrpPackDetail {
    /// 规则包唯一标识。
    pub rule_id: String,
    /// 参数模式定义表。
    pub settings: Vec<OrpSettingSchema>,
    /// 当前生效参数值映射（值为序列化 JSON 字符串，避免 `f64` Eq 冲突）。
    pub effective_settings: BTreeMap<String, String>,
    /// 各脚本运行健康与熔断状态。
    pub health: Vec<OrpScriptHealth>,
}

/// 官方签名公告条目摘要。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnnouncementSummary {
    /// 公告唯一标识。
    pub id: String,
    /// 级别（`"info"` / `"warn"` / `"critical"`）。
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
    /// 已验证目录签名体系（如 `"openpgp"`）。
    pub verified_sig_format: Option<String>,
    /// 已验证签名公钥 ID / 指纹后缀。
    pub verified_key_id: Option<String>,
    /// 已验证目录单调序列号。
    pub verified_catalog_seq: u64,
    /// 当前安装方式是否支持应用内自托管更新。
    pub can_auto_update_app: bool,
    /// 最近一次更新或校验错误信息。
    pub last_error: Option<String>,
    /// 当前匿名心跳 UUID（仅开启遥测时存在）。
    pub client_id: Option<String>,
    /// 上次发送心跳的 UTC 日期。
    pub last_telemetry_utc_day: Option<String>,
    /// 严格 6 字段匿名心跳载荷预览。
    pub telemetry_preview: Option<TelemetryPreviewSummary>,
    /// 当前未折叠且匹配本机的官方公告列表。
    pub active_announcements: Vec<AnnouncementSummary>,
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
