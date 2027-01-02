//! `otohactl service` 后台服务与前端托管子命令处理模块。
//!
//! 职责：将 `ensure`/`start`/`stop`/`restart`/`status`/`install`/`uninstall`/`reload-frontend` 委托给 `otoha-host`。
//! 边界：不直接操作 `systemd` 或进程信号，所有平台差异均收口在 `otoha-host`。
//!
//! 许可证：GPL-3.0-or-later

use super::{OutputMode, ServiceCmd, emit_result};
use crate::{
    error::{CtlError, CtlResult},
    ipc,
    service::{self, BootstrapOutcome},
};
use serde_json::json;

pub(super) fn handle_service(ep: &str, mode: OutputMode, action: ServiceCmd) -> CtlResult<()> {
    match action {
        ServiceCmd::Ensure { quiet } => {
            let outcome = service::ensure_runtime(ep, quiet);
            let ok = !matches!(outcome, BootstrapOutcome::FailedNotified { .. });
            let val = json!({
                "ok": ok,
                "result": outcome,
                "service": service::query_service_status(ep),
            });
            if !ok {
                return Err(CtlError::runtime_offline(
                    val["result"]["last_error"]
                        .as_str()
                        .unwrap_or("无法拉起 otoha-runtime"),
                ));
            }
            emit_result(mode, &val, None);
            Ok(())
        }
        ServiceCmd::Start => {
            if ipc::get_status(ep).is_err() {
                service::spawn_platform_worker(ep).map_err(CtlError::from_anyhow)?;
            }
            let st = service::query_service_status(ep);
            emit_result(
                mode,
                &json!({"ok": true, "message": "otoha-runtime 已就绪", "service": st}),
                Some("otoha-runtime 已就绪"),
            );
            Ok(())
        }
        ServiceCmd::Stop => {
            let msg = service::stop_runtime(ep).map_err(CtlError::from_anyhow)?;
            let st = service::query_service_status(ep);
            emit_result(
                mode,
                &json!({"ok": true, "message": msg, "service": st}),
                Some(&msg),
            );
            Ok(())
        }
        ServiceCmd::Restart => {
            let msg = service::restart_runtime(ep).map_err(CtlError::from_anyhow)?;
            let st = service::query_service_status(ep);
            emit_result(
                mode,
                &json!({"ok": true, "message": msg, "service": st}),
                Some(&msg),
            );
            Ok(())
        }
        ServiceCmd::Status => {
            let st = service::query_service_status(ep);
            emit_result(mode, &json!({"ok": true, "service": st}), None);
            Ok(())
        }
        ServiceCmd::Install => {
            let msg = service::install_services().map_err(CtlError::from_anyhow)?;
            let st = service::query_service_status(ep);
            emit_result(
                mode,
                &json!({"ok": true, "message": msg, "service": st}),
                Some(&msg),
            );
            Ok(())
        }
        ServiceCmd::Uninstall => {
            let msg = service::uninstall_services().map_err(CtlError::from_anyhow)?;
            let st = service::query_service_status(ep);
            emit_result(
                mode,
                &json!({"ok": true, "message": msg, "service": st}),
                Some(&msg),
            );
            Ok(())
        }
        ServiceCmd::ReloadFrontend { restart } => {
            let msg = service::reload_frontend(restart).map_err(CtlError::from_anyhow)?;
            emit_result(mode, &json!({"ok": true, "message": msg}), Some(&msg));
            Ok(())
        }
    }
}
