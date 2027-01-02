//! 签名更新目录（Catalog v1）反序列化与结构不变式校验模块。
//!
//! 职责：校验 OpenPGP 信封签名、防回放单调序号，以及程序/模型/OLP/ORP/公告条目的安全边界与唯一首选不变式。
//! 边界：只做只读验证与解析，不修改持久化状态。
//!
//! 许可证：GPL-3.0-or-later

use super::{
    TrustedKeyRing,
    compat::is_valid_git_commit_hex,
    is_allowed_url, is_safe_filename, is_safe_model_id,
    packs::{verify_lexicons_catalog, verify_rules_catalog},
    pgp::verify_openpgp_envelope,
};
use crate::{
    error::UpdaterError,
    types::{CatalogPayload, SignedCatalogEnvelope},
};
use anyhow::{Context, Result, anyhow, ensure};
use chrono::DateTime;
use otoha_protocol::validation::is_valid_sha256_hex;
use semver::Version;
use std::collections::HashSet;

/// 验证 OpenPGP 目录签名信封、解析载荷并强制核验防回放序号与唯一首选不变式。
///
/// 失败时返回结构化 `SIGNATURE_INVALID` 或校验错误，绝不返回部分通过的目录对象。
pub fn verify_catalog_envelope_with_keys(
    envelope: &SignedCatalogEnvelope,
    trusted_keys: &TrustedKeyRing,
    min_seq: u64,
    allow_loopback_http: bool,
) -> Result<CatalogPayload> {
    if envelope.sig_format != "openpgp" {
        return Err(anyhow::Error::new(UpdaterError::signature_invalid(format!(
            "不支持的目录签名格式（仅支持 openpgp）：{}",
            envelope.sig_format
        ))));
    }
    verify_openpgp_envelope(envelope, &trusted_keys.pgp_keys)?;

    let catalog: CatalogPayload =
        serde_json::from_str(&envelope.payload).context("解析目录 JSON 载荷失败")?;

    ensure!(
        catalog.schema_version == 1,
        "不支持的更新目录协议版本：{}",
        catalog.schema_version
    );
    ensure!(catalog.catalog_seq >= 1, "catalog_seq 必须为正整数");
    if catalog.catalog_seq < min_seq {
        return Err(anyhow::Error::new(UpdaterError::signature_invalid(format!(
            "检测到旧序号目录回放（本地已验证 seq={min_seq}，收到 seq={}）",
            catalog.catalog_seq
        ))));
    }
    DateTime::parse_from_rfc3339(&catalog.published_at)
        .context("catalog.published_at 时间格式非法")?;

    verify_apps_catalog(&catalog, allow_loopback_http)?;
    verify_models_catalog(&catalog, allow_loopback_http)?;
    verify_lexicons_catalog(&catalog, allow_loopback_http)?;
    verify_rules_catalog(&catalog, allow_loopback_http)?;

    for a in &catalog.announcements {
        if let Some(url) = &a.action_url {
            ensure!(
                is_allowed_url(url, allow_loopback_http),
                "公告外链仅允许 https://：{url}"
            );
        }
    }

    Ok(catalog)
}

fn verify_apps_catalog(catalog: &CatalogPayload, allow_loopback_http: bool) -> Result<()> {
    let preferred_ver = Version::parse(&catalog.apps.preferred_version)
        .context("apps.preferred_version 不是合法 SemVer")?;
    ensure!(
        preferred_ver.build.is_empty(),
        "apps.preferred_version 不能包含 +build 元数据：{}",
        catalog.apps.preferred_version
    );
    ensure!(!catalog.apps.releases.is_empty(), "apps.releases 不能为空");

    let mut seen_apps = HashSet::new();
    let mut pref_app_cnt = 0usize;
    let mut pref_app_matched = false;
    for r in &catalog.apps.releases {
        let parsed_ver = Version::parse(&r.version)
            .with_context(|| format!("存在非法程序版本号：{}", r.version))?;
        ensure!(
            parsed_ver.build.is_empty(),
            "程序发布版本号不能包含 +build 元数据：{}",
            r.version
        );
        ensure!(
            seen_apps.insert(r.version.clone()),
            "存在重复程序版本号：{}",
            r.version
        );
        if let Some(url) = &r.release_page_url {
            ensure!(
                is_allowed_url(url, allow_loopback_http),
                "程序发布页链接仅允许 https://：{url}"
            );
        }
        if let Some(commit) = &r.git_commit {
            ensure!(
                is_valid_git_commit_hex(commit),
                "程序发布条目 git_commit 格式非法（需为 7-40 位小写十六进制）：{commit}"
            );
        }
        for asset in r.assets.values() {
            ensure!(
                is_safe_filename(&asset.filename),
                "资产文件名非法：{}",
                asset.filename
            );
            ensure!(asset.size_bytes > 0, "资产体积必须大于 0");
            ensure!(
                is_valid_sha256_hex(&asset.sha256),
                "资产 SHA-256 格式非法：{}",
                asset.filename
            );
            ensure!(!asset.mirrors.is_empty(), "资产至少需配置一个镜像源");
            for m in &asset.mirrors {
                ensure!(
                    is_allowed_url(&m.url, allow_loopback_http),
                    "资产镜像链接仅允许 https://：{}",
                    m.url
                );
            }
        }
        if r.preferred {
            pref_app_cnt += 1;
            ensure!(!r.yanked, "首选程序版本不能为撤回态");
            if r.version == catalog.apps.preferred_version {
                pref_app_matched = true;
            }
        }
    }
    ensure!(
        pref_app_cnt == 1 && pref_app_matched,
        "apps.releases 必须且仅有一条首选记录并匹配 apps.preferred_version"
    );
    for (ch, ver) in &catalog.apps.preferred_by_channel {
        ensure!(
            matches!(ch.as_str(), "stable" | "beta"),
            "apps.preferred_by_channel 包含未知通道：{ch}"
        );
        let target = catalog
            .apps
            .releases
            .iter()
            .find(|r| r.version == *ver && !r.yanked)
            .ok_or_else(|| {
                anyhow!("apps.preferred_by_channel.{ch} 引用了不存在或已撤回的版本：{ver}")
            })?;
        ensure!(
            !(ch == "stable" && target.channel != "stable"),
            "apps.preferred_by_channel.stable 不能指向非稳定通道版本：{ver}"
        );
    }
    Ok(())
}

fn verify_models_catalog(catalog: &CatalogPayload, allow_loopback_http: bool) -> Result<()> {
    ensure!(
        is_safe_model_id(&catalog.models.preferred_model_id),
        "首选模型标识格式非法：{}",
        catalog.models.preferred_model_id
    );
    ensure!(
        !catalog.models.releases.is_empty(),
        "models.releases 不能为空"
    );
    let mut seen_models = HashSet::new();
    let mut pref_model_cnt = 0usize;
    let mut pref_model_matched = false;
    for m in &catalog.models.releases {
        ensure!(
            is_safe_model_id(&m.model_id),
            "模型标识格式非法：{}",
            m.model_id
        );
        ensure!(
            seen_models.insert(m.model_id.clone()),
            "存在重复模型标识：{}",
            m.model_id
        );
        ensure!(
            Version::parse(&m.min_runtime_version).is_ok(),
            "模型 min_runtime_version 非法：{}",
            m.min_runtime_version
        );
        if let Some(max_rt) = &m.max_runtime_version {
            ensure!(
                Version::parse(max_rt).is_ok(),
                "模型 max_runtime_version 非法：{max_rt}"
            );
        }
        ensure!(
            is_safe_filename(&m.filename) && m.filename.ends_with(".omp"),
            "模型文件名必须为安全 .omp：{}",
            m.filename
        );
        ensure!(m.size_bytes > 0, "模型体积必须大于 0");
        ensure!(
            is_valid_sha256_hex(&m.sha256),
            "模型 SHA-256 格式非法：{}",
            m.model_id
        );
        ensure!(!m.mirrors.is_empty(), "模型至少需配置一个镜像源");
        for mirror in &m.mirrors {
            ensure!(
                is_allowed_url(&mirror.url, allow_loopback_http),
                "模型镜像链接仅允许 https://：{}",
                mirror.url
            );
        }
        if m.preferred {
            pref_model_cnt += 1;
            ensure!(!m.deprecated, "首选模型不能为弃用态");
            if m.model_id == catalog.models.preferred_model_id {
                pref_model_matched = true;
            }
        }
    }
    ensure!(
        pref_model_cnt == 1 && pref_model_matched,
        "models.releases 必须且仅有一条首选记录并匹配 models.preferred_model_id"
    );
    for (tr, mid) in &catalog.models.preferred_by_track {
        ensure!(
            matches!(tr.as_str(), "flagship" | "lite" | "beta"),
            "models.preferred_by_track 包含未知轨道：{tr}"
        );
        let target = catalog
            .models
            .releases
            .iter()
            .find(|m| m.model_id == *mid && !m.deprecated)
            .ok_or_else(|| {
                anyhow!("models.preferred_by_track.{tr} 引用了不存在或已弃用的模型：{mid}")
            })?;
        ensure!(
            target.track == *tr,
            "models.preferred_by_track.{tr} 所指模型 {mid} 属于轨道 {}",
            target.track
        );
    }
    Ok(())
}
