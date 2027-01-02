//! Linux Fcitx5 共享插件单次提权原子安装、主题与桌面入口同步模块。
//!
//! 职责：探测系统 Fcitx5 插件目录，将全部发生哈希变更的 `.so` 插件合并为单次 `pkexec`/`sudo` 原子替换，
//! 并同步用户级 `~/.local/bin` 软链、Fcitx5 配置/主题、桌面快捷方式与 `environment.d` 配置。
//! 核心不变量：采用临时文件 + `mv -f` 原子覆盖共享库，消除覆写正在 `mmap` 映像时的 `SIGBUS` 风险。
//!
//! 许可证：GPL-3.0-or-later

use super::archive::sha256_file_hex;
use anyhow::{Context, Result, bail, ensure};
use otoha_host::service::command_in_path;
use otoha_protocol::fs_util::{atomic_copy_file, atomic_swap_symlink};
use std::{
    fs::{self, OpenOptions},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

/// Fcitx5 共享插件文件名清单（唯一事实源：按序差分检测并单次提权原子替换）。
const FCITX5_ADDON_SO_NAMES: &[&str] = &["libotoha.so", "libotohaui.so"];

pub(crate) fn atomic_write_bytes(dst: &Path, bytes: &[u8], mode: u32) -> Result<()> {
    otoha_protocol::fs_util::atomic_write_bytes(dst, bytes, mode, false)
}

fn is_dir_writable(dir: &Path) -> bool {
    if !dir.is_dir() {
        return false;
    }
    let probe = dir.join(format!(".otoha-write-probe-{}", uuid::Uuid::new_v4()));
    match OpenOptions::new().write(true).create_new(true).open(&probe) {
        Ok(_) => {
            let _ = fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

/// 探测系统级 Fcitx5 插件目录（优先 `pkg-config Fcitx5Core`，回退常见发行版标准目录）。
pub(crate) fn detect_fcitx5_sys_addondir() -> Option<PathBuf> {
    if command_in_path("pkg-config")
        && let Ok(out) = Command::new("pkg-config")
            .args(["--variable=addondir", "Fcitx5Core"])
            .stderr(Stdio::null())
            .output()
        && out.status.success()
    {
        let s = String::from_utf8_lossy(&out.stdout).trim().to_owned();
        if !s.is_empty() && Path::new(&s).is_dir() {
            return Some(PathBuf::from(s));
        }
    }
    for cand in [
        "/usr/lib/fcitx5",
        "/usr/lib64/fcitx5",
        "/usr/lib/x86_64-linux-gnu/fcitx5",
        "/usr/lib/aarch64-linux-gnu/fcitx5",
        "/usr/local/lib/fcitx5",
    ] {
        let p = Path::new(cand);
        if p.is_dir() {
            return Some(p.to_path_buf());
        }
    }
    None
}

/// 单次提权原子安装全部变更的系统 Fcitx5 `.so` 插件（目标目录直接可写时免提权）。
pub(crate) fn install_system_fcitx5_addons(pairs: &[(PathBuf, PathBuf)], gui: bool) -> Result<()> {
    if pairs.is_empty() {
        return Ok(());
    }
    if pairs
        .iter()
        .all(|(_, dst)| dst.parent().is_some_and(is_dir_writable))
    {
        for (src, dst) in pairs {
            atomic_copy_file(src, dst, 0o755)?;
        }
        return Ok(());
    }

    const ATOMIC_INSTALL_SCRIPT: &str = r#"set -eu
while [ "$#" -ge 2 ]; do
  src="$1"
  dst="$2"
  shift 2
  dir="$(dirname "$dst")"
  mkdir -p "$dir"
  tmp="${dst}.otoha-new.$$"
  install -m 755 "$src" "$tmp"
  mv -f "$tmp" "$dst"
done
"#;

    let has_gui = std::env::var("DISPLAY").is_ok_and(|v| !v.is_empty())
        || std::env::var("WAYLAND_DISPLAY").is_ok_and(|v| !v.is_empty());
    let is_tty = unsafe { libc::isatty(libc::STDIN_FILENO) == 1 };
    let prefer_pkexec = gui || (has_gui && !is_tty);

    let names: Vec<String> = pairs
        .iter()
        .filter_map(|(_, dst)| dst.file_name().map(|n| n.to_string_lossy().into_owned()))
        .collect();
    let names_joined = names.join(" / ");

    if prefer_pkexec {
        ensure!(
            command_in_path("pkexec"),
            "更新系统 Fcitx5 插件（{names_joined}）需要管理员权限，但系统未安装 pkexec（Polkit）。请改在终端运行 otohactl update apply 或 install.sh"
        );
        let mut cmd = Command::new("pkexec");
        cmd.args(["/bin/sh", "-c", ATOMIC_INSTALL_SCRIPT, "otoha-addon-install"]);
        for (src, dst) in pairs {
            cmd.arg(src).arg(dst);
        }
        let output = cmd
            .stdin(Stdio::null())
            .output()
            .context("调用 pkexec 申请管理员授权失败")?;
        if !output.status.success() {
            let code = output.status.code().unwrap_or(-1);
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
            if code == 126 {
                bail!("已取消管理员授权，未更新系统 Fcitx5 插件（{names_joined}）");
            }
            if code == 127 && stderr.to_ascii_lowercase().contains("agent") {
                bail!(
                    "未检测到桌面 Polkit 认证代理，无法弹出授权框。请在终端运行 otohactl update apply 完成升级"
                );
            }
            if stderr.is_empty() {
                bail!("通过 pkexec 更新系统 Fcitx5 插件失败（{names_joined}，退出码 {code}）");
            }
            bail!("通过 pkexec 更新系统 Fcitx5 插件失败（{names_joined}）：{stderr}");
        }
        return Ok(());
    }

    ensure!(
        command_in_path("sudo"),
        "更新系统 Fcitx5 插件（{names_joined}）需要 sudo 或 pkexec 权限"
    );
    let mut cmd = Command::new("sudo");
    cmd.args(["/bin/sh", "-c", ATOMIC_INSTALL_SCRIPT, "otoha-addon-install"]);
    for (src, dst) in pairs {
        cmd.arg(src).arg(dst);
    }
    let status = cmd
        .status()
        .context("调用 sudo 更新系统 Fcitx5 插件失败")?;
    ensure!(
        status.success(),
        "通过 sudo 更新系统 Fcitx5 插件失败（{names_joined}），可能取消了管理员授权"
    );
    Ok(())
}

fn sync_theme_dir_files(src_dir: &Path, dst_dir: &Path) -> Result<bool> {
    if !src_dir.is_dir() {
        return Ok(false);
    }
    fs::create_dir_all(dst_dir)?;
    let mut updated = false;
    for entry in fs::read_dir(src_dir)? {
        let entry = entry?;
        let src_path = entry.path();
        if !src_path.is_file() {
            continue;
        }
        let dst_path = dst_dir.join(entry.file_name());
        let changed = !dst_path.is_file()
            || sha256_file_hex(&dst_path).ok().map(|x| x.0)
                != sha256_file_hex(&src_path).ok().map(|x| x.0);
        if changed {
            atomic_copy_file(&src_path, &dst_path, 0o644)?;
            updated = true;
        }
    }
    Ok(updated)
}

pub(crate) fn collect_bundle_addons(release_dir: &Path) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    for name in FCITX5_ADDON_SO_NAMES {
        let p1 = release_dir.join("lib/fcitx5").join(name);
        let p2 = release_dir.join("fcitx5").join(name);
        if p1.is_file() {
            out.push(((*name).to_owned(), p1));
        } else if p2.is_file() {
            out.push(((*name).to_owned(), p2));
        }
    }
    out
}

pub(crate) fn sync_user_desktop_and_fcitx5_files(
    release_dir: &Path,
    otoha_home: &Path,
    bin_dir: Option<&Path>,
    xdg_data: &Path,
) -> bool {
    if let Some(bdir) = bin_dir {
        let current = otoha_home.join("current/bin");
        for bin_name in ["otoha-runtime", "otohactl", "otoha-studio"] {
            if release_dir.join("bin").join(bin_name).is_file() {
                let _ = atomic_swap_symlink(&bdir.join(bin_name), &current.join(bin_name));
            }
        }
    }

    for (src_rel, dst_rel) in [
        ("share/fcitx5/addon/otoha.conf", "fcitx5/addon/otoha.conf"),
        ("share/fcitx5/addon/otohaui.conf", "fcitx5/addon/otohaui.conf"),
        (
            "share/fcitx5/inputmethod/otoha.conf",
            "fcitx5/inputmethod/otoha.conf",
        ),
    ] {
        let src = release_dir.join(src_rel);
        if src.is_file() {
            let _ = atomic_copy_file(&src, &xdg_data.join(dst_rel), 0o644);
        }
    }

    let mut themes_updated = false;
    for theme_name in ["otoha-light", "otoha-dark"] {
        let src_theme = release_dir.join("share/fcitx5/themes").join(theme_name);
        let dst_theme = xdg_data.join("fcitx5/themes").join(theme_name);
        if sync_theme_dir_files(&src_theme, &dst_theme).unwrap_or(false) {
            themes_updated = true;
        }
    }

    let desktop_src = release_dir.join("share/applications/otoha-studio.desktop");
    if desktop_src.is_file()
        && let Ok(raw) = fs::read_to_string(&desktop_src)
    {
        let studio_exec = bin_dir
            .map(|b| b.join("otoha-studio"))
            .unwrap_or_else(|| otoha_home.join("current/bin/otoha-studio"));
        let exec_line = format!("Exec={}", studio_exec.display());
        let patched: String = raw
            .lines()
            .map(|line| {
                if line.starts_with("Exec=") {
                    exec_line.as_str()
                } else {
                    line
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
            + "\n";
        let _ = atomic_write_bytes(
            &xdg_data.join("applications/otoha-studio.desktop"),
            patched.as_bytes(),
            0o644,
        );
    }
    let icon_src = release_dir.join("share/icons/hicolor/scalable/apps/otoha-studio.svg");
    if icon_src.is_file() {
        let _ = atomic_copy_file(
            &icon_src,
            &xdg_data.join("icons/hicolor/scalable/apps/otoha-studio.svg"),
            0o644,
        );
    }

    themes_updated
}

pub(crate) fn write_user_only_env_conf(
    xdg_config: &Path,
    user_addon_dir: &Path,
    sys_dir: Option<&Path>,
) {
    let fallback_sys = sys_dir
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|| "/usr/lib/fcitx5".to_owned());
    let content = format!(
        "FCITX_ADDON_DIRS={}:{}\n",
        user_addon_dir.display(),
        fallback_sys
    );
    let _ = atomic_write_bytes(
        &xdg_config.join("environment.d/60-otoha-fcitx5.conf"),
        content.as_bytes(),
        0o644,
    );
}
