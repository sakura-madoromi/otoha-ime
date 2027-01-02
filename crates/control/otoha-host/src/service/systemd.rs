//! Linux `systemd --user` 后台服务单元管理与守护进程启停实现。
//!
//! 职责：管理 `otoha-worker.service` 的安装、卸载、状态查询、启停与独立进程组直启回退。
//! 边界：静态单元模板直接通过 `include_str!` 复用仓库 `packaging/systemd/otoha-worker.service` 单一事实源；
//! 发行版系统包路径存在时优先使用系统单元，避免 `~/.config/systemd/user/` 覆盖漂移。
//!
//! 许可证：GPL-3.0-or-later

use super::{
    DEFAULT_UPDATE_POLL_INTERVAL_SECS, ServiceStatus, current_ctl_bin_string,
    locate::{is_executable_file, locate_runtime_bin},
};
use crate::ipc;
use anyhow::{Context, Result, bail};
use otoha_protocol::paths::xdg_config_home;
use std::{
    fs,
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

const WORKER_SERVICE_TEMPLATE: &str =
    include_str!("../../../../../packaging/systemd/otoha-worker.service");

/// Linux 用户级 `systemd` 推理守护进程服务单元名称。
pub const WORKER_UNIT: &str = "otoha-worker.service";

fn has_systemd_user_bus() -> bool {
    let Ok(rt) = std::env::var("XDG_RUNTIME_DIR") else {
        return false;
    };
    !rt.is_empty() && PathBuf::from(&rt).join("systemd/private").exists()
}

fn user_systemd_dir() -> Option<PathBuf> {
    xdg_config_home().map(|d| d.join("systemd/user"))
}

fn system_unit_exists(unit: &str) -> bool {
    Path::new("/usr/lib/systemd/user").join(unit).is_file()
        || Path::new("/etc/systemd/user").join(unit).is_file()
}

fn unit_exists_anywhere(unit: &str) -> bool {
    if let Some(dir) = user_systemd_dir()
        && dir.join(unit).is_file()
    {
        return true;
    }
    system_unit_exists(unit)
}

/// 按 systemd `ExecStart` 规则转义可执行路径（双引号包裹含空白字符的路径并转义 `%` 与 `\`）。
fn escape_systemd_exec_path(path: &str) -> String {
    let escaped = path
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('%', "%%");
    if escaped.chars().any(char::is_whitespace) {
        format!("\"{escaped}\"")
    } else {
        escaped
    }
}

fn is_unit_enabled(unit: &str) -> bool {
    if !has_systemd_user_bus() {
        return false;
    }
    Command::new("systemctl")
        .args(["--user", "is-enabled", unit])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn run_systemctl(args: &[&str]) -> Result<()> {
    let out = Command::new("systemctl")
        .arg("--user")
        .args(args)
        .stdin(Stdio::null())
        .output()
        .with_context(|| format!("调用 systemctl --user {} 失败", args.join(" ")))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_owned();
        if stderr.is_empty() {
            bail!(
                "systemctl --user {} 执行失败（{}）",
                args.join(" "),
                out.status
            );
        }
        bail!("systemctl --user {} 执行失败：{stderr}", args.join(" "));
    }
    Ok(())
}

fn using_custom_runtime_override(ep: &str) -> bool {
    ep != ipc::default_endpoint()
        || std::env::var("OTOHA_WORKER_SOCKET").is_ok_and(|v| !v.is_empty())
        || std::env::var("OTOHA_RUNTIME_BIN").is_ok_and(|v| !v.is_empty())
}

/// 拉起本地 `otoha-runtime`（默认端点且已安装 systemd 单元时交由 `systemd --user`，否则独立进程组直启）。
pub fn spawn_worker(ep: &str) -> Result<()> {
    if !using_custom_runtime_override(ep)
        && has_systemd_user_bus()
        && unit_exists_anywhere(WORKER_UNIT)
    {
        run_systemctl(&["start", WORKER_UNIT])?;
        let deadline = Instant::now() + Duration::from_millis(3500);
        while Instant::now() < deadline {
            if ipc::get_status(ep).is_ok() {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        bail!("已触发 {WORKER_UNIT}，但等待本地 Socket 就绪超时");
    }

    let bin = locate_runtime_bin()?;
    // 脱离调用方进程组，避免关闭交互终端或 Ctrl+C 向后台守护进程传播 SIGHUP/SIGINT。
    let mut child = Command::new(&bin)
        .args(["serve", "--auto", ep])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .with_context(|| format!("无法拉起 {}", bin.display()))?;

    let deadline = Instant::now() + Duration::from_millis(3500);
    while Instant::now() < deadline {
        if ipc::get_status(ep).is_ok() {
            return Ok(());
        }
        if let Ok(Some(status)) = child.try_wait() {
            bail!("otoha-runtime 启动后异常退出（{status}）");
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    bail!("已启动 otoha-runtime，但等待本地 Socket 就绪超时")
}

/// 尝试通过 `systemd --user stop` 停止受管守护进程；非受管实例或进程仍存活时返回 `Ok(None)` 以回退 IPC。
pub fn stop_via_systemd(ep: &str) -> Result<Option<String>> {
    if using_custom_runtime_override(ep)
        || !has_systemd_user_bus()
        || !unit_exists_anywhere(WORKER_UNIT)
    {
        return Ok(None);
    }
    run_systemctl(&["stop", WORKER_UNIT])?;
    for _ in 0..25 {
        if ipc::get_status(ep).is_err() {
            return Ok(Some(format!("已通过 systemd 停止 {WORKER_UNIT}")));
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    // 若守护进程是以非 systemd 方式直接拉起的，返回 None 以便上层回退到 IPC shutdown。
    Ok(None)
}

/// 尝试通过 `systemd --user restart` 重启受管守护进程并等待本地套接字恢复就绪。
pub fn restart_via_systemd(ep: &str) -> Result<Option<String>> {
    if using_custom_runtime_override(ep)
        || !has_systemd_user_bus()
        || !unit_exists_anywhere(WORKER_UNIT)
    {
        return Ok(None);
    }
    run_systemctl(&["restart", WORKER_UNIT])?;
    let deadline = Instant::now() + Duration::from_millis(3500);
    while Instant::now() < deadline {
        if ipc::get_status(ep).is_ok() {
            return Ok(Some(format!("已通过 systemd 重启 {WORKER_UNIT}")));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    bail!("已通过 systemd 重启 {WORKER_UNIT}，但等待本地 Socket 就绪超时")
}

/// 汇总当前 Linux `systemd --user` 单元安装/启用状态与同组二进制路径。
pub fn query_status(runtime_online: bool) -> ServiceStatus {
    let has_bus = has_systemd_user_bus();
    let runtime_bin = locate_runtime_bin()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|_| "otoha-runtime".to_owned());
    ServiceStatus {
        platform: "linux".to_owned(),
        manager: if has_bus {
            "systemd-user".to_owned()
        } else {
            "direct".to_owned()
        },
        runtime_online,
        runtime_service_installed: unit_exists_anywhere(WORKER_UNIT),
        runtime_service_enabled: is_unit_enabled(WORKER_UNIT),
        background_updater_active: false,
        update_poll_interval_secs: DEFAULT_UPDATE_POLL_INTERVAL_SECS,
        runtime_bin,
        ctl_bin: current_ctl_bin_string(),
    }
}

fn sync_user_unit(unit: &str, rendered: &str, use_system_unit: bool) -> Result<()> {
    if use_system_unit && system_unit_exists(unit) {
        if let Some(dir) = user_systemd_dir() {
            let stale = dir.join(unit);
            if stale.is_file() {
                if has_systemd_user_bus() {
                    let _ = run_systemctl(&["disable", unit]);
                }
                let _ = fs::remove_file(stale);
            }
        }
        return Ok(());
    }
    let dir = user_systemd_dir().context("无法确定 ~/.config/systemd/user 目录")?;
    fs::create_dir_all(&dir)?;
    fs::write(dir.join(unit), rendered)?;
    Ok(())
}

fn is_packaged_worker_bin(abs: &str) -> bool {
    matches!(
        abs,
        "/usr/bin/otoha-runtime"
            | "/usr/lib/otoha/otoha-runtime"
            | "/usr/lib64/otoha/otoha-runtime"
    )
}

fn ensure_absolute_exec(path: &Path, label: &str) -> Result<String> {
    if !path.is_absolute() || !is_executable_file(path) {
        bail!(
            "未找到可执行的 {label} 绝对路径（当前候选：{}）",
            path.display()
        );
    }
    Ok(path.to_string_lossy().into_owned())
}

/// 写入或同步用户级 `otoha-worker.service`，在 `systemd --user` 可用时启用并重启。
pub fn install_services() -> Result<String> {
    let runtime_bin = locate_runtime_bin()?;
    let runtime_abs = ensure_absolute_exec(&runtime_bin, "otoha-runtime")?;
    let use_sys_worker = is_packaged_worker_bin(&runtime_abs);
    let worker_content = WORKER_SERVICE_TEMPLATE.replace(
        "/usr/bin/otoha-runtime",
        &escape_systemd_exec_path(&runtime_abs),
    );
    sync_user_unit(WORKER_UNIT, &worker_content, use_sys_worker)?;

    if !has_systemd_user_bus() {
        return Ok(
            "已写入用户级 systemd 单元文件（当前会话未检测到 systemd --user，跳过立即启用）"
                .to_owned(),
        );
    }

    run_systemctl(&["daemon-reload"])?;
    run_systemctl(&["enable", "--force", WORKER_UNIT])?;
    run_systemctl(&["restart", WORKER_UNIT])?;
    Ok("已通过 systemd --user 启用并重启 otoha-worker.service".to_owned())
}

/// 停用并清理当前用户的 `otoha-worker.service` 单元文件并刷新 `systemd --user`。
pub fn uninstall_services() -> Result<String> {
    if has_systemd_user_bus() {
        let _ = run_systemctl(&["disable", "--now", WORKER_UNIT]);
    }
    if let Some(dir) = user_systemd_dir() {
        let p = dir.join(WORKER_UNIT);
        if p.is_file() {
            let _ = fs::remove_file(p);
        }
    }
    if has_systemd_user_bus() {
        let _ = run_systemctl(&["daemon-reload"]);
    }
    Ok("已停用并清理用户级 systemd 服务".to_owned())
}
