//! 跨平台宿主机环境与服务托管适配缝定义（`ServiceHost` / `PlatformHost`）。
//!
//! 职责：作为 `otoha-host` 唯一的平台条件编译分流点，将所有 OS 差异收口到独立平台实现文件中。
//! 边界：主仓仅内置 `linux` 与 `unsupported` 实现；macOS / Windows 社区分支按 `docs/PLATFORM_PORTING.md` 新增独立文件并在此单点接入。
//!
//! 许可证：GPL-3.0-or-later

#[cfg(target_os = "linux")]
mod linux;
#[cfg(not(target_os = "linux"))]
mod unsupported;

use anyhow::Result;
use otoha_protocol::types::ServiceStatus;
use std::path::PathBuf;

/// 宿主机后台服务生命周期管理适配缝（由各操作系统独立实现）。
pub trait ServiceHost: Send + Sync {
    /// 拉起本地 `otoha-runtime`（优先走平台服务管理器，自定义端点或无服务总线时直接拉起独立进程）。
    fn spawn_worker(&self, endpoint: &str) -> Result<()>;

    /// 若受平台服务管理器托管则通过其停止；未托管时返回 `Ok(None)` 交由上层回退 IPC `shutdown`。
    fn stop_via_manager(&self, endpoint: &str) -> Result<Option<String>>;

    /// 若受平台服务管理器托管则通过其重启；未托管时返回 `Ok(None)` 交由上层回退 IPC 停止 + 重拉起。
    fn restart_via_manager(&self, endpoint: &str) -> Result<Option<String>>;

    /// 查询当前平台服务单元安装/启用状态及同组二进制路径摘要。
    fn query_service_status(&self, runtime_online: bool) -> ServiceStatus;

    /// 注册并启用用户级后台守护服务单元。
    fn install_services(&self) -> Result<String>;

    /// 停用并清理用户级后台守护服务单元。
    fn uninstall_services(&self) -> Result<String>;

    /// 重载或重启平台输入法前端（`restart_for_so` 为 `true` 时表示动态库变更需冷重启）。
    fn reload_frontend(&self, restart_for_so: bool) -> Result<String>;
}

/// 跨平台宿主机环境适配缝（聚合服务托管、二进制定位、前端体检与桌面通知能力）。
pub trait PlatformHost: ServiceHost {
    /// 返回协议约定的规范平台标识（如 `"linux"`）。
    fn platform_name(&self) -> &'static str;

    /// 按平台优先级定位 Otoha 同组可执行文件（支持可选环境变量覆盖）。
    fn locate_bin(&self, name: &str, env_override: Option<&str>) -> Result<PathBuf>;

    /// 检测外部命令是否存在于 `PATH` 中且具备可执行权限。
    fn command_in_path(&self, name: &str) -> bool;

    /// 采集当前平台输入法前端专项体检项（供 `otohactl doctor` 聚合展示）。
    fn collect_frontend_doctor_checks(&self) -> Vec<serde_json::Value>;

    /// 向用户桌面环境发送系统通知（平台或桌面不支持时静默忽略）。
    fn send_desktop_notification(&self, title: &str, body: &str, urgent: bool);
}

/// 返回当前目标操作系统对应的全局静态 [`PlatformHost`] 实例。
pub fn current_host() -> &'static dyn PlatformHost {
    #[cfg(target_os = "linux")]
    {
        &linux::LINUX_HOST
    }
    #[cfg(not(target_os = "linux"))]
    {
        &unsupported::UNSUPPORTED_HOST
    }
}
