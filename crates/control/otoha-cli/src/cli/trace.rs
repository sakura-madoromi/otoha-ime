//! `otohactl trace` 本地 OpenPGP 加密输入诊断语料采集子命令处理模块。
//!
//! 职责：校验 OpenPGP 接收方公钥并经本机 IPC 开关、落盘或清除加密诊断密文。
//! 边界：严格离线，不依赖外部日期库或网络传输。
//!
//! 许可证：GPL-3.0-or-later

use super::{
    OutputMode, TraceCmd,
    dispatch::{RPC_MEDIUM, RPC_SHORT, read_stdin_string},
    emit_result,
};
use crate::{
    error::{CtlError, CtlResult},
    ipc::call_rpc,
};
use otoha_protocol::types::TRACE_CONSENT_MANIFEST_VERSION;
use serde_json::json;
use std::fs;

pub(super) fn handle_trace(ep: &str, mode: OutputMode, action: TraceCmd) -> CtlResult<()> {
    match action {
        TraceCmd::Status => {
            let val = call_rpc(ep, &json!({"type": "get_trace_status"}), RPC_SHORT)?;
            emit_result(mode, &val, None);
            Ok(())
        }
        TraceCmd::ValidateKey { file, stdin } => {
            let armored = if stdin {
                read_stdin_string()?
            } else if let Some(path) = file {
                fs::read_to_string(&path)
                    .map_err(|e| CtlError::invalid_argument(format!("读取公钥文件失败：{e}")))?
            } else {
                return Err(CtlError::invalid_argument(
                    "请提供 --file <PATH> 或 --stdin",
                ));
            };
            let val = call_rpc(
                ep,
                &json!({"type": "validate_trace_public_key", "armored_key": armored}),
                RPC_SHORT,
            )?;
            emit_result(mode, &val, None);
            Ok(())
        }
        TraceCmd::Enable { pubkey_file } => {
            let armored = fs::read_to_string(&pubkey_file)
                .map_err(|e| CtlError::invalid_argument(format!("读取公钥文件失败：{e}")))?;
            let _ = call_rpc(
                ep,
                &json!({"type": "validate_trace_public_key", "armored_key": armored}),
                RPC_SHORT,
            )?;
            let now_secs = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let now_rfc3339 = format_rfc3339_utc(now_secs);
            let val = call_rpc(
                ep,
                &json!({
                    "type": "update_config",
                    "patch": {
                        "trace_capture": {
                            "enabled": true,
                            "recipient_public_key": armored,
                            "consent_manifest_version": TRACE_CONSENT_MANIFEST_VERSION,
                            "consented_at": now_rfc3339,
                        }
                    }
                }),
                RPC_MEDIUM,
            )?;
            emit_result(mode, &val, Some("已启用 OpenPGP 加密诊断语料采集"));
            Ok(())
        }
        TraceCmd::Disable { discard_buffer } => {
            let val = call_rpc(
                ep,
                &json!({
                    "type": "update_config",
                    "patch": { "trace_capture": { "enabled": false, "discard_buffer": discard_buffer } }
                }),
                RPC_MEDIUM,
            )?;
            emit_result(mode, &val, Some("已关闭加密诊断语料采集"));
            Ok(())
        }
        TraceCmd::Flush => {
            let val = call_rpc(ep, &json!({"type": "flush_trace_now"}), RPC_MEDIUM)?;
            emit_result(mode, &val, Some("已立即加密落盘当前诊断缓冲"));
            Ok(())
        }
        TraceCmd::Clear { yes } => {
            if !yes && !mode.is_machine() {
                return Err(CtlError::invalid_argument(
                    "物理删除全部密文文件不可逆，请追加 --yes 确认",
                ));
            }
            let val = call_rpc(ep, &json!({"type": "clear_trace_data"}), RPC_MEDIUM)?;
            emit_result(mode, &val, Some("已物理删除全部加密诊断密文文件"));
            Ok(())
        }
    }
}

/// 将 Unix 秒级时间戳格式化为 RFC3339 UTC 字符串（零外部日期库依赖，Howard Hinnant 算法）。
fn format_rfc3339_utc(unix_secs: u64) -> String {
    let days = (unix_secs / 86_400) as i64;
    let rem = unix_secs % 86_400;
    let hour = rem / 3_600;
    let minute = (rem % 3_600) / 60;
    let second = rem % 60;

    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let mut year = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    if month <= 2 {
        year += 1;
    }
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

#[cfg(test)]
mod tests {
    use super::format_rfc3339_utc;

    #[test]
    fn format_rfc3339_utc_handles_epoch_leap_day_and_modern_dates() {
        assert_eq!(format_rfc3339_utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(format_rfc3339_utc(1_709_164_800), "2024-02-29T00:00:00Z");
        assert_eq!(format_rfc3339_utc(1_709_251_199), "2024-02-29T23:59:59Z");
        assert_eq!(format_rfc3339_utc(1_766_016_000), "2025-12-18T00:00:00Z");
    }
}
