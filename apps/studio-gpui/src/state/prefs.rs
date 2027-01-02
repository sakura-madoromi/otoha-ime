//! Studio 界面私有偏好持久化（`studio_ui.json`）。
//!
//! 负责管理与输入法引擎配置相互独立的桌面界面偏好：
//! - 主题模式（深色 Graphite / 浅色 Cool Alabaster）；
//! - 关闭窗口时最小化驻留托盘（`minimize_to_tray`）；
//! - 开机自动最小化驻留托盘（`autostart_tray`）；
//! - 左侧导航栏折叠状态（`sidebar_collapsed`）。
//!
//! 所有写入均通过同目录临时文件落盘并原子重命名，避免中断产生半写入配置。

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::{Context, Result};
use otoha_fluent::ThemeMode;
use serde::{Deserialize, Serialize};

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// 持久化主题模式枚举，序列化为 `"dark"` / `"light"`。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PersistedThemeMode {
    /// 深色 Graphite 主题。
    #[default]
    Dark,
    /// 浅色 Cool Alabaster 主题。
    Light,
}

impl From<PersistedThemeMode> for ThemeMode {
    fn from(value: PersistedThemeMode) -> Self {
        match value {
            PersistedThemeMode::Dark => ThemeMode::Dark,
            PersistedThemeMode::Light => ThemeMode::Light,
        }
    }
}

impl From<ThemeMode> for PersistedThemeMode {
    fn from(value: ThemeMode) -> Self {
        match value {
            ThemeMode::Dark => PersistedThemeMode::Dark,
            ThemeMode::Light => PersistedThemeMode::Light,
        }
    }
}

/// Studio 私有界面偏好数据结构（兼容旧版 `studio_ui.json` 字段名）。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct StudioUiPrefs {
    /// 界面主题明暗模式。
    pub theme: PersistedThemeMode,
    /// 关闭主窗口时是否隐藏到系统托盘而不退出进程。
    pub minimize_to_tray: bool,
    /// 登录桌面后是否自动最小化驻留系统托盘。
    pub autostart_tray: bool,
    /// 左侧 `NavigationView` 导航栏是否处于折叠状态。
    pub sidebar_collapsed: bool,
}

impl StudioUiPrefs {
    /// 返回与 `otoha-fluent` 对齐的主题模式枚举。
    pub fn theme_mode(&self) -> ThemeMode {
        self.theme.into()
    }

    /// 返回当前用户默认的 `studio_ui.json` 路径（尊重 `XDG_CONFIG_HOME`）。
    pub fn default_path() -> PathBuf {
        if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME")
            && !xdg.trim().is_empty()
        {
            return PathBuf::from(xdg).join("otoha/studio_ui.json");
        }
        let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_owned());
        PathBuf::from(home).join(".config/otoha/studio_ui.json")
    }

    /// 从指定路径读取界面偏好；文件不存在或解析失败时返回默认值。
    pub fn load_from(path: &Path) -> Self {
        fs::read_to_string(path)
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default()
    }

    /// 以「临时文件写入 + `sync_all` + 原子重命名」方式将偏好保存至指定路径。
    pub fn save_to(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("创建配置目录失败: {}", parent.display()))?;
        }
        let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp_name = format!(
            ".studio_ui.{}.{}.tmp",
            std::process::id(),
            seq
        );
        let tmp_path = path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join(tmp_name);

        let payload = serde_json::to_vec_pretty(self).context("序列化界面偏好失败")?;
        let write_result = (|| -> Result<()> {
            let mut file = File::create(&tmp_path)
                .with_context(|| format!("创建临时偏好文件失败: {}", tmp_path.display()))?;
            file.write_all(&payload)?;
            file.sync_all()?;
            Ok(())
        })();

        if let Err(err) = write_result {
            let _ = fs::remove_file(&tmp_path);
            return Err(err);
        }

        if let Err(err) = fs::rename(&tmp_path, path) {
            let _ = fs::remove_file(&tmp_path);
            return Err(err)
                .with_context(|| format!("原子替换偏好文件失败: {}", path.display()));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefs_atomic_roundtrip_and_fallback_work() {
        let dir = std::env::temp_dir().join(format!(
            "otoha-studio-prefs-test-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("studio_ui.json");

        assert_eq!(StudioUiPrefs::load_from(&path), StudioUiPrefs::default());

        let prefs = StudioUiPrefs {
            theme: PersistedThemeMode::Light,
            minimize_to_tray: true,
            autostart_tray: true,
            sidebar_collapsed: true,
        };
        prefs.save_to(&path).expect("atomic save should succeed");
        assert_eq!(StudioUiPrefs::load_from(&path), prefs);

        // 损坏文件时安全回落至默认值。
        fs::write(&path, "{broken json").unwrap();
        assert_eq!(StudioUiPrefs::load_from(&path), StudioUiPrefs::default());

        let _ = fs::remove_dir_all(&dir);
    }
}
