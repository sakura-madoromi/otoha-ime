//! Linux 桌面宿主实现（单实例 Unix Socket、XDG 自启、安全 `xdg-open` 与托盘接入）。
//!
//! - 单实例防多开：使用 `$XDG_RUNTIME_DIR/otoha-studio.sock`（设置 `OTOHA_WORKER_SOCKET`
//!   时按 FNV-1a 哈希追加后缀隔离），配合 `.lock` 文件防并发竞态，并对僵尸 Socket 自动自愈；
//! - 开机自启：维护 `$XDG_CONFIG_HOME/autostart/otoha-studio.desktop`，优先写入稳定链接
//!   `~/.otoha/current/bin/otoha-studio --minimized`；
//! - 外链与目录打开：仅放行严格校验通过的 `https://` URL 与已存在的本地目录，经 `xdg-open` 启动。

use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, ErrorKind, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use async_channel::Sender;

use super::linux_tray::spawn_linux_tray;
use super::{
    ActivationCommand, DesktopHost, InstanceGuard, TrayHandle, decode_activation_wire,
    encode_activation_wire,
};
use crate::data::StudioSnapshot;

/// Linux 桌面宿主实现（Wayland / X11 通用，零 GTK3 依赖）。
#[derive(Debug, Default)]
pub struct LinuxDesktopHost;

impl LinuxDesktopHost {
    /// 创建 Linux 桌面宿主实例。
    pub fn new() -> Self {
        Self
    }
}

struct UnixInstanceGuard {
    socket_path: PathBuf,
}
impl InstanceGuard for UnixInstanceGuard {}
impl Drop for UnixInstanceGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.socket_path);
    }
}

struct FileLockGuard {
    path: PathBuf,
}
impl Drop for FileLockGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

/// 根据 `XDG_RUNTIME_DIR` 与可选 `OTOHA_WORKER_SOCKET` 计算单实例 Socket 路径。
pub fn single_instance_socket_path() -> PathBuf {
    let runtime_dir = std::env::var("XDG_RUNTIME_DIR")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/tmp"));
    let worker = std::env::var("OTOHA_WORKER_SOCKET").ok().filter(|s| !s.trim().is_empty());
    build_socket_path(&runtime_dir, worker.as_deref())
}

fn build_socket_path(runtime_dir: &Path, worker_socket: Option<&str>) -> PathBuf {
    match worker_socket.filter(|s| !s.trim().is_empty()) {
        Some(ws) => runtime_dir.join(format!("otoha-studio-{:016x}.sock", fnv1a_64(ws.as_bytes()))),
        None => runtime_dir.join("otoha-studio.sock"),
    }
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn acquire_lock_file(lock_path: &Path) -> Result<FileLockGuard> {
    if let Some(parent) = lock_path.parent() {
        fs::create_dir_all(parent)?;
    }
    for _ in 0..8 {
        match OpenOptions::new().write(true).create_new(true).open(lock_path) {
            Ok(mut file) => {
                let _ = writeln!(file, "{}", std::process::id());
                return Ok(FileLockGuard { path: lock_path.to_path_buf() });
            }
            Err(err) if err.kind() == ErrorKind::AlreadyExists => {
                if is_lock_holder_dead(lock_path) {
                    let _ = fs::remove_file(lock_path);
                    continue;
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(err) => return Err(err.into()),
        }
    }
    bail!("获取单实例锁文件超时: {}", lock_path.display());
}

fn is_lock_holder_dead(lock_path: &Path) -> bool {
    let Ok(raw) = fs::read_to_string(lock_path) else {
        return false;
    };
    let Ok(pid) = raw.trim().parse::<u32>() else {
        return true;
    };
    !Path::new(&format!("/proc/{pid}")).exists()
}

/// 在指定路径执行单实例抢占或唤醒已有实例（供生产代码与隔离单测共用）。
pub fn acquire_single_instance_at(
    socket_path: &Path,
    initial_cmd: ActivationCommand,
    cmd_tx: Sender<ActivationCommand>,
) -> Result<Option<Box<dyn InstanceGuard>>> {
    let lock_path = socket_path.with_extension("sock.lock");
    let _lock = acquire_lock_file(&lock_path)?;

    if let Ok(mut stream) = UnixStream::connect(socket_path) {
        let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
        let wire = encode_activation_wire(&initial_cmd);
        stream.write_all(wire.as_bytes())?;
        stream.flush()?;
        return Ok(None);
    }

    // 连接失败说明原 Socket 为崩溃残留的死 Socket，安全移除并重建监听。
    if socket_path.exists() {
        let _ = fs::remove_file(socket_path);
    }

    let listener = UnixListener::bind(socket_path)
        .with_context(|| format!("绑定单实例 Socket 失败: {}", socket_path.display()))?;

    std::thread::Builder::new()
        .name("otoha-studio-single-instance".into())
        .spawn(move || {
            for conn in listener.incoming().flatten() {
                let mut reader = BufReader::new(conn);
                let mut line = String::new();
                if reader.read_line(&mut line).is_ok()
                    && let Some(cmd) = decode_activation_wire(&line)
                {
                    let is_quit = matches!(cmd, ActivationCommand::Quit);
                    let _ = cmd_tx.send_blocking(cmd);
                    if is_quit {
                        break;
                    }
                }
            }
        })
        .context("启动单实例监听线程失败")?;

    Ok(Some(Box::new(UnixInstanceGuard {
        socket_path: socket_path.to_path_buf(),
    })))
}

/// 校验外部链接是否为安全的 `https://` URL，禁止控制字符、空白或命令行参数注入。
pub fn validate_external_https_url(url: &str) -> Result<()> {
    let trimmed = url.trim();
    if !trimmed.starts_with("https://") {
        bail!("仅允许打开 https:// 外部链接");
    }
    if trimmed.len() <= "https://".len() || trimmed.len() > 2048 {
        bail!("外部链接长度无效");
    }
    if trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        bail!("外部链接包含非法空白或控制字符");
    }
    Ok(())
}

fn autostart_entry_path() -> Result<PathBuf> {
    let dir = if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME")
        && !xdg.trim().is_empty()
    {
        PathBuf::from(xdg).join("autostart")
    } else {
        let home = std::env::var("HOME").context("无法读取 HOME 环境变量")?;
        PathBuf::from(home).join(".config/autostart")
    };
    Ok(dir.join("otoha-studio.desktop"))
}

fn resolve_autostart_exec() -> String {
    if let Ok(appimage) = std::env::var("APPIMAGE")
        && !appimage.trim().is_empty()
    {
        return appimage;
    }
    if let Ok(current_exe) = std::env::current_exe() {
        let otoha_home = std::env::var("OTOHA_HOME")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var("HOME")
                    .ok()
                    .filter(|s| !s.is_empty())
                    .map(|h| PathBuf::from(h).join(".otoha"))
            });
        if let Some(link) = otoha_home.map(|h| h.join("current/bin/otoha-studio"))
            && link.is_file()
            && fs::canonicalize(&link).ok() == fs::canonicalize(&current_exe).ok()
        {
            return link.to_string_lossy().into_owned();
        }
        return current_exe.to_string_lossy().into_owned();
    }
    "/usr/bin/otoha-studio".to_owned()
}

fn spawn_xdg_open(target: impl AsRef<std::ffi::OsStr>, desc: &str) -> Result<()> {
    Command::new("xdg-open")
        .arg(target)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .with_context(|| format!("调用 xdg-open {desc}失败"))?;
    Ok(())
}

/// 生成标准 XDG `.desktop` 开机最小化驻留托盘条目内容。
pub fn format_autostart_desktop_entry(exe_path: &str) -> String {
    let escaped = exe_path
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('%', "%%");
    format!(
        "[Desktop Entry]\nType=Application\nName=Otoha Studio\nExec=\"{escaped}\" --minimized\nIcon=otoha-studio\nTerminal=false\nX-GNOME-Autostart-enabled=true\n"
    )
}

impl DesktopHost for LinuxDesktopHost {
    fn acquire_single_instance(
        &self,
        initial_cmd: ActivationCommand,
        cmd_tx: Sender<ActivationCommand>,
    ) -> Result<Option<Box<dyn InstanceGuard>>> {
        let path = single_instance_socket_path();
        acquire_single_instance_at(&path, initial_cmd, cmd_tx)
    }

    fn sync_autostart(&self, enabled: bool) -> Result<()> {
        let entry = autostart_entry_path()?;
        if enabled {
            if let Some(parent) = entry.parent() {
                fs::create_dir_all(parent)?;
            }
            let content = format_autostart_desktop_entry(&resolve_autostart_exec());
            fs::write(&entry, content)?;
        } else if entry.is_file() {
            let _ = fs::remove_file(&entry);
        }
        Ok(())
    }

    fn open_external_url(&self, url: &str) -> Result<()> {
        validate_external_https_url(url)?;
        spawn_xdg_open(url.trim(), "打开外部链接")
    }

    fn open_local_dir(&self, dir: &Path) -> Result<()> {
        let canonical = fs::canonicalize(dir)
            .with_context(|| format!("目标目录不存在或无法访问: {}", dir.display()))?;
        if !canonical.is_dir() {
            bail!("目标路径不是目录: {}", canonical.display());
        }
        spawn_xdg_open(canonical.as_os_str(), "打开本地目录")
    }

    fn share_card_dir(&self) -> Result<PathBuf> {
        super::default_share_card_dir()
    }

    fn spawn_tray(
        &self,
        initial_snapshot: StudioSnapshot,
        cmd_tx: Sender<ActivationCommand>,
    ) -> Result<Option<Box<dyn TrayHandle>>> {
        spawn_linux_tray(initial_snapshot, cmd_tx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn socket_path_isolates_by_worker_socket_hash() {
        let base = Path::new("/run/user/1000");
        assert_eq!(
            build_socket_path(base, None),
            PathBuf::from("/run/user/1000/otoha-studio.sock")
        );
        let p1 = build_socket_path(base, Some("/tmp/w1.sock"));
        let p2 = build_socket_path(base, Some("/tmp/w2.sock"));
        assert_ne!(p1, p2);
        assert!(p1.file_name().unwrap().to_str().unwrap().starts_with("otoha-studio-"));
    }

    #[test]
    fn single_instance_recovers_dead_socket_and_forwards_second_launch() {
        let tmp = std::env::temp_dir().join(format!("otoha-studio-si-test-{}.sock", std::process::id()));
        let _ = fs::remove_file(&tmp);
        fs::write(&tmp, b"stale").unwrap();

        let (tx, rx) = async_channel::unbounded();
        let guard = acquire_single_instance_at(&tmp, ActivationCommand::Show, tx.clone())
            .expect("should heal stale socket")
            .expect("first launch should acquire ownership");
        let second = acquire_single_instance_at(
            &tmp,
            ActivationCommand::SwitchTab(crate::data::Route::Updates),
            tx,
        )
        .expect("second launch should forward");
        assert!(second.is_none());
        assert_eq!(
            rx.recv_blocking().expect("should receive forwarded cmd"),
            ActivationCommand::SwitchTab(crate::data::Route::Updates)
        );
        drop(guard);
        assert!(!tmp.exists());
    }

    #[test]
    fn external_url_validation_rejects_non_https_and_whitespace() {
        assert!(validate_external_https_url("https://github.com/otoha").is_ok());
        assert!(validate_external_https_url("http://example.com").is_err());
        assert!(validate_external_https_url("file:///etc/passwd").is_err());
        assert!(validate_external_https_url("https://example.com/a b").is_err());
    }

    #[test]
    fn desktop_entry_escapes_quotes_and_sets_minimized() {
        let content = format_autostart_desktop_entry("/home/u/.otoha/current/bin/otoha-studio");
        assert!(content.contains("Exec=\"/home/u/.otoha/current/bin/otoha-studio\" --minimized"));
        assert!(content.contains("X-GNOME-Autostart-enabled=true"));
    }
}
