//! OpenPGP 分离签名离线核验模块。
//!
//! 职责：校验目录签名信封的主指纹匹配、未吊销、绑定签名有效性、密钥/签名有效期以及签名子密钥或主密钥验签。
//! 边界：仅接受 `Binary`/`Text` 数据分离签名，拒绝未绑定或已过期的子密钥。
//!
//! 许可证：GPL-3.0-or-later

use crate::{error::UpdaterError, types::SignedCatalogEnvelope};
use anyhow::{Result, anyhow, bail, ensure};
use chrono::Utc;
use otoha_storage::pgp_common::{
    format_fingerprint_hex, is_key_expired, is_subkey_revoked, latest_primary_self_sig,
    latest_subkey_binding,
};
use pgp::{
    composed::{Deserializable, DetachedSignature, SignedPublicKey},
    packet::SignatureType,
    types::KeyDetails,
};
use std::collections::BTreeMap;

pub(super) fn verify_openpgp_envelope(
    envelope: &SignedCatalogEnvelope,
    trusted_pgp_keys: &BTreeMap<String, String>,
) -> Result<()> {
    let expected_fpr = envelope.key_id.trim().to_ascii_uppercase();
    let armored_pub = trusted_pgp_keys.get(&expected_fpr).ok_or_else(|| {
        anyhow::Error::new(UpdaterError::signature_invalid(format!(
            "未信任的 OpenPGP 主密钥指纹：{expected_fpr}"
        )))
    })?;

    let (pubkey, _) = SignedPublicKey::from_string(armored_pub)
        .map_err(|e| anyhow!("解析内置 OpenPGP 公钥失败：{e}"))?;

    let actual_fpr = format_fingerprint_hex(pubkey.primary_key.fingerprint().as_bytes());
    if actual_fpr != expected_fpr {
        return Err(anyhow::Error::new(UpdaterError::signature_invalid(format!(
            "内置 OpenPGP 公钥指纹不匹配（预期 {expected_fpr}，实际 {actual_fpr}）"
        ))));
    }
    if !pubkey.details.revocation_signatures.is_empty() {
        return Err(anyhow::Error::new(UpdaterError::signature_invalid(
            "内置 OpenPGP 主密钥已包含吊销记录，拒绝验签",
        )));
    }

    // 验证主密钥与所有子密钥的密码学绑定签名（包含签名子密钥的反向绑定）。
    pubkey
        .verify_bindings()
        .map_err(|e| anyhow!("OpenPGP 公钥绑定关系校验失败：{e}"))?;

    let now_secs = Utc::now().timestamp().max(0) as u64;
    let primary_created = pubkey.primary_key.created_at().as_secs();
    let latest_primary_self_sig = latest_primary_self_sig(&pubkey);
    if let Some(psig) = latest_primary_self_sig
        && is_key_expired(primary_created, psig.key_expiration_time(), now_secs)
    {
        return Err(anyhow::Error::new(UpdaterError::signature_invalid(
            "内置 OpenPGP 主密钥已过期，拒绝验签",
        )));
    }

    let (detached, _) = DetachedSignature::from_string(envelope.signature.trim())
        .map_err(|e| anyhow!("解析 OpenPGP 分离签名块失败：{e}"))?;

    // 仅接受 Binary / Text 数据分离签名，防范密钥绑定签名等非数据签名类型混淆。
    ensure!(
        matches!(
            detached.signature.typ(),
            Some(SignatureType::Binary | SignatureType::Text)
        ),
        "OpenPGP 签名类型必须为数据分离签名（Binary/Text）"
    );
    if let Some(sig_created) = detached.signature.created() {
        ensure!(
            !is_key_expired(
                sig_created.as_secs(),
                detached.signature.signature_expiration_time(),
                now_secs
            ),
            "OpenPGP 分离签名已过期，拒绝验签"
        );
    }

    // 1. 优先尝试已绑定、未吊销、未过期且具备签名能力的子密钥。
    for subkey in &pubkey.public_subkeys {
        if is_subkey_revoked(&subkey.signatures) {
            continue;
        }
        let Some(binding) = latest_subkey_binding(&subkey.signatures) else {
            continue;
        };
        if !binding.key_flags().sign() {
            continue;
        }
        if is_key_expired(
            subkey.key.created_at().as_secs(),
            binding.key_expiration_time(),
            now_secs,
        ) {
            continue;
        }
        if detached
            .verify(&subkey.key, envelope.payload.as_bytes())
            .is_ok()
        {
            return Ok(());
        }
    }

    // 2. 仅当主密钥自身存在自签名且允许签名时，允许由主密钥直接签发。
    let primary_can_sign = latest_primary_self_sig.is_some_and(|s| s.key_flags().sign());
    if primary_can_sign
        && detached
            .verify(&pubkey.primary_key, envelope.payload.as_bytes())
            .is_ok()
    {
        return Ok(());
    }

    bail!("目录 OpenPGP 签名校验失败：签名不匹配有效且未过期的受信任主密钥或签名子密钥")
}
