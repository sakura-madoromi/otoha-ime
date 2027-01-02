//! Linux 平台 `PlatformHost` 与 `ServiceHost` 适配实现。
//!
//! 职责：将平台抽象接口桥接至 `service::{systemd, locate, fcitx5_probe, doctor}` 与 freedesktop 桌面通知。
//! 边界：本文件保持薄适配壳，不包含复杂探测或 systemd 业务逻辑。
//!
//! 许可证：GPL-3.0-or-later

use crate::{
    platform::{PlatformHost, ServiceHost},
    service::{doctor, fcitx5_probe, locate, systemd},
};
use anyhow::Result;
use otoha_protocol::types::ServiceStatus;
use std::{
    path::PathBuf,
    process::{Command, Stdio},
};

/// Linux 官方平台宿主机实现（`systemd --user` + Fcitx5 + freedesktop 通知）。
pub(super) struct LinuxHost;

pub(super) static LINUX_HOST: LinuxHost = LinuxHost;

impl ServiceHost for LinuxHost {
    fn spawn_worker(&self, endpoint: &str) -> Result<()> {
        systemd::spawn_worker(endpoint)
    }

    fn stop_via_manager(&self, endpoint: &str) -> Result<Option<String>> {
        systemd::stop_via_systemd(endpoint)
    }

    fn restart_via_manager(&self, endpoint: &str) -> Result<Option<String>> {
        systemd::restart_via_systemd(endpoint)
    }

    fn query_service_status(&self, runtime_online: bool) -> ServiceStatus {
        systemd::query_status(runtime_online)
    }

    fn install_services(&self) -> Result<String> {
        systemd::install_services()
    }

    fn uninstall_services(&self) -> Result<String> {
        systemd::uninstall_services()
    }

    fn reload_frontend(&self, restart_for_so: bool) -> Result<String> {
        fcitx5_probe::reload_fcitx5_frontend(restart_for_so)
    }
}

impl PlatformHost for LinuxHost {
    fn platform_name(&self) -> &'static str {
        "linux"
    }

    fn locate_bin(&self, name: &str, env_override: Option<&str>) -> Result<PathBuf> {
        locate::locate_bin(name, env_override)
    }

    fn command_in_path(&self, name: &str) -> bool {
        locate::command_in_path(name)
    }

    fn collect_frontend_doctor_checks(&self) -> Vec<serde_json::Value> {
        doctor::collect_linux_fcitx5_doctor_checks()
    }

    fn send_desktop_notification(&self, title: &str, body: &str, urgent: bool) {
        let urgency = if urgent { "critical" } else { "normal" };
        let notify_ok = Command::new("notify-send")
            .args([
                "-a",
                "Otoha 音羽输入法",
                "-i",
                "otoha-studio",
                "-u",
                urgency,
                title,
                body,
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success());

        if !notify_ok {
            let _ = Command::new("busctl")
                .args([
                    "--user",
                    "call",
                    "org.freedesktop.Notifications",
                    "/org/freedesktop/Notifications",
                    "org.freedesktop.Notifications",
                    "Notify",
                    "susssasa{sv}i",
                    "Otoha 音羽输入法",
                    "0",
                    "otoha-studio",
                    title,
                    body,
                    "0",
                    "0",
                    "8000",
                ])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }
}
