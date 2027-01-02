//! 便携程序包安装与原子槽位升级入口及跨平台 `BundleInstaller` 适配缝。
//!
//! 职责：对外暴露统一数据结构（`ApplyBundleOptions`/`ApplyBundleOutcome`/`InstallManifest`）与 `BundleInstaller` trait，
//! 将操作系统差异收口至 `install/platform/{linux,unsupported}.rs`。
//! 边界：本模块不含网络下载逻辑，仅负责对已验签本地便携包执行安全解压、插件同步、槽位切换与回滚。
//!
//! 许可证：GPL-3.0-or-later

#[cfg(unix)]
pub mod archive;
#[cfg(unix)]
pub(crate) mod delegate;
#[cfg(unix)]
pub(crate) mod fcitx5_addon;
mod platform;
#[cfg(unix)]
pub(crate) mod slot;
#[cfg(all(test, unix))]
mod tests;

use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// 安装模式偏好（控制系统 Fcitx5 插件目录 vs 纯用户态目录）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallModePref {
    /// 升级时沿用 `install-manifest.json`；全新安装时优先 `system_addon`，失败回退 `user_only`。
    Auto,
    /// 强制系统 Fcitx5 插件目录模式。
    System,
    /// 强制纯用户态模式（`~/.otoha/fcitx5` + `environment.d`）。
    User,
}

/// 统一便携包落盘与原子升级选项。
#[derive(Debug, Clone)]
pub struct ApplyBundleOptions {
    /// 待安装的 `.tar.gz` 路径（与 `staged_dir` 二选一）。
    pub archive_path: Option<PathBuf>,
    /// 已安全解压并展开根目录的临时暂存目录（用于新版 `otohactl` 自举委托）。
    pub staged_dir: Option<PathBuf>,
    /// 目标发布版本号（如 `0.5.0`）。
    pub version: String,
    /// 可选：强制校验归档 SHA-256（64 位小写十六进制）。
    pub expected_sha256: Option<String>,
    /// 可选：强制校验归档字节大小。
    pub expected_size_bytes: Option<u64>,
    /// Fcitx5 插件安装模式偏好。
    pub mode: InstallModePref,
    /// 是否由桌面 GUI 触发（提权优先调用 `pkexec`）。
    pub gui: bool,
    /// 是否为首次引导安装模式（无旧清单时允许全新落盘，提权拒绝自动回退 `user_only`）。
    pub bootstrap: bool,
    /// 升级完成后是否自动拉起新版 `otoha-studio`。
    pub relaunch_studio: bool,
    /// 是否跳过后台守护进程重启与 5 秒健康检查。
    pub skip_service_restart: bool,
    /// 本地守护进程 IPC 端点地址（用于健康检查）。
    pub endpoint: String,
    /// 可选：覆盖命令软链暴露目录（默认 `~/.local/bin`）。
    pub bin_dir: Option<PathBuf>,
}

/// 便携包落盘或原子升级执行结果摘要。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApplyBundleOutcome {
    /// 已部署的目标版本号。
    pub version: String,
    /// 最终生效的安装模式（`system_addon` 或 `user_only`）。
    pub install_mode: String,
    /// 生效的 Fcitx5 插件目录路径。
    pub fcitx5_addon_dir: String,
    /// 本次部署是否实际更新了任意 `.so` 插件。
    pub addon_updated: bool,
    /// 本次实际发生变更并同步的插件文件名列表。
    pub updated_addons: Vec<String>,
    /// 是否需要用户注销重登以使 `environment.d` 生效。
    pub need_relogin: bool,
    /// 面向终端用户展示的简体中文结果摘要。
    pub message: String,
}

/// 自托管便携安装清单（落盘于 `<OTOHA_HOME>/install-manifest.json`）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstallManifest {
    /// 清单结构版本号（当前为 `1`）。
    pub schema_version: u32,
    /// 当前安装模式（`system_addon` 或 `user_only`）。
    pub install_mode: String,
    /// 当前活跃槽位版本号。
    pub current_version: String,
    /// 当前 Fcitx5 插件安装目录路径。
    #[serde(default)]
    pub fcitx5_addon_dir: Option<String>,
    /// 最近一次更新完成时间（RFC3339）。
    #[serde(default)]
    pub updated_at: String,
}

/// 平台便携程序包安装与原子槽位升级适配缝（主仓仅内置 Linux 与非支持平台回退实现）。
pub trait BundleInstaller: Send + Sync {
    /// 返回当前安装环境是否允许内建程序自动下载与原子升级。
    fn can_auto_update(&self) -> bool;

    /// 返回当前平台不支持内建自动更新时的升级引导文案。
    fn unsupported_update_hint(&self) -> String;

    /// 执行便携程序包的校验、安全解压、插件提权差分同步、槽位切换、5 秒健康检查与失败回滚。
    fn apply_bundle(&self, opts: &ApplyBundleOptions) -> Result<ApplyBundleOutcome>;
}

/// 返回当前目标操作系统对应的全局静态 [`BundleInstaller`] 实例。
pub fn current_installer() -> &'static dyn BundleInstaller {
    platform::current_installer()
}

/// 通过当前平台安装器执行便携程序包安装或原子升级。
pub fn apply_bundle(opts: &ApplyBundleOptions) -> Result<ApplyBundleOutcome> {
    current_installer().apply_bundle(opts)
}

/// 兼容旧调用名的便携包安装入口（等价于 [`apply_bundle`]）。
pub fn apply_linux_bundle(opts: &ApplyBundleOptions) -> Result<ApplyBundleOutcome> {
    apply_bundle(opts)
}

/// 返回自托管安装根目录（优先 `OTOHA_HOME`，否则 `~/.otoha`）。
#[cfg(unix)]
pub fn otoha_home_dir() -> Option<PathBuf> {
    crate::portable::otoha_home_dir()
}
