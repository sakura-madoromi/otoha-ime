//! Batch 2 扩展领域类型定义（模型/SAE/扩展包、更新中心、双拼方案、词库与瘦身统计）。
//!
//! 从 `state::types` 拆分以维持单文件体量 ≤ 350 行，所有类型均由 `state` 顶层重导出，
//! 保持纯 Rust 无 GPUI 依赖，便于无头测试与后续接入 `otoha-host` / `otoha-updater`。

use serde::{Deserialize, Serialize};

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

/// 单个双拼键帽的声母与韵母映射元数据。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyCapMeta {
    /// 按键字符（小写 `a`–`z` 或 `;`）。
    pub key: String,
    /// 对应的声母（空字符串表示无独立声母映射）。
    pub initial: String,
    /// 对应的韵母列表（如 `["iu"]`、`["ang"]`）。
    pub finals: Vec<String>,
}

/// 输入方案展示摘要（全拼或双拼）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SchemeSummary {
    /// 方案唯一标识。
    pub id: String,
    /// 中文展示名称。
    pub name: String,
    /// `"full_pinyin"` 或 `"double_pinyin"`。
    pub kind: String,
    /// 方案简明说明。
    pub description: String,
    /// 是否使用分号 `;` 参与韵母编码。
    pub uses_semicolon: bool,
    /// 零声母规则说明。
    pub zero_initial_hint: String,
    /// 双拼键帽映射表（全拼为空）。
    pub keymap: Vec<KeyCapMeta>,
}

/// 词库页当前选中的子标签。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LexiconTab {
    /// 用户自定义短语表。
    #[default]
    UserPhrases,
    /// 本地自学习词条表。
    LearnedPhrases,
}

/// 单条用户自定义短语。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserPhraseEntry {
    /// 触发编码（如 `"otoha"`、`"addr"`）。
    pub code: String,
    /// 展开后的短语文本。
    pub text: String,
    /// 候选排序权重（越大越靠前）。
    pub weight: u32,
}

/// 单条本地自学习词条。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LearnedPhraseEntry {
    /// 对应拼音串。
    pub pinyin: String,
    /// 学习到的词组文本。
    pub text: String,
    /// 累计显式上屏频次（映射自协议 `explicit_count`）。
    pub freq: u32,
    /// 最近使用日期描述（由协议 `updated_at` 格式化）。
    pub last_used: String,
    /// 毕业所需显式确认次数（映射自协议 `required_count`）。
    #[serde(default)]
    pub required_count: u32,
    /// 累计拒绝次数（映射自协议 `reject_count`）。
    #[serde(default)]
    pub reject_count: u32,
    /// 词条来源标识（映射自协议 `origin`）。
    #[serde(default)]
    pub origin: String,
    /// 当前生效阶段（`observing` / `active`，映射自协议 `stage`）。
    #[serde(default)]
    pub stage: String,
    /// 最近更新 Unix 时间戳（秒，映射自协议 `updated_at`）。
    #[serde(default)]
    pub updated_at: i64,
}

/// 统计视图时间窗选项。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum StatsRange {
    /// 今日统计。
    Today,
    /// 最近 7 天。
    #[default]
    Days7,
    /// 最近 30 天。
    Days30,
    /// 历史全部累计。
    All,
}

impl StatsRange {
    /// 返回分段控制器稳定键值。
    pub fn as_key(self) -> &'static str {
        match self {
            Self::Today => "today",
            Self::Days7 => "7d",
            Self::Days30 => "30d",
            Self::All => "all",
        }
    }

    /// 按键值解析时间窗。
    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "today" => Some(Self::Today),
            "7d" => Some(Self::Days7),
            "30d" => Some(Self::Days30),
            "all" => Some(Self::All),
            _ => None,
        }
    }
}

/// 每日输出字数趋势采样点。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DailyTrendPoint {
    /// 横轴日期或时段标签（如 `"12-27"`）。
    pub label: String,
    /// 对应上屏字数。
    pub chars: u64,
}

/// 分类占比分布项（模型使用分布 / 候选来源分布）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DistributionItem {
    /// 分类名称。
    pub label: String,
    /// 对应命中或上屏次数。
    pub count: u64,
    /// 归一化占比 `0.0..=1.0`。
    pub ratio: f32,
}

/// 瘦身版输入与推理统计快照（固定布局核心指标）。
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct StatsSnapshot {
    /// 当前聚合时间窗。
    pub range: StatsRange,
    /// 总上屏汉字/字符数。
    pub total_chars: u64,
    /// 总有效拼音击键数。
    pub total_keystrokes: u64,
    /// 平均击键效率（字/键）。
    pub chars_per_keystroke: f32,
    /// 第一候选项命中率（`0.0..=1.0`）。
    pub top1_hit_rate: f32,
    /// 平均神经推理延迟（毫秒）。
    pub avg_latency_ms: f32,
    /// 近 7–30 天上屏字数趋势序列。
    pub trend: Vec<DailyTrendPoint>,
    /// 各本地模型使用占比分布。
    pub model_distribution: Vec<DistributionItem>,
    /// 候选来源（神经整句 / 自定义短语 / 自学习 / 基础词库）分布。
    pub source_distribution: Vec<DistributionItem>,
    /// 平均输入速度（字符/分钟）。
    #[serde(default)]
    pub cpm: f32,
    /// P95 神经推理延迟（毫秒）。
    #[serde(default)]
    pub p95_latency_ms: f32,
    /// 统计当前是否因隐私模式或关闭 `stats_enabled` 而暂停。
    #[serde(default)]
    pub stats_paused: bool,
}
