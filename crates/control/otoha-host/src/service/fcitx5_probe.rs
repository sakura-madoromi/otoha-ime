//! Linux Fcitx5 进程 `/proc` 探测与跨桌面安全重启实现。
//!
//! 职责：定位当前用户 `fcitx5` 进程、解析 `WAYLAND_SOCKET` 与 `libotoha.so` 映像状态，并按桌面环境安全重载/重启前端。
//! 边界：KDE Wayland 下须经 `kwriteconfig6 --notify` 让 `kwin_wayland` 托管重建以维持 `WAYLAND_SOCKET`，其余桌面走 `fcitx5 -rd`。
//!
//! 许可证：GPL-3.0-or-later

use super::locate::command_in_path;
use anyhow::{Context, Result, bail};
use otoha_protocol::paths::xdg_config_home;
use std::{
    fs,
    os::unix::process::CommandExt,
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

/// 运行中 Fcitx5 进程的关键状态快照（供安全重启与 `otohactl doctor` 共用）。
#[derive(Debug, Clone, Default)]
pub struct Fcitx5ProcInfo {
    /// 当前用户运行中的 `fcitx5` 进程号。
    pub pid: u32,
    /// `fcitx5` 的父进程号（用于判断是否由 `kwin_wayland` 托管）。
    pub ppid: Option<u32>,
    /// 父进程名（`/proc/<ppid>/comm`）。
    pub parent_comm: Option<String>,
    /// 进程环境变量中是否持有非空 `WAYLAND_SOCKET`。
    pub has_wayland_socket: bool,
    /// 进程或当前会话的 `XDG_CURRENT_DESKTOP` 值。
    pub xdg_current_desktop: String,
    /// 进程或当前会话的 `XDG_SESSION_TYPE` 值。
    pub xdg_session_type: String,
    /// `/proc/<pid>/maps` 中当前映射的 `libotoha.so` 文件路径。
    pub mapped_otoha_so: Option<String>,
    /// 映射的 `libotoha.so` 是否已被磁盘覆盖而处于 `(deleted)` 旧映像态。
    pub mapped_otoha_deleted: bool,
}

fn current_uid() -> u32 {
    unsafe { libc::getuid() }
}

fn read_proc_uid(pid: u32) -> Option<u32> {
    let status = fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix("Uid:") {
            return rest.split_whitespace().next()?.parse::<u32>().ok();
        }
    }
    None
}

fn read_proc_ppid(pid: u32) -> Option<u32> {
    let status = fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix("PPid:") {
            return rest.trim().parse::<u32>().ok();
        }
    }
    None
}

/// 在 `/proc` 中定位当前用户正在运行的 `fcitx5` 进程 PID（多实例时返回最小 PID）。
pub fn find_fcitx5_pid() -> Option<u32> {
    let uid = current_uid();
    let entries = fs::read_dir("/proc").ok()?;
    let mut matched = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(s) = name.to_str() else {
            continue;
        };
        let Ok(pid) = s.parse::<u32>() else {
            continue;
        };
        let Ok(comm) = fs::read_to_string(entry.path().join("comm")) else {
            continue;
        };
        if comm.trim() == "fcitx5" && read_proc_uid(pid) == Some(uid) {
            matched.push(pid);
        }
    }
    matched.sort_unstable();
    matched.into_iter().next()
}

/// 解析 `/proc/<pid>/maps` 文本，提取已加载的 `libotoha.so` 路径及是否处于 `(deleted)` 旧映像状态。
pub(crate) fn parse_proc_maps_otoha(maps: &str) -> (Option<String>, bool) {
    for line in maps.lines() {
        if !line.contains("libotoha.so") {
            continue;
        }
        // `/proc/<pid>/maps` 前 5 列为地址、权限、偏移、设备号、inode，第 6 列起为映射路径。
        let mut parts = line.split_whitespace();
        for _ in 0..5 {
            if parts.next().is_none() {
                break;
            }
        }
        let path_part: Vec<&str> = parts.collect();
        if path_part.is_empty() {
            continue;
        }
        let joined = path_part.join(" ");
        if let Some(clean) = joined.strip_suffix(" (deleted)") {
            return (Some(clean.to_owned()), true);
        }
        return (Some(joined), false);
    }
    (None, false)
}

/// 读取运行中 `fcitx5` 进程的父进程、Wayland 套接字与 `libotoha.so` 映射详情。
pub fn inspect_fcitx5_process(pid: u32) -> Fcitx5ProcInfo {
    let ppid = read_proc_ppid(pid);
    let parent_comm = ppid
        .and_then(|p| fs::read_to_string(format!("/proc/{p}/comm")).ok())
        .map(|s| s.trim().to_owned());

    let mut has_wayland_socket = false;
    let mut xdg_current_desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    let mut xdg_session_type = std::env::var("XDG_SESSION_TYPE").unwrap_or_default();
    if let Ok(env_bytes) = fs::read(format!("/proc/{pid}/environ")) {
        for kv in env_bytes.split(|&b| b == 0) {
            let s = String::from_utf8_lossy(kv);
            if let Some(v) = s.strip_prefix("WAYLAND_SOCKET=") {
                if !v.trim().is_empty() {
                    has_wayland_socket = true;
                }
            } else if let Some(v) = s.strip_prefix("XDG_CURRENT_DESKTOP=")
                && !v.trim().is_empty()
            {
                xdg_current_desktop = v.to_owned();
            } else if let Some(v) = s.strip_prefix("XDG_SESSION_TYPE=")
                && !v.trim().is_empty()
            {
                xdg_session_type = v.to_owned();
            }
        }
    }

    let (mapped_otoha_so, mapped_otoha_deleted) = fs::read_to_string(format!("/proc/{pid}/maps"))
        .map(|m| parse_proc_maps_otoha(&m))
        .unwrap_or((None, false));

    Fcitx5ProcInfo {
        pid,
        ppid,
        parent_comm,
        has_wayland_socket,
        xdg_current_desktop,
        xdg_session_type,
        mapped_otoha_so,
        mapped_otoha_deleted,
    }
}

/// 从 `~/.config/kwinrc` 解析 `[Wayland]` 下的 `InputMethod` 桌面入口路径。
pub(crate) fn parse_kwinrc_input_method(content: &str) -> Option<String> {
    let mut in_wayland = false;
    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.starts_with('[') && line.ends_with(']') {
            in_wayland = line == "[Wayland]";
            continue;
        }
        if in_wayland && let Some(val) = line.strip_prefix("InputMethod=") {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_owned());
            }
        }
    }
    None
}

/// 判断当前 Fcitx5 会话是否应交由 KDE `kwin_wayland` 托管重启（避免直启缺失 `WAYLAND_SOCKET`）。
pub(crate) fn should_use_kwin_wayland_restart(info: &Fcitx5ProcInfo) -> bool {
    if info.parent_comm.as_deref() == Some("kwin_wayland") {
        return true;
    }
    let is_kde = info.xdg_current_desktop.to_ascii_uppercase().contains("KDE");
    let is_wayland = info.xdg_session_type.eq_ignore_ascii_case("wayland")
        || info.has_wayland_socket
        || std::env::var("WAYLAND_DISPLAY").is_ok_and(|v| !v.is_empty());
    is_kde && is_wayland
}

fn read_kwinrc_input_method_or_default() -> String {
    let default_im = "/usr/share/applications/org.fcitx.Fcitx5.desktop".to_owned();
    let Some(path) = xdg_config_home().map(|d| d.join("kwinrc")) else {
        return default_im;
    };
    fs::read_to_string(path)
        .ok()
        .and_then(|c| parse_kwinrc_input_method(&c))
        .unwrap_or(default_im)
}

fn run_kwriteconfig6_input_method(value: &str) -> Result<()> {
    let status = Command::new("kwriteconfig6")
        .args([
            "--file",
            "kwinrc",
            "--group",
            "Wayland",
            "--key",
            "InputMethod",
            "--notify",
            value,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .context("调用 kwriteconfig6 通知 KWin 失败")?;
    if !status.success() {
        bail!("kwriteconfig6 执行失败（{status}）");
    }
    Ok(())
}

/// 安全重载或冷重启 Linux Fcitx5 前端以应用配置、主题或新版 `.so` 插件。
///
/// - `restart_for_so == false`：仅调用 `fcitx5-remote -r` 热重载配置与主题；
/// - `restart_for_so == true`：KDE Wayland 经 `kwriteconfig6 --notify` 由 `kwin_wayland` 重建，其余桌面走 `fcitx5 -rd`。
pub fn reload_fcitx5_frontend(restart_for_so: bool) -> Result<String> {
    if !restart_for_so {
        let status = Command::new("fcitx5-remote")
            .arg("-r")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .context("调用 fcitx5-remote -r 失败")?;
        if !status.success() {
            bail!("fcitx5-remote -r 返回非零状态（{status}）");
        }
        return Ok("已通知 Fcitx5 热重载配置与主题".to_owned());
    }

    let Some(old_pid) = find_fcitx5_pid() else {
        return Ok("当前未检测到运行中的 fcitx5 进程，跳过前端重启".to_owned());
    };
    let info = inspect_fcitx5_process(old_pid);

    if should_use_kwin_wayland_restart(&info) && command_in_path("kwriteconfig6") {
        let desktop_entry = read_kwinrc_input_method_or_default();
        // 先结束旧进程（包括误由 DBus 拉起而缺少 WAYLAND_SOCKET 的孤立实例），再通过 KWin 重建。
        if old_pid > 1
            && let Ok(pid_t) = libc::pid_t::try_from(old_pid)
        {
            unsafe {
                libc::kill(pid_t, libc::SIGTERM);
            }
        }
        let stop_deadline = Instant::now() + Duration::from_millis(800);
        while Instant::now() < stop_deadline && Path::new(&format!("/proc/{old_pid}")).exists() {
            std::thread::sleep(Duration::from_millis(50));
        }

        run_kwriteconfig6_input_method("")?;
        std::thread::sleep(Duration::from_millis(400));
        run_kwriteconfig6_input_method(&desktop_entry)?;

        let start_deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < start_deadline {
            if let Some(new_pid) = find_fcitx5_pid()
                && new_pid != old_pid
            {
                let new_info = inspect_fcitx5_process(new_pid);
                if new_info.has_wayland_socket {
                    return Ok(format!(
                        "已通过 KWin Wayland 安全重启 fcitx5（PID {old_pid} -> {new_pid}，WAYLAND_SOCKET 已就绪）"
                    ));
                }
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        if let Some(new_pid) = find_fcitx5_pid() {
            return Ok(format!(
                "已通知 KWin 重新拉起 fcitx5（PID {new_pid}），如 Wayland 应用暂未响应请切换一次窗口焦点"
            ));
        }
        bail!("已通知 KWin 恢复 InputMethod，但等待 fcitx5 重新拉起超时");
    }

    // 非 KDE Wayland 环境（X11 / GNOME / wlroots）：脱离当前进程组拉起 `fcitx5 -rd`。
    Command::new("fcitx5")
        .arg("-rd")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .context("拉起 fcitx5 -rd 失败")?;
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline {
        if Command::new("fcitx5-remote")
            .arg("--check")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
        {
            return Ok("已通过 fcitx5 -rd 重启 Fcitx5 并重新加载 libotoha.so".to_owned());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Ok("已触发 fcitx5 -rd 重启（正在后台恢复连接）".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_proc_maps_detects_live_and_deleted_libotoha() {
        let live = "7f1bfc05e000-7f1bfc067000 r--p 00000000 00:1d 89407361 /usr/lib/fcitx5/libotoha.so\n";
        assert_eq!(
            parse_proc_maps_otoha(live),
            (Some("/usr/lib/fcitx5/libotoha.so".to_owned()), false)
        );

        let deleted = "7f1bfc05e000-7f1bfc067000 r-xp 00009000 00:1d 88834377 /usr/lib/fcitx5/libotoha.so (deleted)\n";
        assert_eq!(
            parse_proc_maps_otoha(deleted),
            (Some("/usr/lib/fcitx5/libotoha.so".to_owned()), true)
        );

        let absent = "7f1bfc05e000-7f1bfc067000 r-xp 00009000 00:1d 12345 /usr/lib/fcitx5/libclassicui.so\n";
        assert_eq!(parse_proc_maps_otoha(absent), (None, false));
    }

    #[test]
    fn parse_kwinrc_reads_wayland_input_method() {
        let sample = "[General]\nFoo=Bar\n\n[Wayland]\nInputMethod=/usr/share/applications/org.fcitx.Fcitx5.desktop\nVirtualKeyboardMode=1\n\n[Xwayland]\nScale=1.5\n";
        assert_eq!(
            parse_kwinrc_input_method(sample).as_deref(),
            Some("/usr/share/applications/org.fcitx.Fcitx5.desktop")
        );
        assert_eq!(parse_kwinrc_input_method("[Wayland]\nInputMethod=\n"), None);
    }

    #[test]
    fn kwin_wayland_restart_detection_handles_normal_and_detached_kde() {
        let mut info = Fcitx5ProcInfo {
            pid: 100,
            ppid: Some(10),
            parent_comm: Some("kwin_wayland".to_owned()),
            has_wayland_socket: true,
            xdg_current_desktop: "KDE".to_owned(),
            xdg_session_type: "wayland".to_owned(),
            ..Default::default()
        };
        assert!(should_use_kwin_wayland_restart(&info));

        info.parent_comm = Some("systemd".to_owned());
        info.has_wayland_socket = false;
        assert!(should_use_kwin_wayland_restart(&info));

        info.xdg_current_desktop = "GNOME".to_owned();
        assert!(!should_use_kwin_wayland_restart(&info));
        info.xdg_current_desktop = "KDE".to_owned();
        info.xdg_session_type = "x11".to_owned();
        if std::env::var("WAYLAND_DISPLAY").is_err() {
            assert!(!should_use_kwin_wayland_restart(&info));
        }
    }
}
