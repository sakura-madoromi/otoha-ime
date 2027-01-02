//! 本地模型包、SAE 补丁、扩展包与 ORP 动态参数模型（并重导出在线目录模型）。
//!
//! 完整对齐 `otoha-protocol` 与 `otoha-inference` 的全部 17 项 `ModelInfo` 字段、
//! `InstalledSaePatch`、`InstalledLexiconPack` 与 `InstalledRulePack`。

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub use super::updater_models::{
    AnnouncementSummary, AppReleaseHistoryItem, OnlineModelEntry, OnlinePackEntry,
    TelemetryPreviewSummary, UpdaterExtendedSummary,
};

/// 自适应字节体积格式化（`B` / `KiB` / `MiB` / `GiB`），避免小补丁显示 `0.0 MiB`。
pub fn format_byte_size(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = 1024.0 * 1024.0;
    const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
    let b = bytes as f64;
    if bytes < 1024 {
        format!("{bytes} B")
    } else if b < MIB {
        format!("{:.1} KiB", b / KIB)
    } else if b < GIB {
        format!("{:.1} MiB", b / MIB)
    } else {
        format!("{:.2} GiB", b / GIB)
    }
}

/// 本地已安装模型包摘要（完整覆盖 `ModelInfo` 全部 17 项协议字段）。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModelSummary {
    /// 模型唯一标识符。
    pub id: String,
    /// 是否为当前激活模型。
    pub active: bool,
    /// 校验和与文件完整性是否通过。
    pub valid: bool,
    /// 与当前推理引擎版本是否兼容。
    pub compatible: bool,
    /// 模型展示名称。
    pub display_name: String,
    /// 本地模型包目录路径。
    pub path: String,
    /// OMP 规范版本（如 `"2.0"` / `"2.1"`）。
    pub spec_version: String,
    /// 二进制格式主版本号（`1` 或 `2`）。
    pub format_version: u32,
    /// 模型包总字节体积。
    pub size_bytes: u64,
    /// 权重检查点 SHA-256 哈希。
    pub checkpoint_sha256: String,
    /// 与当前运行时不兼容的原因详情。
    pub incompatibility_reason: Option<String>,
    /// 模型声明的运行时能力需求清单（如 `"dag_v2_1"` / `"auto_punct_v1"`）。
    pub required_capabilities: Vec<String>,
    /// 模型来源标识（`"user"` 或 `"bundled"`）。
    pub source: String,
    /// 是否位于安装包只读目录。
    pub read_only: bool,
    /// 最低要求运行时版本号。
    pub min_runtime_version: String,
    /// 模型许可证标识。
    pub license: String,
    /// 内嵌基础词库 SHA-256 前缀。
    pub lexicon_sha256_prefix: String,
    /// 模型训练检查点步数。
    pub step: u64,
}

impl ModelSummary {
    /// 返回用于界面展示的友好名称（缺失时回落 `id`）。
    pub fn title(&self) -> &str {
        if self.display_name.trim().is_empty() {
            &self.id
        } else {
            &self.display_name
        }
    }

    /// 判断模型是否声明支持 V2.1 DAG 联合解码。
    pub fn supports_dag(&self) -> bool {
        self.required_capabilities
            .iter()
            .any(|c| c.contains("dag"))
    }

    /// 判断模型是否来自随安装包内置只读目录。
    pub fn is_bundled(&self) -> bool {
        self.read_only || self.source == "bundled"
    }
}

/// 本地 SAE 微调补丁摘要（对齐 `InstalledSaePatch` 全量字段）。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SaePatchSummary {
    /// 补丁唯一标识。
    pub id: String,
    /// 展示名称。
    pub name: String,
    /// 绑定的基础模型 ID。
    pub target_model_id: String,
    /// 当前是否处于激活挂载状态。
    pub active: bool,
    /// 自适应格式化后的磁盘占用说明（如 `"48.2 KiB"` / `"4.2 MiB"`）。
    pub size_label: String,
    /// 补丁来源：`"external"`（用户目录）或 `"embedded"`（模型内嵌，不可删除）。
    pub source: String,
    /// 挂载位点列表。
    pub sites: Vec<String>,
    /// 稀疏特征总数。
    pub total_features: usize,
    /// 绑定的基础模型权重 SHA-256 哈希。
    pub checkpoint_sha256: String,
    /// 补丁文件字节体积。
    pub size_bytes: u64,
    /// 可选原始编辑配置 JSON。
    pub edits_json: Option<String>,
    /// 可选导入时间戳字符串。
    pub imported_at: Option<String>,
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
    /// 包含词条数或脚本数（兼容旧字段）。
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
    /// 作者署名。
    #[serde(default)]
    pub author: String,
    /// 许可证标识。
    #[serde(default)]
    pub license: String,
    /// 最低要求运行时版本号。
    #[serde(default)]
    pub min_runtime_version: String,
    /// 领域标签（OLP 词库包）。
    #[serde(default)]
    pub domain_tags: Vec<String>,
    /// 申请权限清单（ORP 规则包）。
    #[serde(default)]
    pub permissions: Vec<String>,
    /// 本地安装目录路径。
    #[serde(default)]
    pub path: String,
    /// 脚本数量（ORP 专用）。
    #[serde(default)]
    pub script_count: u32,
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
