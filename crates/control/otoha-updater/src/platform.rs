//! 平台标识与内建自更新能力探测门面。
//!
//! 职责：向目录筛选、匿名心跳与设置归一化提供规范 OS/架构标识，并将自更新开关委托给 [`crate::install::current_installer`]。
//! 边界：不直接编写平台安装判断，遵循薄 `platform/` 适配缝约定。
//!
//! 许可证：GPL-3.0-or-later

/// 返回当前协议约定的操作系统标识（Linux 返回 `"linux"`）。
pub fn current_os() -> &'static str {
    #[cfg(target_os = "linux")]
    {
        "linux"
    }
    #[cfg(not(target_os = "linux"))]
    {
        std::env::consts::OS
    }
}

/// 返回当前协议约定的 CPU 架构标识（`"x86_64"` 或 `"aarch64"`）。
pub fn current_arch() -> &'static str {
    #[cfg(target_arch = "x86_64")]
    {
        "x86_64"
    }
    #[cfg(target_arch = "aarch64")]
    {
        "aarch64"
    }
    #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
    {
        std::env::consts::ARCH
    }
}

/// 返回当前安装环境是否允许自动下载并执行便携程序本体原子升级。
pub fn can_auto_update_app() -> bool {
    crate::install::current_installer().can_auto_update()
}

/// 返回当前平台不支持内建自动更新时的升级引导文案。
pub fn unsupported_update_hint() -> String {
    crate::install::current_installer().unsupported_update_hint()
}

/// 返回 Linux 通用便携安装脚本升级命令提示。
pub fn linux_upgrade_command_hint() -> &'static str {
    "curl -fsSL https://dl.otoha.madoromi.dev/install.sh | sh"
}
