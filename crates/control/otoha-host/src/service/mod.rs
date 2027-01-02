//! `otoha-runtime` 生命周期管理、自动拉起重试与跨平台服务编排入口。
//!
//! 职责：对外暴露零 `#[cfg(target_os)]` 的服务启停、重启、安装、体检与二进制定位函数，底层统一委托 [`crate::platform::current_host`]。
//! 边界：不直接调用系统服务命令或读取 `/proc`；Linux 专用实现拆分在 `systemd`/`locate`/`fcitx5_probe`/`doctor` 子模块中。
//!
//! 许可证：GPL-3.0-or-later

#[cfg(target_os = "linux")]
pub(crate) mod doctor;
#[cfg(target_os = "linux")]
pub(crate) mod fcitx5_probe;
#[cfg(target_os = "linux")]
pub(crate) mod locate;
#[cfg(target_os = "linux")]
pub(crate) mod systemd;

/// Linux 平台服务与 Fcitx5 探测兼容导出层（保留既有 `service::linux::*` 路径兼容）。
#[cfg(target_os = "linux")]
pub mod linux {
    pub use super::doctor::collect_linux_fcitx5_doctor_checks;
    pub use super::fcitx5_probe::{
        Fcitx5ProcInfo, find_fcitx5_pid, inspect_fcitx5_process, reload_fcitx5_frontend,
    };
    pub use super::locate::{command_in_path, is_executable_file, locate_bin, locate_runtime_bin};
    pub use super::systemd::{
        WORKER_UNIT, install_services, query_status, restart_via_systemd, spawn_worker,
        stop_via_systemd, uninstall_services,
    };
}

use crate::{ipc, notify, platform};
use anyhow::{Result, bail};
use otoha_protocol::paths::env_flag_enabled;
pub use otoha_protocol::types::{DEFAULT_UPDATE_POLL_INTERVAL_SECS, ServiceStatus};
use serde::{Deserialize, Serialize};
use std::{path::PathBuf, time::Duration};

/// 自动拉起失败触发桌面告警通知的连续失败次数阈值。
pub const AUTOSTART_NOTIFY_FAILURE_THRESHOLD: u32 = 3;
/// 单次 `ensure_runtime` 调用允许的最大连续拉起尝试次数。
pub const AUTOSTART_MAX_ATTEMPTS: u32 = AUTOSTART_NOTIFY_FAILURE_THRESHOLD + 1;

/// 自动拉起守护进程的结果枚举，供 CLI 与 GUI 判断在线态或告警态。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum BootstrapOutcome {
    /// 目标端点上的守护进程已在线，无需重复拉起。
    AlreadyOnline,
    /// 经由若干次尝试后成功拉起并确认套接字就绪。
    Started {
        /// 最终成功时已执行的尝试次数（从 1 开始）。
        attempts: u32,
    },
    /// 超出最大尝试次数仍未就绪，且已按冷却策略触发桌面告警通知。
    FailedNotified {
        /// 累计失败次数。
        failures: u32,
        /// 最后一次尝试失败的错误摘要。
        last_error: String,
    },
}

/// 返回当前可用的 `otohactl` 可执行文件路径字符串（若当前进程自身即 `otohactl` 则直接返回自身路径）。
pub fn current_ctl_bin_string() -> String {
    if let Ok(exe) = std::env::current_exe()
        && exe
            .file_stem()
            .and_then(|s| s.to_str())
            .is_some_and(|s| s.eq_ignore_ascii_case("otohactl"))
    {
        return exe.to_string_lossy().to_string();
    }
    locate_ctl_bin().to_string_lossy().to_string()
}

/// 统一按平台优先级定位 Otoha 同组可执行文件（支持可选环境变量覆盖、便携软链、兄弟程序与 `PATH`）。
pub fn locate_bin(name: &str, env_override: Option<&str>) -> Result<PathBuf> {
    platform::current_host().locate_bin(name, env_override)
}

/// 定位 `otoha-runtime` 可执行文件路径（支持 `OTOHA_RUNTIME_BIN` 覆盖）。
pub fn locate_runtime_bin() -> Result<PathBuf> {
    locate_bin("otoha-runtime", Some("OTOHA_RUNTIME_BIN"))
}

/// 定位 `otohactl` 可执行文件路径（查找失败时回退裸命令名）。
pub fn locate_ctl_bin() -> PathBuf {
    locate_bin("otohactl", Some("OTOHA_CTL_BIN")).unwrap_or_else(|_| {
        PathBuf::from(if cfg!(windows) {
            "otohactl.exe"
        } else {
            "otohactl"
        })
    })
}

/// 判断给定外部命令是否存在于 `PATH` 中且具备可执行权限（不依赖外部 `which`）。
pub fn command_in_path(name: &str) -> bool {
    platform::current_host().command_in_path(name)
}

/// 通过当前平台宿主拉起本地 `otoha-runtime` 守护进程并等待 `endpoint` 就绪。
pub fn spawn_platform_worker(endpoint: &str) -> Result<()> {
    platform::current_host().spawn_worker(endpoint)
}

/// 停止指定端点上的 `otoha-runtime` 守护进程（优先交由平台服务管理器，未托管时回退 IPC `shutdown`）。
pub fn stop_runtime(endpoint: &str) -> Result<String> {
    if let Ok(Some(msg)) = platform::current_host().stop_via_manager(endpoint) {
        return Ok(msg);
    }

    if ipc::get_status(endpoint).is_err() {
        return Ok("otoha-runtime 当前未运行".to_owned());
    }
    let _ = ipc::shutdown_worker(endpoint);
    for _ in 0..30 {
        std::thread::sleep(Duration::from_millis(80));
        if ipc::get_status(endpoint).is_err() {
            return Ok("已平滑停止 otoha-runtime 后台服务".to_owned());
        }
    }
    bail!("已发送停止指令，但 otoha-runtime 未在超时前退出")
}

/// 重启指定端点上的 `otoha-runtime` 守护进程（优先平台服务管理器，未托管时回退 IPC 停止并重新拉起）。
pub fn restart_runtime(endpoint: &str) -> Result<String> {
    if let Ok(Some(msg)) = platform::current_host().restart_via_manager(endpoint) {
        return Ok(msg);
    }

    if ipc::get_status(endpoint).is_ok() {
        let _ = ipc::shutdown_worker(endpoint);
        for _ in 0..25 {
            std::thread::sleep(Duration::from_millis(80));
            if ipc::get_status(endpoint).is_err() {
                break;
            }
        }
    }
    spawn_platform_worker(endpoint)?;
    Ok("已重新拉起本地 otoha-runtime 后台服务".to_owned())
}

/// 带上限重试与失败通知回调的通用拉起编排函数（无全局副作用，便于确定性单测）。
pub fn ensure_runtime_with_retries<P, L, N, S>(
    max_attempts: u32,
    mut is_online: P,
    mut launch_once: L,
    mut on_notify_failed: N,
    mut sleep_fn: S,
) -> BootstrapOutcome
where
    P: FnMut() -> bool,
    L: FnMut() -> Result<()>,
    N: FnMut(u32, &str),
    S: FnMut(Duration),
{
    if is_online() {
        return BootstrapOutcome::AlreadyOnline;
    }

    let mut failures = 0u32;
    let mut last_error = String::new();
    for attempt in 1..=max_attempts {
        match launch_once() {
            Ok(()) => return BootstrapOutcome::Started { attempts: attempt },
            Err(err) => {
                failures += 1;
                last_error = err.to_string();
                if is_online() {
                    return BootstrapOutcome::Started { attempts: attempt };
                }
                if attempt < max_attempts {
                    sleep_fn(Duration::from_secs(1));
                }
            }
        }
    }

    if failures > AUTOSTART_NOTIFY_FAILURE_THRESHOLD {
        on_notify_failed(failures, &last_error);
    }
    BootstrapOutcome::FailedNotified {
        failures,
        last_error,
    }
}

/// 确保目标端点上的 `otoha-runtime` 处于在线状态；离线时按上限自动拉起并在连续失败后发送桌面告警。
///
/// 环境变量 `OTOHA_NO_AUTOSTART=1` 时直接返回 [`BootstrapOutcome::AlreadyOnline`] 跳过拉起。
pub fn ensure_runtime(endpoint: &str, quiet_notify: bool) -> BootstrapOutcome {
    if env_flag_enabled("OTOHA_NO_AUTOSTART") {
        return BootstrapOutcome::AlreadyOnline;
    }
    if ipc::get_status(endpoint).is_ok() {
        return BootstrapOutcome::AlreadyOnline;
    }
    ensure_runtime_with_retries(
        AUTOSTART_MAX_ATTEMPTS,
        || ipc::get_status(endpoint).is_ok(),
        || spawn_platform_worker(endpoint),
        |failures, err| {
            if !quiet_notify {
                notify::send_autostart_failure_notification(failures, err);
            }
        },
        std::thread::sleep,
    )
}

/// 基于已知守护进程在线状态构建当前平台 [`ServiceStatus`] 摘要（不重复发起 IPC 探测）。
pub fn query_service_status_with_online(runtime_online: bool) -> ServiceStatus {
    platform::current_host().query_service_status(runtime_online)
}

/// 探测指定端点在线状态并返回完整的平台 [`ServiceStatus`] 摘要。
pub fn query_service_status(endpoint: &str) -> ServiceStatus {
    let runtime_online = ipc::get_status(endpoint).is_ok();
    query_service_status_with_online(runtime_online)
}

/// 注册并启用当前平台的用户级守护进程托管服务。
pub fn install_services() -> Result<String> {
    platform::current_host().install_services()
}

/// 停用并清理当前平台的用户级守护进程托管服务。
pub fn uninstall_services() -> Result<String> {
    platform::current_host().uninstall_services()
}

/// 重载或冷重启当前平台的输入法前端（`restart_for_so` 为 `true` 时用于使新 `.so` 生效）。
pub fn reload_frontend(restart_for_so: bool) -> Result<String> {
    platform::current_host().reload_frontend(restart_for_so)
}

/// 采集当前平台输入法前端专项体检条目列表（供 `otohactl doctor` 聚合展示）。
pub fn collect_frontend_doctor_checks() -> Vec<serde_json::Value> {
    platform::current_host().collect_frontend_doctor_checks()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn bootstrap_skips_when_already_online() {
        let launches = Cell::new(0u32);
        let notifies = Cell::new(0u32);
        let outcome = ensure_runtime_with_retries(
            AUTOSTART_MAX_ATTEMPTS,
            || true,
            || {
                launches.set(launches.get() + 1);
                Ok(())
            },
            |_, _| notifies.set(notifies.get() + 1),
            |_| {},
        );
        assert_eq!(outcome, BootstrapOutcome::AlreadyOnline);
        assert_eq!(launches.get(), 0);
        assert_eq!(notifies.get(), 0);
    }

    #[test]
    fn bootstrap_recovers_on_fourth_attempt_without_notify() {
        let launches = Cell::new(0u32);
        let notifies = Cell::new(0u32);
        let outcome = ensure_runtime_with_retries(
            AUTOSTART_MAX_ATTEMPTS,
            || false,
            || {
                let n = launches.get() + 1;
                launches.set(n);
                if n < 4 {
                    bail!("启动超时 #{n}")
                }
                Ok(())
            },
            |_, _| notifies.set(notifies.get() + 1),
            |_| {},
        );
        assert_eq!(outcome, BootstrapOutcome::Started { attempts: 4 });
        assert_eq!(notifies.get(), 0);
    }

    #[test]
    fn bootstrap_notifies_after_more_than_three_failures() {
        let notifies = Cell::new(0u32);
        let outcome = ensure_runtime_with_retries(
            AUTOSTART_MAX_ATTEMPTS,
            || false,
            || bail!("找不到二进制"),
            |f, _| {
                assert_eq!(f, 4);
                notifies.set(notifies.get() + 1);
            },
            |_| {},
        );
        assert_eq!(
            outcome,
            BootstrapOutcome::FailedNotified {
                failures: 4,
                last_error: "找不到二进制".to_owned()
            }
        );
        assert_eq!(notifies.get(), 1);
    }
}
