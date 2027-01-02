//! 桌面宿主平台适配缝定义。
//!
//! 本模块将所有与操作系统桌面环境强耦合的能力收敛到 `DesktopHost` trait，
//! 确保 `data`、`shell` 与 `views` 层保持 100% 平台无关：
//! - 单实例锁抢占与二次启动唤醒转发（`ActivationCommand`）；
//! - 用户级开机自动最小化驻留入口同步；
//! - 受校验的外部 HTTPS 链接与本地目录打开；
//! - 系统托盘服务启动与状态热刷新（`TrayHandle`）。

#[cfg(target_os = "linux")]
pub mod linux;
#[cfg(target_os = "linux")]
mod linux_tray;
pub mod unsupported;

use std::path::{Path, PathBuf};

use anyhow::Result;
use async_channel::Sender;

use crate::data::{Route, StudioSnapshot};

/// 单实例唤醒或托盘交互发往主窗口壳层的调度命令。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActivationCommand {
    /// 展示并聚焦主窗口；若窗口已关闭则重新打开。
    Show,
    /// 展示主窗口并切换到指定一级视图标签。
    SwitchTab(Route),
    /// 仅在托盘驻留启动时忽略显式弹窗，不抢占前台焦点。
    IgnoreMinimized,
    /// 执行托盘触发的快捷控制动作。
    Tray(TrayAction),
    /// 显式退出整个 Studio 进程（含注销托盘与清理单实例 Socket）。
    Quit,
}

/// 托盘菜单内直接触发的配置或引擎快捷动作。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrayAction {
    /// 切换隐私无痕模式（ZDR）。
    TogglePrivacy,
    /// 切换神经整句推理总开关。
    ToggleEnabled,
    /// 切换未完音节续写预览开关。
    TogglePartialCompletion,
    /// 切换繁体中文输出开关。
    ToggleTraditional,
    /// 热切换指定输入方案（如 `full_pinyin`、`flypy`）。
    SwitchScheme(String),
    /// 切换指定本地模型包。
    SwitchModel(String),
    /// 重启后台 `otoha-runtime` 守护进程以对齐版本或恢复连接。
    RestartRuntime,
}

/// 单实例进程所有权守护句柄；离开作用域时自动清理对应资源。
pub trait InstanceGuard: Send {}

/// 系统托盘运行时句柄，用于在状态快照变化时刷新菜单与提示，并在退出时注销服务。
pub trait TrayHandle: Send + Sync {
    /// 以最新 `StudioSnapshot` 同步刷新托盘菜单勾选状态、方案/模型子菜单与提示文案。
    fn sync_snapshot(&self, snapshot: &StudioSnapshot);
    /// 显式注销托盘服务并释放后台线程。
    fn shutdown(&self);
}

/// 跨平台桌面宿主契约。
///
/// Linux 主仓实现位于 `platform::linux::LinuxDesktopHost`；
/// 其他系统默认回落至 `platform::unsupported::UnsupportedDesktopHost`，
/// 供 macOS / Windows 贡献者对照逐项扩展。
pub trait DesktopHost: Send + Sync {
    /// 尝试获取单实例所有权；若已有运行实例则向其发送 `initial_cmd` 并返回 `Ok(None)`。
    fn acquire_single_instance(
        &self,
        initial_cmd: ActivationCommand,
        cmd_tx: Sender<ActivationCommand>,
    ) -> Result<Option<Box<dyn InstanceGuard>>>;

    /// 同步当前用户级「开机自动最小化驻留系统托盘」自启入口。
    fn sync_autostart(&self, enabled: bool) -> Result<()>;

    /// 安全打开外部 `https://` 链接；拒绝非 HTTPS 协议或非法参数注入。
    fn open_external_url(&self, url: &str) -> Result<()>;

    /// 在系统文件管理器中打开已存在的本地目录。
    fn open_local_dir(&self, dir: &Path) -> Result<()>;

    /// 返回分享卡片默认导出目录（优先 `XDG_PICTURES_DIR` -> `~/Pictures` -> `~/Downloads` -> `$HOME`，拼接 `Otoha`）。
    fn share_card_dir(&self) -> Result<PathBuf> {
        default_share_card_dir()
    }

    /// 启动系统托盘图标与菜单，并把交互事件投递至 `cmd_tx`。
    fn spawn_tray(
        &self,
        initial_snapshot: StudioSnapshot,
        cmd_tx: Sender<ActivationCommand>,
    ) -> Result<Option<Box<dyn TrayHandle>>>;
}

/// 返回当前目标平台的默认桌面宿主实现。
pub fn default_host() -> Box<dyn DesktopHost> {
    #[cfg(target_os = "linux")]
    {
        Box::new(linux::LinuxDesktopHost::new())
    }
    #[cfg(not(target_os = "linux"))]
    {
        Box::new(unsupported::UnsupportedDesktopHost)
    }
}

/// 解析分享卡片默认导出目录：`XDG_PICTURES_DIR`（含 `user-dirs.dirs`）-> `~/Pictures` -> `~/Downloads` -> `$HOME`，再拼接 `Otoha`。
pub fn default_share_card_dir() -> Result<PathBuf> {
    let home = std::env::var("HOME")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from);
    let xdg_config = std::env::var("XDG_CONFIG_HOME")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from);
    let xdg_pictures = std::env::var("XDG_PICTURES_DIR")
        .ok()
        .filter(|s| !s.trim().is_empty());
    resolve_share_card_dir_with(home.as_deref(), xdg_config.as_deref(), xdg_pictures.as_deref())
}

/// 按给定环境变量解析分享卡片目录（供生产实现与单元测试共用）。
pub fn resolve_share_card_dir_with(
    home: Option<&Path>,
    xdg_config_home: Option<&Path>,
    xdg_pictures_env: Option<&str>,
) -> Result<PathBuf> {
    if let Some(raw) = xdg_pictures_env
        && let Some(p) = expand_xdg_dir_value(raw, home)
    {
        return Ok(p.join("Otoha"));
    }
    let cfg_dir = xdg_config_home
        .map(Path::to_path_buf)
        .or_else(|| home.map(|h| h.join(".config")));
    if let Some(user_dirs) = cfg_dir.map(|d| d.join("user-dirs.dirs"))
        && let Ok(content) = std::fs::read_to_string(user_dirs)
        && let Some(pic) = parse_xdg_user_dirs_pictures(&content, home)
    {
        return Ok(pic.join("Otoha"));
    }
    let Some(home_dir) = home else {
        anyhow::bail!("无法定位系统图片或下载目录（HOME 未设置）");
    };
    let pictures = home_dir.join("Pictures");
    if pictures.is_dir() {
        return Ok(pictures.join("Otoha"));
    }
    let downloads = home_dir.join("Downloads");
    if downloads.is_dir() {
        return Ok(downloads.join("Otoha"));
    }
    Ok(pictures.join("Otoha"))
}

/// 从 `~/.config/user-dirs.dirs` 内容中解析 `XDG_PICTURES_DIR`。
pub(crate) fn parse_xdg_user_dirs_pictures(content: &str, home: Option<&Path>) -> Option<PathBuf> {
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('#') {
            continue;
        }
        let Some(val) = trimmed.strip_prefix("XDG_PICTURES_DIR=") else {
            continue;
        };
        let unquoted = val.trim().trim_matches('"').trim_matches('\'');
        if let Some(path) = expand_xdg_dir_value(unquoted, home) {
            return Some(path);
        }
    }
    None
}

fn expand_xdg_dir_value(raw: &str, home: Option<&Path>) -> Option<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(rest) = trimmed.strip_prefix("$HOME/") {
        return home.map(|h| h.join(rest));
    }
    if trimmed == "$HOME" {
        return home.map(Path::to_path_buf);
    }
    if let Some(rest) = trimmed.strip_prefix("~/") {
        return home.map(|h| h.join(rest));
    }
    let path = PathBuf::from(trimmed);
    path.is_absolute().then_some(path)
}

/// 将 `ActivationCommand` 编码为单实例 Unix Socket 单行协议消息。
pub(crate) fn encode_activation_wire(cmd: &ActivationCommand) -> String {
    match cmd {
        ActivationCommand::Show => "SHOW\n".to_owned(),
        ActivationCommand::SwitchTab(route) => format!("TAB:{}\n", route.as_key()),
        ActivationCommand::IgnoreMinimized => "MINIMIZED\n".to_owned(),
        ActivationCommand::Quit => "QUIT\n".to_owned(),
        ActivationCommand::Tray(_) => "SHOW\n".to_owned(),
    }
}

/// 解析单实例 Unix Socket 单行协议消息。
pub(crate) fn decode_activation_wire(line: &str) -> Option<ActivationCommand> {
    let trimmed = line.trim();
    match trimmed {
        "SHOW" => Some(ActivationCommand::Show),
        "MINIMIZED" => Some(ActivationCommand::IgnoreMinimized),
        "QUIT" => Some(ActivationCommand::Quit),
        other => other
            .strip_prefix("TAB:")
            .and_then(Route::from_key)
            .map(ActivationCommand::SwitchTab),
    }
}
