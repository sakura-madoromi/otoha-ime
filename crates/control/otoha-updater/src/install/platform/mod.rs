//! 便携程序包安装器平台分流模块（单点 `#[cfg(target_os)]` 路由）。
//!
//! 职责：按目标操作系统选择 `LinuxBundleInstaller` 或 `UnsupportedBundleInstaller`。
//! 边界：主仓仅维护 `linux.rs` 与 `unsupported.rs`；社区分支按 `docs/PLATFORM_PORTING.md` 独立扩展。
//!
//! 许可证：GPL-3.0-or-later

#[cfg(target_os = "linux")]
mod linux;
#[cfg(not(target_os = "linux"))]
mod unsupported;

use super::BundleInstaller;

pub(super) fn current_installer() -> &'static dyn BundleInstaller {
    #[cfg(target_os = "linux")]
    {
        &linux::LINUX_INSTALLER
    }
    #[cfg(not(target_os = "linux"))]
    {
        &unsupported::UNSUPPORTED_INSTALLER
    }
}
