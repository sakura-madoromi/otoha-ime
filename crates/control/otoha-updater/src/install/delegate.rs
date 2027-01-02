//! 便携安装环境路径解析、清单原子落盘与新版 `otohactl` 自举委托模块。
//!
//! 职责：解析 `OTOHA_HOME`/XDG 路径，原子写入 `install-manifest.json`，并在允许时将安装委托给新包内的 `bin/otohactl`。
//! 边界：不直接执行槽位切换或插件提权；受 `OTOHA_APPLY_BUNDLE_DELEGATED=1` 防递归保护。
//!
//! 许可证：GPL-3.0-or-later

use super::{
    ApplyBundleOptions, ApplyBundleOutcome, InstallManifest, InstallModePref,
    fcitx5_addon::atomic_write_bytes, otoha_home_dir,
};
use anyhow::{Context, Result};
use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

pub(crate) const DELEGATED_ENV: &str = "OTOHA_APPLY_BUNDLE_DELEGATED";

fn default_bin_dir() -> Option<PathBuf> {
    if let Ok(custom) = std::env::var("OTOHA_BIN_DIR")
        && !custom.trim().is_empty()
    {
        return Some(PathBuf::from(custom.trim()));
    }
    let home = std::env::var("HOME").ok()?;
    if home.is_empty() {
        return None;
    }
    Some(PathBuf::from(home).join(".local/bin"))
}

pub(crate) struct ApplyEnvPaths {
    pub(crate) otoha_home: PathBuf,
    pub(crate) bin_dir: Option<PathBuf>,
    pub(crate) xdg_data: PathBuf,
    pub(crate) xdg_config: PathBuf,
}

impl ApplyEnvPaths {
    pub(crate) fn from_env(bin_dir_override: Option<&Path>) -> Result<Self> {
        let otoha_home = otoha_home_dir().context("无法确定 ~/.otoha 安装目录")?;
        let home = std::env::var("HOME")
            .ok()
            .filter(|s| !s.is_empty())
            .context("无法确定 HOME 目录")?;
        let xdg_data = std::env::var("XDG_DATA_HOME")
            .ok()
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(&home).join(".local/share"));
        let xdg_config = std::env::var("XDG_CONFIG_HOME")
            .ok()
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(&home).join(".config"));
        let bin_dir = bin_dir_override
            .map(Path::to_path_buf)
            .or_else(default_bin_dir);
        Ok(Self {
            otoha_home,
            bin_dir,
            xdg_data,
            xdg_config,
        })
    }
}

pub(crate) fn write_manifest_atomic(path: &Path, manifest: &InstallManifest) -> Result<()> {
    let mut bytes = serde_json::to_vec_pretty(manifest)?;
    bytes.push(b'\n');
    atomic_write_bytes(path, &bytes, 0o644)
}

/// 尝试将落盘任务委托给新解压包内自带的新版 `bin/otohactl apply-bundle`（自举升级）。
pub(crate) fn try_delegate_to_extracted_ctl(
    staged_dir: &Path,
    opts: &ApplyBundleOptions,
) -> Option<Result<ApplyBundleOutcome>> {
    if std::env::var(DELEGATED_ENV).as_deref() == Ok("1") {
        return None;
    }
    let new_ctl = staged_dir.join("bin/otohactl");
    if !new_ctl.is_file() {
        return None;
    }
    let probe = Command::new(&new_ctl)
        .args(["apply-bundle", "--help"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .ok()?;
    if !probe.success() {
        return None;
    }

    let mut cmd = Command::new(&new_ctl);
    cmd.env(DELEGATED_ENV, "1")
        .args(["--json", "--endpoint", &opts.endpoint, "apply-bundle"])
        .arg("--staged-dir")
        .arg(staged_dir)
        .arg("--version")
        .arg(&opts.version)
        .arg("--mode")
        .arg(match opts.mode {
            InstallModePref::Auto => "auto",
            InstallModePref::System => "system",
            InstallModePref::User => "user",
        });
    if opts.gui {
        cmd.arg("--gui");
    }
    if opts.bootstrap {
        cmd.arg("--bootstrap");
    }
    if opts.relaunch_studio {
        cmd.arg("--relaunch-studio");
    }
    if opts.skip_service_restart {
        cmd.arg("--skip-service-restart");
    }
    if let Some(bdir) = &opts.bin_dir {
        cmd.arg("--bin-dir").arg(bdir);
    }

    let out = match cmd.stdout(Stdio::piped()).output() {
        Ok(o) => o,
        Err(e) => return Some(Err(e).context("委托新版 otohactl apply-bundle 执行失败")),
    };
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    if out.status.success()
        && let Ok(val) = serde_json::from_str::<serde_json::Value>(&stdout)
        && let Ok(outcome) = serde_json::from_value::<ApplyBundleOutcome>(val["outcome"].clone())
    {
        return Some(Ok(outcome));
    }
    if let Ok(val) = serde_json::from_str::<serde_json::Value>(&stdout)
        && let Some(err_msg) = val["error"].as_str()
    {
        return Some(Err(anyhow::anyhow!("{err_msg}")));
    }
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_owned();
    Some(Err(anyhow::anyhow!(
        "新版 otohactl apply-bundle 返回异常（{}）{}",
        out.status,
        if stderr.is_empty() {
            String::new()
        } else {
            format!("：{stderr}")
        }
    )))
}
