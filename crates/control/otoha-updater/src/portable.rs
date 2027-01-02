//! Linux 自托管便携安装目录探测与自更新安全阀。
//!
//! 职责：校验当前运行进程是否落在受 `install.sh` 托管的 `OTOHA_HOME` 目录且存在 `install-manifest.json`。
//! 边界：仅执行只读路径与规范化校验，实际解压与提权安装位于 [`crate::install`]。
//!
//! 许可证：GPL-3.0-or-later

#[cfg(unix)]
use std::path::PathBuf;
#[cfg(target_os = "linux")]
use std::{fs, path::Path};

/// 返回自托管安装根目录（优先 `OTOHA_HOME`，否则 `~/.otoha`，复用 `otoha-protocol` 单源解析）。
#[cfg(unix)]
pub fn otoha_home_dir() -> Option<PathBuf> {
    otoha_protocol::paths::otoha_home_dir()
}

/// 校验给定 `home` 与当前进程可执行路径是否属于受 `install.sh` 托管的便携安装。
///
/// 双重安全阀：存在 `install-manifest.json` 且可执行文件规范路径落在 `home` 目录内，
/// 防止源码 `target/release` 或发行版系统包误触发自更新覆盖 `~/.otoha`。
#[cfg(target_os = "linux")]
pub(crate) fn is_self_managed_linux_install_for(home: &Path, current_exe: &Path) -> bool {
    if !home.join("install-manifest.json").is_file() {
        return false;
    }
    let Ok(home_canon) = fs::canonicalize(home) else {
        return false;
    };
    let Ok(exe_canon) = fs::canonicalize(current_exe) else {
        return false;
    };
    exe_canon.starts_with(&home_canon)
}

/// 检测当前 Linux 进程是否为 `install.sh` 管理的自托管便携安装。
#[cfg(target_os = "linux")]
pub fn is_self_managed_linux_install() -> bool {
    let Some(home) = otoha_home_dir() else {
        return false;
    };
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    is_self_managed_linux_install_for(&home, &exe)
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn self_managed_gate_requires_manifest_and_exe_inside_otoha_home() {
        let base = std::env::temp_dir().join(format!(
            "otoha-portable-gate-{}",
            uuid::Uuid::new_v4()
        ));
        let home = base.join("otoha-home");
        let bin_dir = home.join("releases/v0.5.0-rc.2/bin");
        let ext_dir = base.join("dev-target");
        fs::create_dir_all(&bin_dir).unwrap();
        fs::create_dir_all(&ext_dir).unwrap();

        let home_exe = bin_dir.join("otoha-runtime");
        let ext_exe = ext_dir.join("otoha-runtime");
        fs::write(&home_exe, b"bin").unwrap();
        fs::write(&ext_exe, b"bin").unwrap();

        assert!(!is_self_managed_linux_install_for(&home, &home_exe));

        fs::write(home.join("install-manifest.json"), "{}\n").unwrap();
        assert!(is_self_managed_linux_install_for(&home, &home_exe));
        let cur_link = home.join("current");
        std::os::unix::fs::symlink(home.join("releases/v0.5.0-rc.2"), &cur_link).unwrap();
        assert!(is_self_managed_linux_install_for(
            &home,
            &cur_link.join("bin/otoha-runtime")
        ));

        assert!(!is_self_managed_linux_install_for(&home, &ext_exe));

        let _ = fs::remove_dir_all(&base);
    }
}
