//! Linux 可执行文件定位与 `PATH` 探测模块。
//!
//! 职责：按环境变量覆盖、`~/.otoha/current/bin` 稳定软链、兄弟目录、用户目录、系统路径与 `PATH` 优先级查找可执行文件。
//! 边界：只读校验文件元数据与 POSIX 可执行位，不启动子进程，不依赖外部 `which` 命令。
//!
//! 许可证：GPL-3.0-or-later

use anyhow::{Result, bail};
use otoha_protocol::paths::{home_dir, otoha_home_dir};
use std::{
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};

/// 判断路径是否指向普通文件且具备任一 POSIX 可执行权限位（`0o111`）。
pub fn is_executable_file(path: &Path) -> bool {
    path.metadata()
        .is_ok_and(|m| m.is_file() && (m.permissions().mode() & 0o111) != 0)
}

/// 返回 `~/.otoha/current/bin/<name>` 稳定软链路径（若存在且可执行），避免 systemd 单元锁死单个版本目录。
fn stable_otoha_current_bin(name: &str) -> Option<PathBuf> {
    let cand = otoha_home_dir()?.join("current/bin").join(name);
    if is_executable_file(&cand) {
        Some(cand)
    } else {
        None
    }
}

/// 按统一优先级查找 Linux Otoha 同组可执行文件（检查可执行位，支持 `OTOHA_HOME` 与 `PATH`）。
///
/// 若 `env_override` 已设置但指向的路径不存在或不可执行，立即返回错误而非静默回退。
pub fn locate_bin(name: &str, env_override: Option<&str>) -> Result<PathBuf> {
    if let Some(var) = env_override
        && let Ok(env_bin) = std::env::var(var)
        && !env_bin.trim().is_empty()
    {
        let p = PathBuf::from(env_bin.trim());
        if is_executable_file(&p) {
            return Ok(p);
        }
        bail!("{var} 指向的可执行文件不存在或不可执行：{env_bin}");
    }
    if let Some(stable) = stable_otoha_current_bin(name) {
        return Ok(stable);
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let adjacent = dir.join(name);
        if is_executable_file(&adjacent) {
            return Ok(adjacent);
        }
    }
    if let Some(home) = home_dir() {
        let local_bin = home.join(".local/bin").join(name);
        if is_executable_file(&local_bin) {
            return Ok(local_bin);
        }
    }
    for dir in [
        "/usr/lib/otoha",
        "/usr/lib64/otoha",
        "/usr/local/bin",
        "/usr/bin",
    ] {
        let p = Path::new(dir).join(name);
        if is_executable_file(&p) {
            return Ok(p);
        }
    }
    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let cand = dir.join(name);
            if is_executable_file(&cand) {
                return Ok(cand);
            }
        }
    }
    Ok(PathBuf::from(name))
}

/// 按优先级查找 Linux `otoha-runtime` 可执行文件路径（支持 `OTOHA_RUNTIME_BIN` 覆盖）。
pub fn locate_runtime_bin() -> Result<PathBuf> {
    locate_bin("otoha-runtime", Some("OTOHA_RUNTIME_BIN"))
}

/// 遍历 `PATH` 判断给定命令是否存在且具备可执行权限（不依赖外部 `which`）。
pub fn command_in_path(name: &str) -> bool {
    let Some(path_var) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&path_var).any(|dir| is_executable_file(&dir.join(name)))
}

#[cfg(test)]
mod tests {
    use super::command_in_path;

    #[test]
    fn command_in_path_finds_sh_without_external_which() {
        assert!(command_in_path("sh"));
        assert!(!command_in_path("otoha-nonexistent-binary-9f8e7d6c"));
    }
}
