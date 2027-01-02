//! 非官方支持操作系统的回退 `PlatformHost` 与 `ServiceHost` 实现。
//!
//! 职责：在非 Linux 平台提供安全的通用可执行文件查找回退与清晰的未支持错误提示，保证工作区可跨平台编译。
//! 边界：不执行平台特定系统服务注册或前端进程操控；社区分支可在同目录新增独立平台文件替代本回退。
//!
//! 许可证：GPL-3.0-or-later

use crate::{
    platform::{PlatformHost, ServiceHost},
    service::{DEFAULT_UPDATE_POLL_INTERVAL_SECS, current_ctl_bin_string, locate_runtime_bin},
};
use anyhow::{Result, bail};
use otoha_protocol::types::ServiceStatus;
use std::path::PathBuf;

/// 非 Linux 平台默认回退宿主机实现。
pub(super) struct UnsupportedHost;

pub(super) static UNSUPPORTED_HOST: UnsupportedHost = UnsupportedHost;

impl ServiceHost for UnsupportedHost {
    fn spawn_worker(&self, _endpoint: &str) -> Result<()> {
        bail!("当前操作系统暂不支持自动拉起 otoha-runtime（官方仅维护 Linux 平台）")
    }

    fn stop_via_manager(&self, _endpoint: &str) -> Result<Option<String>> {
        Ok(None)
    }

    fn restart_via_manager(&self, _endpoint: &str) -> Result<Option<String>> {
        Ok(None)
    }

    fn query_service_status(&self, runtime_online: bool) -> ServiceStatus {
        ServiceStatus {
            platform: std::env::consts::OS.to_owned(),
            manager: "none".to_owned(),
            runtime_online,
            runtime_service_installed: false,
            runtime_service_enabled: false,
            background_updater_active: false,
            update_poll_interval_secs: DEFAULT_UPDATE_POLL_INTERVAL_SECS,
            runtime_bin: locate_runtime_bin()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_else(|_| "otoha-runtime".to_owned()),
            ctl_bin: current_ctl_bin_string(),
        }
    }

    fn install_services(&self) -> Result<String> {
        bail!("当前操作系统暂不支持原生服务注册")
    }

    fn uninstall_services(&self) -> Result<String> {
        bail!("当前操作系统暂不支持原生服务卸载")
    }

    fn reload_frontend(&self, _restart_for_so: bool) -> Result<String> {
        Ok("当前平台无需执行 Linux Fcitx5 前端重载".to_owned())
    }
}

impl PlatformHost for UnsupportedHost {
    fn platform_name(&self) -> &'static str {
        std::env::consts::OS
    }

    fn locate_bin(&self, name: &str, env_override: Option<&str>) -> Result<PathBuf> {
        let bin_name = if cfg!(windows) && !name.ends_with(".exe") {
            format!("{name}.exe")
        } else {
            name.to_owned()
        };
        if let Some(var) = env_override
            && let Ok(env_bin) = std::env::var(var)
            && !env_bin.trim().is_empty()
        {
            return Ok(PathBuf::from(env_bin.trim()));
        }
        if let Some(home) = otoha_protocol::paths::otoha_home_dir() {
            let cand = home.join("current/bin").join(&bin_name);
            if cand.is_file() {
                return Ok(cand);
            }
        }
        if let Ok(exe) = std::env::current_exe()
            && let Some(dir) = exe.parent()
        {
            let adj = dir.join(&bin_name);
            if adj.is_file() {
                return Ok(adj);
            }
        }
        Ok(PathBuf::from(bin_name))
    }

    fn command_in_path(&self, name: &str) -> bool {
        let Some(path_var) = std::env::var_os("PATH") else {
            return false;
        };
        std::env::split_paths(&path_var).any(|dir| dir.join(name).is_file())
    }

    fn collect_frontend_doctor_checks(&self) -> Vec<serde_json::Value> {
        Vec::new()
    }

    fn send_desktop_notification(&self, _title: &str, _body: &str, _urgent: bool) {}
}
