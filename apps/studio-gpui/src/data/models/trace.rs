//! OpenPGP 加密输入诊断语料采集领域模型与前端校验辅助。
//!
//! 直接复用 `otoha_protocol::types` 中的权威结构体，零重复定义漂移风险；
//! 并提供公钥字节校验、私钥块拦截、敏感词上限/去重校验、指纹分组与掩码工具。

use std::collections::BTreeSet;

use anyhow::{Result, bail};

pub use otoha_protocol::types::{
    TRACE_CONSENT_MANIFEST_VERSION, TraceCaptureConfig, TraceCaptureConfigPatch, TraceKeyInfo,
    TraceStatus,
};

/// 本地导入 OpenPGP 公钥文件体积上限（256 KiB）。
pub const MAX_TRACE_PUBLIC_KEY_BYTES: usize = 256 * 1024;

/// 敏感词拦截列表上限条数（与 Studio UI 校验契约一致）。
pub const MAX_TRACE_BLOCKED_KEYWORDS: usize = 256;

/// 单条敏感词最大 UTF-8 字节数。
pub const MAX_TRACE_KEYWORD_UTF8_BYTES: usize = 128;

/// 检查 ASCII Armored 文本是否包含 OpenPGP 私钥块头。
pub fn contains_pgp_private_key_block(text: &str) -> bool {
    let upper = text.to_ascii_uppercase();
    upper.contains("BEGIN PGP PRIVATE KEY BLOCK") || upper.contains("BEGIN PGP SECRET KEY BLOCK")
}

/// 校验本地导入的 OpenPGP 公钥字节流：
/// 1. 体积位于 `1..=262_144` 字节；
/// 2. 为合法 UTF-8 ASCII Armored 文本；
/// 3. 明确拒绝包含私钥块（`BEGIN PGP PRIVATE/SECRET KEY BLOCK`）的文件。
pub fn validate_public_key_bytes(bytes: &[u8]) -> Result<String> {
    if bytes.is_empty() || bytes.len() > MAX_TRACE_PUBLIC_KEY_BYTES {
        bail!("OpenPGP 公钥文件体积超出允许范围（需在 1 B 至 256 KiB 之间）");
    }
    let text = std::str::from_utf8(bytes)
        .map_err(|_| anyhow::anyhow!("请导入 ASCII Armored 格式的 OpenPGP 公钥（.asc / .pub）"))?;
    let trimmed = text.trim();
    if trimmed.is_empty() {
        bail!("OpenPGP 公钥内容不能为空");
    }
    if contains_pgp_private_key_block(trimmed) {
        bail!("检测到 OpenPGP 私钥块！严禁导入私钥，请仅提供公开密钥（PUBLIC KEY BLOCK）");
    }
    Ok(trimmed.to_owned())
}

/// 校验并归一化敏感词拦截列表：
/// 1. 去除首尾空白、忽略空串；
/// 2. 拒绝含控制字符或超过 128 UTF-8 字节的词条；
/// 3. 按 ASCII 忽略大小写去重；
/// 4. 上限 256 条（超出直接报错拒绝，避免静默截断）。
pub fn validate_blocked_keywords(raw: &[String]) -> Result<Vec<String>> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for item in raw {
        let trimmed = item.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.chars().any(char::is_control) {
            bail!("敏感词不能包含换行或控制字符");
        }
        if trimmed.len() > MAX_TRACE_KEYWORD_UTF8_BYTES {
            bail!("单条敏感词长度不能超过 {MAX_TRACE_KEYWORD_UTF8_BYTES} UTF-8 字节");
        }
        let key = trimmed.to_ascii_lowercase();
        if seen.insert(key) {
            if out.len() >= MAX_TRACE_BLOCKED_KEYWORDS {
                bail!("敏感词拦截列表最多支持 {MAX_TRACE_BLOCKED_KEYWORDS} 条");
            }
            out.push(trimmed.to_owned());
        }
    }
    Ok(out)
}

/// 将 40 位十六进制 OpenPGP 指纹格式化为每 4 位空格分组的大写字符串。
pub fn format_fingerprint_grouped(fp: &str) -> String {
    let clean: String = fp
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| c.to_ascii_uppercase())
        .collect();
    if clean.is_empty() {
        return String::new();
    }
    let mut out = String::with_capacity(clean.len() + clean.len() / 4);
    for (idx, ch) in clean.chars().enumerate() {
        if idx > 0 && idx % 4 == 0 {
            out.push(' ');
        }
        out.push(ch);
    }
    out
}

/// 对敏感词执行视觉掩码：
/// - 字符数 `<= 2` 返回等长（至少 2 个）`•`；
/// - 否则保留首尾字符，中间填充 `min(6, len - 2)` 个 `•`。
pub fn mask_keyword(word: &str) -> String {
    let chars: Vec<char> = word.chars().collect();
    let len = chars.len();
    if len <= 2 {
        return "•".repeat(len.max(2));
    }
    let mid = (len - 2).min(6);
    let mut out = String::new();
    out.push(chars[0]);
    for _ in 0..mid {
        out.push('•');
    }
    out.push(chars[len - 1]);
    out
}

/// 生成本地 GPG 批量解密命令（Linux Bash/Zsh 模板）。
pub fn gpg_batch_decrypt_command(storage_dir: &str) -> String {
    let escaped = storage_dir.replace('"', "\\\"");
    format!(
        "find \"{escaped}\" -name '*.jsonl.pgp' -type f | sort | while IFS= read -r f; do gpg --quiet --decrypt \"$f\"; done > otoha-traces-merged.jsonl"
    )
}
