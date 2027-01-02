//! OpenPGP 加密输入诊断语料采集守护进程 RPC 与密文目录安全打开逻辑。
//!
//! 严格对齐 `apps/studio/src-tauri/src/commands.rs:1056-1122` 及 `daemon/router/{admin,config}.rs`：
//! - `get_trace_status`（4s）、`validate_trace_public_key`（4s）、`validate_trace_public_key_file`；
//! - `flush_trace_now`（20s）、`clear_trace_data`（20s）；
//! - `prepare_trace_dir` / `open_trace_dir`（拒绝符号链接 + `create_dir_all` + `0o700`）；
//! - `update_trace_capture_config`（开启强校验 4 项必填字段、关闭支持 `discard_buffer`、敏感词校验）。

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use otoha_host::ipc;
use serde_json::{Value, json};

use crate::data::models::{
    TRACE_CONSENT_MANIFEST_VERSION, TraceCaptureConfigPatch, TraceKeyInfo, TraceStatus,
    contains_pgp_private_key_block, validate_blocked_keywords, validate_public_key_bytes,
};
use crate::platform::DesktopHost;

const IPC_SHORT: Duration = Duration::from_secs(4);
const IPC_MEDIUM: Duration = Duration::from_secs(20);

/// 查询后台守护进程加密诊断语料采集运行态与磁盘占用。
pub fn get_trace_status(endpoint: &str) -> Result<TraceStatus> {
    let resp = ipc::call_rpc(endpoint, &json!({"type": "get_trace_status"}), IPC_SHORT)
        .map_err(anyhow::Error::new)?;
    parse_trace_status_resp(&resp)
}

/// 校验 ASCII Armored OpenPGP 公钥文本（先客户端拦截私钥块再转发守护进程解析）。
pub fn validate_trace_public_key(endpoint: &str, armored_key: &str) -> Result<TraceKeyInfo> {
    let trimmed = armored_key.trim();
    if trimmed.is_empty() {
        bail!("OpenPGP 公钥不能为空");
    }
    if contains_pgp_private_key_block(trimmed) {
        bail!("检测到 OpenPGP 私钥块！严禁导入私钥，请仅提供公开密钥（PUBLIC KEY BLOCK）");
    }
    let resp = ipc::call_rpc(
        endpoint,
        &json!({"type": "validate_trace_public_key", "armored_key": trimmed}),
        IPC_SHORT,
    )
    .map_err(anyhow::Error::new)?;
    parse_trace_key_info_resp(&resp)
}

/// 读取本地 `.asc`/`.pub`/`.gpg` 公钥文件（1..=256 KiB UTF-8 且拒绝私钥块）并交守护进程校验。
pub fn validate_trace_public_key_file(endpoint: &str, path: &Path) -> Result<TraceKeyInfo> {
    let bytes = fs::read(path)
        .with_context(|| format!("读取 OpenPGP 公钥文件失败: {}", path.display()))?;
    let armored = validate_public_key_bytes(&bytes)?;
    validate_trace_public_key(endpoint, &armored)
}

/// 立即将守护进程内存中的诊断缓冲加密落盘。
pub fn flush_trace_now(endpoint: &str) -> Result<TraceStatus> {
    let resp = ipc::call_rpc(endpoint, &json!({"type": "flush_trace_now"}), IPC_MEDIUM)
        .map_err(anyhow::Error::new)?;
    parse_trace_status_resp(&resp)
}

/// 一键清零内存缓冲并物理删除磁盘全部 `.jsonl.pgp` 密文文件。
pub fn clear_trace_data(endpoint: &str) -> Result<TraceStatus> {
    let resp = ipc::call_rpc(endpoint, &json!({"type": "clear_trace_data"}), IPC_MEDIUM)
        .map_err(anyhow::Error::new)?;
    parse_trace_status_resp(&resp)
}

/// 校验并准备密文存储目录（拒绝符号链接、确保目录存在并收紧权限至 `0o700`）。
pub fn prepare_trace_dir_path(raw_dir: &str) -> Result<PathBuf> {
    let trimmed = raw_dir.trim();
    if trimmed.is_empty() {
        bail!("无法解析本机加密诊断密文目录路径");
    }
    let dir = PathBuf::from(trimmed);
    if let Ok(meta) = fs::symlink_metadata(&dir)
        && meta.file_type().is_symlink()
    {
        bail!("拒绝打开符号链接目录: {}", dir.display());
    }
    fs::create_dir_all(&dir)
        .with_context(|| format!("创建加密诊断密文目录失败: {}", dir.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&dir, fs::Permissions::from_mode(0o700));
    }
    Ok(dir)
}

/// 通过守护进程查询 `storage_dir`、执行符号链接与 `0o700` 权限校验后在文件管理器中打开。
pub fn open_trace_dir(endpoint: &str, host: &dyn DesktopHost) -> Result<PathBuf> {
    let status = get_trace_status(endpoint)?;
    let dir = prepare_trace_dir_path(&status.storage_dir)?;
    host.open_local_dir(&dir)?;
    Ok(dir)
}

/// 构造并校验发往 `update_config` 的 `trace_capture` 增量补丁 JSON。
pub fn validate_and_build_trace_patch(patch: &TraceCaptureConfigPatch) -> Result<TraceCaptureConfigPatch> {
    let mut normalized = patch.clone();
    if normalized.enabled == Some(true) {
        let key = normalized
            .recipient_public_key
            .as_deref()
            .map(str::trim)
            .unwrap_or("");
        if key.is_empty() {
            bail!("启用加密诊断语料采集必须提供有效的 OpenPGP 公钥");
        }
        if contains_pgp_private_key_block(key) {
            bail!("检测到 OpenPGP 私钥块！严禁导入私钥");
        }
        let consented = normalized
            .consented_at
            .as_ref()
            .and_then(|opt| opt.as_deref())
            .map(str::trim)
            .unwrap_or("");
        if consented.is_empty() {
            bail!("启用加密诊断语料采集必须携带知情确认时间戳（consented_at）");
        }
        if normalized.consent_manifest_version != Some(TRACE_CONSENT_MANIFEST_VERSION) {
            bail!(
                "知情确认清单版本号不匹配（要求 {}）",
                TRACE_CONSENT_MANIFEST_VERSION
            );
        }
        normalized.recipient_public_key = Some(key.to_owned());
        normalized.consented_at = Some(Some(consented.to_owned()));
    }
    if let Some(mib) = normalized.max_disk_mib {
        normalized.max_disk_mib = Some(mib.clamp(16, 4096));
    }
    if let Some(ref kws) = normalized.blocked_keywords {
        normalized.blocked_keywords = Some(validate_blocked_keywords(kws)?);
    }
    Ok(normalized)
}

/// 向守护进程写入 `trace_capture` 增量配置补丁。
pub fn update_trace_capture_config(endpoint: &str, patch: &TraceCaptureConfigPatch) -> Result<()> {
    let validated = validate_and_build_trace_patch(patch)?;
    let _ = ipc::call_rpc(
        endpoint,
        &json!({"type": "update_config", "patch": {"trace_capture": validated}}),
        IPC_MEDIUM,
    )
    .map_err(anyhow::Error::new)?;
    Ok(())
}

/// 解析 `get_trace_status` / `flush_trace_now` / `clear_trace_data` 响应中的 `TraceStatus`。
pub(crate) fn parse_trace_status_resp(resp: &Value) -> Result<TraceStatus> {
    if resp["ok"].as_bool() == Some(false) {
        let err = resp["error"].as_str().unwrap_or("查询加密诊断采集状态失败");
        bail!("{err}");
    }
    let val = if resp.get("status").is_some() { &resp["status"] } else { resp };
    serde_json::from_value(val.clone()).map_err(|e| anyhow!("解析 TraceStatus 失败: {e}"))
}

/// 解析 `validate_trace_public_key` 响应中的 `TraceKeyInfo`。
pub(crate) fn parse_trace_key_info_resp(resp: &Value) -> Result<TraceKeyInfo> {
    if resp["ok"].as_bool() == Some(false) {
        let err = resp["error"].as_str().unwrap_or("OpenPGP 公钥校验失败");
        bail!("{err}");
    }
    let val = if resp.get("key_info").is_some() { &resp["key_info"] } else { resp };
    serde_json::from_value(val.clone()).map_err(|e| anyhow!("解析 TraceKeyInfo 失败: {e}"))
}
