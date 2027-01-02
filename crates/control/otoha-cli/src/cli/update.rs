//! `otohactl update` 在线更新、目录检查、便携升级与匿名遥测子命令处理模块。
//!
//! 职责：直接调用本地 `otoha-updater` 与 `install::apply_bundle`，彻底消除绕路守护进程的五级跳。
//! 边界：仅在用户显式完成联网同意后才发起 HTTPS 请求；修改更新偏好后同步写回离线守护进程配置镜像。
//!
//! 许可证：GPL-3.0-or-later

use super::{
    OutputMode, TelemetryCmd, UpdateCmd,
    dispatch::{
        block_on_updater, make_ipc_host, open_updater, read_stdin_json, updater_err_to_ctl,
    },
    emit_progress, emit_result,
};
use crate::{
    error::{CtlError, CtlResult},
    install::{self, ApplyBundleOptions, InstallModePref},
};
use otoha_protocol::types::{ConsentSubmission, UpdaterSettingsPatch};
use otoha_updater::poller::run_check_and_auto_apply;
use serde_json::json;
use std::path::PathBuf;

pub(super) fn handle_update(ep: &str, mode: OutputMode, action: UpdateCmd) -> CtlResult<()> {
    let upd = open_updater()?;
    let host = make_ipc_host(ep);

    match action {
        UpdateCmd::Status => {
            let val = json!({
                "type": "updater_status",
                "ok": true,
                "snapshot": upd.snapshot(),
            });
            emit_result(mode, &val, None);
            Ok(())
        }
        UpdateCmd::Consent {
            stdin,
            allow_check,
            allow_telemetry,
            auto_model,
            if_undecided,
        } => {
            if if_undecided && upd.is_consent_decided() {
                let val = json!({
                    "type": "updater_status",
                    "ok": true,
                    "snapshot": upd.snapshot(),
                });
                emit_result(mode, &val, Some("用户已完成联网授权决策，跳过覆盖"));
                return Ok(());
            }
            let consent: ConsentSubmission = if stdin {
                serde_json::from_value(read_stdin_json()?)
                    .map_err(|e| CtlError::invalid_argument(format!("解析授权 JSON 失败：{e}")))?
            } else {
                ConsentSubmission {
                    update_check_enabled: allow_check,
                    telemetry_enabled: allow_telemetry,
                    auto_update_model: auto_model,
                }
            };
            let snap = upd.submit_consent(consent).map_err(updater_err_to_ctl)?;
            host.sync_updater_config(&upd.current_updater_config());
            emit_result(
                mode,
                &json!({"type": "updater_submit_consent", "ok": true, "snapshot": snap}),
                Some("已保存联网更新授权偏好"),
            );
            Ok(())
        }
        UpdateCmd::Deny { if_undecided } => {
            if if_undecided && upd.is_consent_decided() {
                let val = json!({
                    "type": "updater_status",
                    "ok": true,
                    "snapshot": upd.snapshot(),
                });
                emit_result(mode, &val, Some("用户已完成联网授权决策，跳过覆盖"));
                return Ok(());
            }
            let snap = upd
                .submit_consent(ConsentSubmission {
                    update_check_enabled: false,
                    telemetry_enabled: false,
                    auto_update_model: Some(false),
                })
                .map_err(updater_err_to_ctl)?;
            host.sync_updater_config(&upd.current_updater_config());
            emit_result(
                mode,
                &json!({"type": "updater_submit_consent", "ok": true, "snapshot": snap}),
                Some("已切换至完全离线模式"),
            );
            Ok(())
        }
        UpdateCmd::Settings { stdin } => {
            if !stdin {
                return Err(CtlError::invalid_argument(
                    "请使用 --stdin 传入更新设置补丁 JSON",
                ));
            }
            let patch: UpdaterSettingsPatch = serde_json::from_value(read_stdin_json()?)
                .map_err(|e| CtlError::invalid_argument(format!("解析更新设置补丁失败：{e}")))?;
            let snap = upd.update_settings(patch).map_err(updater_err_to_ctl)?;
            host.sync_updater_config(&upd.current_updater_config());
            emit_result(
                mode,
                &json!({"type": "updater_update_settings", "ok": true, "snapshot": snap}),
                None,
            );
            Ok(())
        }
        UpdateCmd::Check => {
            let outcome = block_on_updater(run_check_and_auto_apply(
                &upd,
                &host,
                true,
                false,
                |ev| emit_progress(mode, &ev),
            ))?;
            let val = json!({
                "type": "updater_check_now",
                "ok": true,
                "skipped_no_consent": outcome.skipped_no_consent,
                "skipped_no_endpoint": outcome.skipped_no_endpoint,
                "telemetry_sent": outcome.telemetry_sent,
                "snapshot": upd.snapshot(),
            });
            emit_result(mode, &val, None);
            Ok(())
        }
        UpdateCmd::Run { force } => {
            let outcome = block_on_updater(run_check_and_auto_apply(
                &upd,
                &host,
                force,
                true,
                |ev| emit_progress(mode, &ev),
            ))?;
            let val = json!({
                "type": "updater_check_now",
                "ok": true,
                "skipped_no_consent": outcome.skipped_no_consent,
                "skipped_no_endpoint": outcome.skipped_no_endpoint,
                "telemetry_sent": outcome.telemetry_sent,
                "snapshot": upd.snapshot(),
            });
            emit_result(mode, &val, None);
            Ok(())
        }
        UpdateCmd::Progress => {
            let snap = upd.snapshot();
            let val = json!({
                "type": "updater_progress",
                "ok": true,
                "checking": snap.checking,
                "busy_task": snap.busy_task,
                "progress": upd.latest_progress(),
            });
            emit_result(mode, &val, None);
            Ok(())
        }
        UpdateCmd::Announcements => {
            let snap = upd.snapshot();
            emit_result(
                mode,
                &json!({
                    "ok": true,
                    "active_announcements": snap.active_announcements,
                    "all_matching_announcements": snap.all_matching_announcements,
                }),
                None,
            );
            Ok(())
        }
        UpdateCmd::DismissAnnouncement { id } => {
            let snap = upd.dismiss_announcement(&id).map_err(updater_err_to_ctl)?;
            emit_result(
                mode,
                &json!({"type": "updater_dismiss_announcement", "ok": true, "snapshot": snap}),
                None,
            );
            Ok(())
        }
        UpdateCmd::DownloadApp { version } => {
            let staged = block_on_updater(
                upd.download_app_installer(&version, |ev| emit_progress(mode, &ev)),
            )?;
            let val = json!({
                "type": "updater_download_app",
                "ok": true,
                "staged": staged,
                "snapshot": upd.snapshot(),
            });
            emit_result(mode, &val, None);
            Ok(())
        }
        UpdateCmd::Apply {
            version,
            relaunch_studio,
        } => {
            let ver = if let Some(v) = version {
                v
            } else {
                upd.snapshot()
                    .staged_app_update
                    .map(|s| s.version)
                    .ok_or_else(|| {
                        CtlError::invalid_argument("未指定版本号且当前没有已暂存的程序升级包")
                    })?
            };
            let prepared = upd
                .prepare_staged_app_update(&ver)
                .map_err(updater_err_to_ctl)?;
            let opts = ApplyBundleOptions {
                archive_path: Some(PathBuf::from(prepared.archive_path)),
                staged_dir: None,
                version: prepared.version,
                expected_sha256: Some(prepared.sha256),
                expected_size_bytes: Some(prepared.size_bytes),
                mode: InstallModePref::Auto,
                gui: false,
                bootstrap: false,
                relaunch_studio,
                skip_service_restart: false,
                endpoint: ep.to_owned(),
                bin_dir: None,
            };
            let outcome =
                install::apply_bundle(&opts).map_err(|e| CtlError::internal(format!("{e:#}")))?;
            let val = json!({
                "ok": true,
                "version": outcome.version,
                "message": outcome.message,
                "outcome": outcome,
            });
            emit_result(mode, &val, val["message"].as_str());
            Ok(())
        }
        UpdateCmd::Telemetry { action } => match action {
            TelemetryCmd::Status => {
                let snap = upd.snapshot();
                emit_result(
                    mode,
                    &json!({
                        "ok": true,
                        "telemetry_enabled": snap.settings.telemetry_enabled,
                        "client_id": snap.settings.client_id,
                        "last_telemetry_utc_day": snap.settings.last_telemetry_utc_day,
                    }),
                    None,
                );
                Ok(())
            }
            TelemetryCmd::Enable => {
                let snap = upd
                    .update_settings(UpdaterSettingsPatch {
                        telemetry_enabled: Some(true),
                        ..Default::default()
                    })
                    .map_err(updater_err_to_ctl)?;
                host.sync_updater_config(&upd.current_updater_config());
                if !snap.settings.telemetry_enabled {
                    return Err(CtlError::consent_required(
                        "开启匿名活跃统计前需先启用在线更新检测（请先运行 otohactl update consent --allow-check --allow-telemetry）",
                    ));
                }
                emit_result(
                    mode,
                    &json!({"type": "updater_update_settings", "ok": true, "snapshot": snap}),
                    Some("已开启每日一次 6 字段匿名活跃统计"),
                );
                Ok(())
            }
            TelemetryCmd::Disable => {
                let snap = upd
                    .update_settings(UpdaterSettingsPatch {
                        telemetry_enabled: Some(false),
                        ..Default::default()
                    })
                    .map_err(updater_err_to_ctl)?;
                host.sync_updater_config(&upd.current_updater_config());
                emit_result(
                    mode,
                    &json!({"type": "updater_update_settings", "ok": true, "snapshot": snap}),
                    Some("已关闭匿名活跃统计并清除本机随机 ID"),
                );
                Ok(())
            }
            TelemetryCmd::ResetId => {
                let snap = upd.reset_telemetry_id().map_err(updater_err_to_ctl)?;
                emit_result(
                    mode,
                    &json!({"type": "updater_reset_telemetry_id", "ok": true, "snapshot": snap}),
                    Some("已重置本机匿名随机 UUIDv4"),
                );
                Ok(())
            }
            TelemetryCmd::Preview => {
                let payload = upd.preview_telemetry_payload(&host.active_model_id());
                emit_result(
                    mode,
                    &json!({"type": "updater_preview_telemetry", "ok": true, "payload": payload}),
                    None,
                );
                Ok(())
            }
        },
    }
}
