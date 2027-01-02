//! 在线目录 OLP 词库包与 ORP 规则包结构与安全边界校验模块。
//!
//! 职责：校验目录中 `lexicons.releases` 与 `rules.releases` 的标识、体积上限、权限/钩子白名单与镜像 URL 安全约束。
//! 边界：只读校验，不访问磁盘或网络。
//!
//! 许可证：GPL-3.0-or-later

use super::{is_allowed_url, is_safe_filename, is_safe_pack_id};
use crate::types::CatalogPayload;
use anyhow::{Context, Result, ensure};
use chrono::DateTime;
use otoha_protocol::validation::is_valid_sha256_hex;
use semver::Version;
use std::collections::HashSet;

const MAX_OLP_ARCHIVE_BYTES: u64 = 2_684_354_560;
const MAX_ORP_ARCHIVE_BYTES: u64 = 16_777_216;

pub(super) fn verify_lexicons_catalog(
    catalog: &CatalogPayload,
    allow_loopback_http: bool,
) -> Result<()> {
    let mut seen_lexicons = HashSet::new();
    for l in &catalog.lexicons.releases {
        ensure!(
            is_safe_pack_id(&l.lexicon_id),
            "词库包 lexicon_id 非法：{}",
            l.lexicon_id
        );
        ensure!(
            seen_lexicons.insert(l.lexicon_id.clone()),
            "存在重复词库包 lexicon_id：{}",
            l.lexicon_id
        );
        ensure!(
            !l.display_name.trim().is_empty() && l.display_name.len() <= 128,
            "词库包 display_name 非法：{}",
            l.lexicon_id
        );
        ensure!(
            Version::parse(&l.version).is_ok(),
            "词库包 version 非法：{}",
            l.version
        );
        ensure!(
            matches!(l.role.as_str(), "base" | "domain" | "patch" | "mapping"),
            "词库包 role 非法：{}",
            l.role
        );
        DateTime::parse_from_rfc3339(&l.published_at)
            .with_context(|| format!("词库包 {} published_at 非法", l.lexicon_id))?;
        ensure!(
            Version::parse(&l.min_runtime_version).is_ok(),
            "词库包 min_runtime_version 非法：{}",
            l.min_runtime_version
        );
        if let Some(max_rt) = &l.max_runtime_version {
            ensure!(
                Version::parse(max_rt).is_ok(),
                "词库包 max_runtime_version 非法：{max_rt}"
            );
        }
        if let Some(mode) = &l.recommended_load_mode {
            ensure!(
                matches!(mode.as_str(), "resident" | "paged"),
                "词库包 recommended_load_mode 非法：{mode}"
            );
        }
        ensure!(
            is_safe_filename(&l.filename) && l.filename.ends_with(".olp"),
            "词库包文件名必须为安全 .olp：{}",
            l.filename
        );
        ensure!(
            l.size_bytes > 0 && l.size_bytes <= MAX_OLP_ARCHIVE_BYTES,
            "词库包体积非法或超过 2560 MiB：{}",
            l.lexicon_id
        );
        ensure!(
            is_valid_sha256_hex(&l.sha256),
            "词库包 SHA-256 格式非法：{}",
            l.lexicon_id
        );
        ensure!(!l.mirrors.is_empty(), "词库包至少需配置一个镜像源");
        for mirror in &l.mirrors {
            ensure!(
                is_allowed_url(&mirror.url, allow_loopback_http),
                "词库包镜像链接仅允许 https://：{}",
                mirror.url
            );
        }
    }
    Ok(())
}

pub(super) fn verify_rules_catalog(
    catalog: &CatalogPayload,
    allow_loopback_http: bool,
) -> Result<()> {
    let mut seen_rules = HashSet::new();
    for r in &catalog.rules.releases {
        ensure!(
            is_safe_pack_id(&r.rule_id),
            "规则包 rule_id 非法：{}",
            r.rule_id
        );
        ensure!(
            seen_rules.insert(r.rule_id.clone()),
            "存在重复规则包 rule_id：{}",
            r.rule_id
        );
        ensure!(
            !r.display_name.trim().is_empty() && r.display_name.len() <= 128,
            "规则包 display_name 非法：{}",
            r.rule_id
        );
        ensure!(
            Version::parse(&r.version).is_ok(),
            "规则包 version 非法：{}",
            r.version
        );
        DateTime::parse_from_rfc3339(&r.published_at)
            .with_context(|| format!("规则包 {} published_at 非法", r.rule_id))?;
        ensure!(
            Version::parse(&r.min_runtime_version).is_ok(),
            "规则包 min_runtime_version 非法：{}",
            r.min_runtime_version
        );
        if let Some(max_rt) = &r.max_runtime_version {
            ensure!(
                Version::parse(max_rt).is_ok(),
                "规则包 max_runtime_version 非法：{max_rt}"
            );
        }
        ensure!(r.rhai_api_version >= 1, "规则包 rhai_api_version 必须 >= 1");
        for perm in &r.permissions {
            ensure!(
                matches!(
                    perm.as_str(),
                    "read_app_context" | "read_surrounding_text" | "read_clock" | "rewrite_commit"
                ),
                "规则包包含未知权限：{perm}"
            );
        }
        for hook in &r.hooks {
            ensure!(
                matches!(
                    hook.as_str(),
                    "on_init" | "on_segment" | "on_decode_bias" | "on_candidates" | "on_commit"
                ),
                "规则包包含未知钩子：{hook}"
            );
        }
        ensure!(
            is_safe_filename(&r.filename) && r.filename.ends_with(".orp"),
            "规则包文件名必须为安全 .orp：{}",
            r.filename
        );
        ensure!(
            r.size_bytes > 0 && r.size_bytes <= MAX_ORP_ARCHIVE_BYTES,
            "规则包体积非法或超过 16 MiB：{}",
            r.rule_id
        );
        ensure!(
            is_valid_sha256_hex(&r.sha256),
            "规则包 SHA-256 格式非法：{}",
            r.rule_id
        );
        ensure!(!r.mirrors.is_empty(), "规则包至少需配置一个镜像源");
        for mirror in &r.mirrors {
            ensure!(
                is_allowed_url(&mirror.url, allow_loopback_http),
                "规则包镜像链接仅允许 https://：{}",
                mirror.url
            );
        }
    }
    Ok(())
}
