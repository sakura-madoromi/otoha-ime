//! 用户短语、内置经典词库与本地自学习状态领域模型。
//!
//! 对齐 `otoha-protocol::types::{UserPhrase, LearningStatus}` 及内置 `OLEX` 词库元信息，
//! 并提供 TSV 备份正确列序（`text\tcode\tweight`）转义、短语校验与自学习来源中文映射。

use anyhow::{Result, bail};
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
    /// 最近使用日期描述（`YYYY-MM-DD`，由协议 `updated_at` 格式化）。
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
    /// 简码索引（映射自协议 `abbr_key`）。
    #[serde(default)]
    pub abbr_key: String,
    /// 精确到分钟的最近使用时间描述（`YYYY-MM-DD HH:MM`）。
    #[serde(default)]
    pub last_used_time: String,
}

impl LearnedPhraseEntry {
    /// 判断自学习词条是否已毕业生效（兼容 `stage == "active"` 与显式次数兜底）。
    pub fn is_active(&self) -> bool {
        self.stage == "active" || (self.required_count > 0 && self.freq >= self.required_count)
    }
}

/// 将自学习词条 `origin` 映射为面向用户的中文来源标签。
pub fn learned_origin_label(origin: &str) -> &'static str {
    match origin {
        "oov_segment" | "segment" => "分段造词",
        "oov_correct" => "纠错新词",
        "oov_pair" | "pair" => "凑对造词",
        "rare_lex" => "冷门专名",
        _ => "个人新词",
    }
}

/// 对自定义短语正文执行 TSV 备份安全转义（与后端 `parse_import_text` 严格对称）：
/// 剔除 `\r`，并依次转义 `\`、`\n`、`\t`。
pub fn escape_backup_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '\r' => {}
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
    out
}

/// 按后端 `parse_import_text` 期望列序导出自定义短语 TSV 备份：`escape(text)\tcode\tweight`。
pub fn format_user_phrases_tsv(phrases: &[FullUserPhraseEntry]) -> String {
    phrases
        .iter()
        .map(|p| format!("{}\t{}\t{}", escape_backup_text(&p.text), p.code, p.weight))
        .collect::<Vec<_>>()
        .join("\n")
}

/// 校验并归一化单条用户自定义短语的触发编码与正文：
/// - `code` 去除空白并转小写，须满足 `^[a-z0-9;]{1,32}$`；
/// - `text` 非空且不超过 256 个 Unicode 字符。
pub fn validate_user_phrase(code: &str, text: &str) -> Result<(String, String)> {
    let norm_code = code.trim().to_ascii_lowercase();
    if norm_code.is_empty()
        || norm_code.len() > 32
        || !norm_code
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b';')
    {
        bail!("触发编码仅支持 1–32 位小写字母、数字或分号 ;");
    }
    let trimmed_text = text.trim();
    if trimmed_text.is_empty() {
        bail!("短语正文不能为空");
    }
    if trimmed_text.chars().count() > 256 {
        bail!("短语正文长度不能超过 256 个字符");
    }
    Ok((norm_code, trimmed_text.to_owned()))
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
