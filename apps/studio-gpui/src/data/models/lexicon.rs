//! 用户短语、内置经典词库与本地自学习状态领域模型。
//!
//! 对齐 `otoha-protocol::types::{UserPhrase, LearningStatus}` 及内置 `OLEX` 词库元信息，
//! 纯 Rust 无 GPUI 依赖，供词库与短语视图及 RPC 解析器使用。

use serde::{Deserialize, Serialize};

/// 词库页当前选中的子标签。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LexiconTab {
    /// 用户自定义短语表。
    #[default]
    UserPhrases,
    /// 本地自学习词条表。
    LearnedPhrases,
}

/// 单条用户自定义短语（简版摘要）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserPhraseEntry {
    /// 触发编码（如 `"otoha"`、`"addr"`）。
    pub code: String,
    /// 展开后的短语文本。
    pub text: String,
    /// 候选排序权重（越大越靠前）。
    pub weight: u32,
}

/// 完整用户自定义短语条目（镜像 `otoha_protocol::types::UserPhrase`）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FullUserPhraseEntry {
    /// 稳定短语 ID（新建可为空）。
    pub id: String,
    /// 触发编码。
    pub code: String,
    /// 展开正文。
    pub text: String,
    /// 候选置顶权重（越大越靠前）。
    pub weight: i32,
    /// 生效方案过滤（空或 `"all"` 表示全局生效）。
    pub scheme_filter: String,
    /// 是否启用该条短语。
    pub enabled: bool,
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

/// 内置经典 OLEX 词库详情摘要（镜像 `status.lexicon`）。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LexiconInfoSummary {
    /// 是否已加载常驻内存。
    pub loaded: bool,
    /// 词库文件路径描述。
    pub path: String,
    /// 字节体积。
    pub size_bytes: u64,
    /// SHA-256 前缀。
    pub sha256_prefix: String,
    /// 音节条目数。
    pub syllables: u64,
    /// 单字数。
    pub single_chars: u64,
    /// 2–4 字词组数。
    pub phrases_2_4: u64,
    /// 简繁映射条目数。
    pub s2t_entries: u64,
    /// Emoji 条目数。
    pub emoji_entries: u64,
}

/// 本地习惯学习库状态摘要（镜像 `otoha_protocol::types::LearningStatus`）。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LearningStatusSummary {
    /// 学习功能配置开关。
    pub learning_enabled: bool,
    /// 当前是否处于隐私无痕模式。
    pub privacy_mode: bool,
    /// SQLite 文件是否已创建。
    pub db_exists: bool,
    /// 数据库文件体积（字节）。
    pub db_bytes: u64,
    /// 学习词条总数。
    pub phrase_count: u64,
    /// 已毕业激活词条数。
    pub active_count: u64,
    /// 观察中词条数。
    pub observing_count: u64,
    /// 二元上下文统计条数。
    pub bigram_count: u64,
    /// 已遗忘墓碑数。
    pub tombstone_count: u64,
    /// 数据库磁盘路径。
    pub db_path: String,
}
