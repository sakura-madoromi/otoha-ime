//! 更新目录安全校验总入口：公钥环、URL/文件名白名单、OpenPGP 验签、目录不变式与版本兼容性。
//!
//! 职责：对外提供统一的离线验签、目录校验与本地文件 SHA-256 核验函数，内部按 `pgp`/`catalog`/`compat` 拆分。
//! 核心不变量：严格离线纯计算与本地只读校验，严禁发起任何网络请求。
//!
//! 许可证：GPL-3.0-or-later

mod catalog;
mod compat;
mod packs;
mod pgp;

pub use self::{
    catalog::verify_catalog_envelope_with_keys,
    compat::{
        announcement_matches, check_lexicon_runtime_compat, check_model_runtime_compat,
        check_rule_runtime_compat, hex_sha256_bytes, is_newer_version, is_valid_git_commit_hex,
        strip_build_metadata, verify_file_sha256_and_size,
    },
};

use otoha_protocol::validation::{is_valid_model_id, is_valid_pack_id};
use std::collections::BTreeMap;

/// 编译期可注入的受信任 OpenPGP 公钥表 JSON（格式 `{"<40位主指纹>":"-----BEGIN PGP PUBLIC KEY BLOCK-----..."}`）。
const COMPILE_TIME_PGP_KEYS_JSON: Option<&str> = option_env!("OTOHA_UPDATE_PGP_KEYS_JSON");

/// 编译期可注入的默认更新服务基址（HTTPS）。
pub const COMPILE_TIME_UPDATE_BASE_URL: Option<&str> = option_env!("OTOHA_UPDATE_BASE_URL");

/// OpenPGP / GPG 受信任公钥环（可同时预埋日常发版钥与冷备应急钥）。
#[derive(Debug, Clone, Default)]
pub struct TrustedKeyRing {
    /// `40 位大写十六进制主指纹 -> ASCII Armored PGP 公钥块`。
    pub pgp_keys: BTreeMap<String, String>,
}

/// 返回编译期注入的内置受信任 OpenPGP 公钥环。
pub fn default_trusted_key_ring() -> TrustedKeyRing {
    let mut ring = TrustedKeyRing::default();
    if let Some(raw) = COMPILE_TIME_PGP_KEYS_JSON
        && let Ok(parsed) = serde_json::from_str::<BTreeMap<String, String>>(raw)
    {
        for (k, v) in parsed {
            let fpr = k.trim().replace(' ', "").to_ascii_uppercase();
            if fpr.len() == 40 && !v.trim().is_empty() {
                ring.pgp_keys.insert(fpr, v.trim().to_owned());
            }
        }
    }
    ring
}

/// 校验更新服务或下载镜像 URL 是否符合安全协议约束（默认仅允许 `https://`，测试可显式放行回环 `http://`）。
pub fn is_allowed_url(url: &str, allow_loopback_http: bool) -> bool {
    if url.is_empty() || url.len() > 1024 || url.chars().any(char::is_control) {
        return false;
    }
    let Ok(parsed) = reqwest::Url::parse(url) else {
        return false;
    };
    let Some(host) = parsed.host_str() else {
        return false;
    };
    if host.is_empty() {
        return false;
    }
    if parsed.scheme() == "https" {
        return true;
    }
    if allow_loopback_http
        && parsed.scheme() == "http"
        && matches!(host, "127.0.0.1" | "localhost")
    {
        return true;
    }
    false
}

pub(crate) fn is_safe_filename(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 160
        && !name.contains("..")
        && !name.contains('/')
        && !name.contains('\\')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

pub(crate) fn is_safe_model_id(id: &str) -> bool {
    is_valid_model_id(id)
}

pub(crate) fn is_safe_pack_id(id: &str) -> bool {
    is_valid_pack_id(id)
}
