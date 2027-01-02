//! SemVer 版本兼容性判别、公告匹配条件与本地文件流式 SHA-256 校验模块。
//!
//! 职责：提供纯计算版本比较、包兼容上下界判断、公告时间/平台匹配以及本地文件精确体积与 SHA-256 核验。
//! 边界：仅做只读计算或只读文件流校验，不修改磁盘状态。
//!
//! 许可证：GPL-3.0-or-later

use crate::{
    error::UpdaterError,
    types::{AnnouncementEntry, LexiconReleaseEntry, ModelReleaseEntry, RuleReleaseEntry},
};
use anyhow::{Context, Result, ensure};
use chrono::{DateTime, Utc};
use semver::Version;
use sha2::{Digest, Sha256};
use std::{fs::File, io::Read, path::Path};

/// 校验字符串是否为合法的 7–40 位小写十六进制 Git Commit SHA。
pub fn is_valid_git_commit_hex(s: &str) -> bool {
    (7..=40).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// 剥离 SemVer `+build` 构建元数据，返回纯发布版本号（供匿名心跳与严格 SemVer 边界使用）。
pub fn strip_build_metadata(version: &str) -> &str {
    version.split('+').next().unwrap_or(version).trim()
}

/// 按 SemVer 2.0.0 规则比较两个版本号（忽略 `+build` 元数据），`candidate > current` 返回 `true`。
pub fn is_newer_version(current: &str, candidate: &str) -> bool {
    match (Version::parse(current), Version::parse(candidate)) {
        (Ok(cur), Ok(cand)) => cand.cmp_precedence(&cur).is_gt(),
        _ => false,
    }
}

/// 检查在线模型包是否兼容当前 `otoha-runtime` 版本。
pub fn check_model_runtime_compat(
    model: &ModelReleaseEntry,
    runtime_version: &str,
) -> std::result::Result<(), String> {
    check_runtime_version_bounds(
        &model.min_runtime_version,
        model.max_runtime_version.as_deref(),
        runtime_version,
        "模型",
    )
}

/// 检查在线 OLP 词库包是否兼容当前 `otoha-runtime` 版本。
pub fn check_lexicon_runtime_compat(
    lex: &LexiconReleaseEntry,
    runtime_version: &str,
) -> std::result::Result<(), String> {
    check_runtime_version_bounds(
        &lex.min_runtime_version,
        lex.max_runtime_version.as_deref(),
        runtime_version,
        "词库包",
    )
}

/// 检查在线 ORP 规则包是否兼容当前 `otoha-runtime` 版本。
pub fn check_rule_runtime_compat(
    rule: &RuleReleaseEntry,
    runtime_version: &str,
) -> std::result::Result<(), String> {
    check_runtime_version_bounds(
        &rule.min_runtime_version,
        rule.max_runtime_version.as_deref(),
        runtime_version,
        "规则包",
    )
}

fn check_runtime_version_bounds(
    min_raw: &str,
    max_raw: Option<&str>,
    runtime_version: &str,
    label: &str,
) -> std::result::Result<(), String> {
    let Ok(rt) = Version::parse(runtime_version) else {
        return Err(format!("无法解析当前运行时版本：{runtime_version}"));
    };
    let Ok(min_v) = Version::parse(min_raw) else {
        return Err(format!("{label} min_runtime_version 非法：{min_raw}"));
    };
    if rt.cmp_precedence(&min_v).is_lt() {
        return Err(format!(
            "需要 otoha-runtime >= {min_raw}（当前 {runtime_version}）"
        ));
    }
    if let Some(max_s) = max_raw
        && let Ok(max_v) = Version::parse(max_s)
        && rt.cmp_precedence(&max_v).is_gt()
    {
        return Err(format!(
            "仅支持 otoha-runtime <= {max_s}（当前 {runtime_version}）"
        ));
    }
    Ok(())
}

/// 判断官方公告在给定时间、目标平台与程序版本下是否应展示。
pub fn announcement_matches(
    ann: &AnnouncementEntry,
    os: &str,
    app_version: &str,
    now: DateTime<Utc>,
) -> bool {
    if let Ok(starts) = DateTime::parse_from_rfc3339(&ann.starts_at)
        && now < starts.with_timezone(&Utc)
    {
        return false;
    }
    if let Some(exp) = &ann.expires_at
        && let Ok(expires) = DateTime::parse_from_rfc3339(exp)
        && now > expires.with_timezone(&Utc)
    {
        return false;
    }
    if let Some(targets) = &ann.target_os
        && !targets.is_empty()
        && !targets.iter().any(|t| t == os)
    {
        return false;
    }
    if let Ok(cur) = Version::parse(app_version) {
        if let Some(min_v) = &ann.min_app_version
            && let Ok(parsed) = Version::parse(min_v)
            && cur.cmp_precedence(&parsed).is_lt()
        {
            return false;
        }
        if let Some(max_v) = &ann.max_app_version
            && let Ok(parsed) = Version::parse(max_v)
            && cur.cmp_precedence(&parsed).is_gt()
        {
            return false;
        }
    }
    true
}

/// 流式校验本地文件的精确字节体积与小写十六进制 SHA-256 摘要。
pub fn verify_file_sha256_and_size(
    path: &Path,
    expected_sha256: &str,
    expected_size: u64,
) -> Result<()> {
    let mut file = File::open(path)
        .with_context(|| format!("打开待校验文件失败：{}", path.display()))?;
    let meta = file
        .metadata()
        .with_context(|| format!("读取待校验文件元数据失败：{}", path.display()))?;
    ensure!(meta.is_file(), "待校验路径不是普通文件：{}", path.display());
    if meta.len() != expected_size {
        return Err(anyhow::Error::new(UpdaterError::signature_invalid(format!(
            "文件体积不匹配：预期 {} 字节，实际 {} 字节",
            expected_size,
            meta.len()
        ))));
    }
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut total_read = 0u64;
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        total_read = total_read.saturating_add(n as u64);
        if total_read > expected_size {
            return Err(anyhow::Error::new(UpdaterError::signature_invalid(format!(
                "文件实际读取体积超出预期：预期 {} 字节，已读超过上限",
                expected_size
            ))));
        }
        hasher.update(&buf[..n]);
    }
    if total_read != expected_size {
        return Err(anyhow::Error::new(UpdaterError::signature_invalid(format!(
            "文件实际读取体积不匹配：预期 {} 字节，实际读取 {} 字节",
            expected_size, total_read
        ))));
    }
    let digest = hasher.finalize();
    let actual_hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    if actual_hex != expected_sha256 {
        return Err(anyhow::Error::new(UpdaterError::signature_invalid(format!(
            "SHA-256 校验不匹配：预期 {expected_sha256}，实际 {actual_hex}"
        ))));
    }
    Ok(())
}

/// 计算内存字节切片的小写十六进制 SHA-256 摘要。
pub fn hex_sha256_bytes(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[cfg(test)]
mod model_id_tests {
    use super::{
        check_runtime_version_bounds, is_newer_version, is_valid_git_commit_hex,
        strip_build_metadata,
    };
    use crate::verify::{is_allowed_url, is_safe_filename, is_safe_model_id};
    use otoha_protocol::validation::is_valid_sha256_hex;
    use otoha_storage::pgp_common::is_key_expired;

    #[test]
    fn catalog_model_id_rejects_traversal_and_windows_reserved_names() {
        assert!(is_safe_model_id("otoha-20261205h-fix.1"));
        assert!(is_safe_model_id(&"a".repeat(128)));
        assert!(!is_safe_model_id(&"a".repeat(129)));
        assert!(is_safe_model_id("a b"));
        assert!(!is_safe_model_id("a\x1fb"));
        assert!(!is_safe_model_id("a\x7fb"));
        assert!(!is_safe_model_id(""));
        assert!(!is_safe_model_id("../evil"));
        assert!(!is_safe_model_id("a/b"));
        assert!(!is_safe_model_id("a\\b"));
        assert!(!is_safe_model_id("CON"));
        assert!(!is_safe_model_id("nul.omp"));
        assert!(!is_safe_model_id("trail."));
    }

    #[test]
    fn url_filename_sha256_expiry_and_semver_boundaries() {
        assert!(is_allowed_url("https://dl.otoha.example/a.omp", false));
        assert!(!is_allowed_url("http://dl.otoha.example/a.omp", false));
        assert!(!is_allowed_url("http://127.0.0.1:8080/a.omp", false));
        assert!(is_allowed_url("http://127.0.0.1:8080/a.omp", true));
        assert!(is_allowed_url("http://localhost:8080/a.omp", true));
        assert!(!is_allowed_url("", true));
        assert!(!is_allowed_url("not a url", true));
        assert!(!is_allowed_url("file:///etc/passwd", true));
        assert!(!is_allowed_url("data:text/plain,hello", true));
        assert!(!is_allowed_url("https://dl.otoha.example/a\rb", false));
        let base = "https://dl.otoha.example/";
        assert!(is_allowed_url(
            &format!("{base}{}", "a".repeat(1024 - base.len())),
            false
        ));
        assert!(!is_allowed_url(
            &format!("{base}{}", "a".repeat(1025 - base.len())),
            false
        ));

        assert!(is_safe_filename("otoha-20261205h.omp"));
        assert!(is_safe_filename(&"a".repeat(160)));
        assert!(!is_safe_filename(&"a".repeat(161)));
        assert!(!is_safe_filename(""));
        assert!(!is_safe_filename(".."));
        assert!(!is_safe_filename("a..b.omp"));
        assert!(!is_safe_filename("dir/a.omp"));
        assert!(!is_safe_filename("dir\\a.omp"));
        assert!(!is_safe_filename("a;b.omp"));

        assert!(is_valid_sha256_hex(&"a".repeat(64)));
        assert!(!is_valid_sha256_hex(&"a".repeat(63)));
        assert!(!is_valid_sha256_hex(&"g".repeat(64)));
        assert!(!is_valid_sha256_hex(&"A".repeat(64)));

        assert!(!is_key_expired(1_000, None, 9_999_999));
        assert!(!is_key_expired(
            1_000,
            Some(pgp::types::Duration::from_secs(0)),
            9_999_999
        ));
        assert!(!is_key_expired(
            1_000,
            Some(pgp::types::Duration::from_secs(500)),
            1_500
        ));
        assert!(is_key_expired(
            1_000,
            Some(pgp::types::Duration::from_secs(500)),
            1_501
        ));

        assert!(!is_newer_version("0.4.2-rc.1", "0.4.2-rc.1"));
        assert!(is_newer_version("0.4.2-rc.1", "0.4.2"));
        assert!(!is_newer_version("0.4.2", "0.4.2-rc.1"));
        assert!(!is_newer_version("0.5.0-rc.2+g18427ba", "0.5.0-rc.2"));
        assert!(!is_newer_version("0.5.0-rc.2", "0.5.0-rc.2+g18427ba"));
        assert!(!is_newer_version(
            "0.5.0-rc.2+g18427ba.dirty",
            "0.5.0-rc.2+gfffffff"
        ));
        assert!(is_newer_version("0.5.0-rc.2+g18427ba", "0.5.0"));
        assert_eq!(
            strip_build_metadata("0.5.0-rc.2+g18427ba.dirty"),
            "0.5.0-rc.2"
        );
        assert_eq!(strip_build_metadata("0.5.0"), "0.5.0");
        assert!(is_valid_git_commit_hex("18427ba"));
        assert!(is_valid_git_commit_hex(&"a".repeat(40)));
        assert!(!is_valid_git_commit_hex("18427b"));
        assert!(!is_valid_git_commit_hex("18427BA"));
        assert!(
            check_runtime_version_bounds(
                "0.5.0-rc.1",
                Some("0.5.0-rc.2"),
                "0.5.0-rc.2+g18427ba.dirty",
                "模型"
            )
            .is_ok()
        );
        assert!(
            check_runtime_version_bounds(
                "0.5.0-rc.2",
                Some("0.5.0-rc.2"),
                "0.5.0-rc.2+g18427ba",
                "模型"
            )
            .is_ok()
        );
        assert!(
            check_runtime_version_bounds("0.5.0", None, "0.5.0-rc.2+g18427ba", "模型").is_err()
        );
    }
}
