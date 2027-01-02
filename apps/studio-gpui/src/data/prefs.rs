//! Studio 界面私有偏好持久化（`studio_ui.json`）。
//!
//! 负责管理与输入法引擎配置相互独立的桌面界面偏好：
//! - 主题模式（深色 Graphite / 浅色 Cool Alabaster）；
//! - 统计仪表板 12 模块自定义布局（`dashboard_layout`，兼容 3 套预设与归一化）；
//! - 关闭窗口时最小化驻留托盘（`minimize_to_tray`）；
//! - 开机自动最小化驻留托盘（`autostart_tray`）；
//! - 左侧导航栏折叠状态（`sidebar_collapsed`）；
//! - `fcitx5-otoha-ui` 候选框流畅外观 5 项偏好及未知扩展键透传。
//!
//! 所有写入均通过同目录临时文件落盘并原子重命名，避免中断产生半写入配置。

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::{Context, Result};
use otoha_fluent_widgets::foundation::ThemeMode;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::data::models::dashboard_layout::{
    DashboardPresetId, WidgetLayoutItem, build_dashboard_preset, normalize_layout,
};

const DEFAULT_FLUENT_UI_FONT_SIZE: f64 = 17.5;

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

fn default_dashboard_layout() -> Vec<WidgetLayoutItem> {
    build_dashboard_preset(DashboardPresetId::Minimal)
}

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

/// Studio 私有界面偏好数据结构（兼容旧版 `studio_ui.json` 字段名与 `fcitx5-otoha-ui` 候选框偏好）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StudioUiPrefs {
    /// 界面主题明暗模式。
    pub theme: PersistedThemeMode,
    /// 统计仪表板 12 模块自定义布局（与旧版 `studio_ui.json` 100% 字段兼容）。
    #[serde(default = "default_dashboard_layout")]
    pub dashboard_layout: Vec<WidgetLayoutItem>,
    /// 关闭主窗口时是否隐藏到系统托盘而不退出进程。
    pub minimize_to_tray: bool,
    /// 登录桌面后是否自动最小化驻留系统托盘。
    pub autostart_tray: bool,
    /// 左侧 `NavigationView` 导航栏是否处于折叠状态。
    pub sidebar_collapsed: bool,
    /// 是否启用 `fcitx5-otoha-ui` 流畅动效候选框。
    pub fcitx5_fluent_ui_enabled: bool,
    /// 流畅候选框主题模式（`"auto"` / `"dark"` / `"light"`）。
    pub fcitx5_fluent_ui_theme: String,
    /// 流畅候选框配色方案（`"otoha"` / `"sakura"`）。
    pub fcitx5_fluent_ui_palette: String,
    /// 流畅候选框基础字号（像素）。
    pub fcitx5_fluent_ui_font_size: f64,
    /// 流畅候选框是否开启减弱动效。
    pub fcitx5_fluent_ui_reduced_motion: bool,
    /// 流畅候选框动效模式（`"auto"` 自动性能感知 / `"full"` 完整 / `"reduced"` 减弱）。
    /// 缺省为 `None` 时自动按旧键 `fcitx5_fluent_ui_reduced_motion` 迁移兼容。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fcitx5_fluent_ui_motion_mode: Option<String>,
    /// 未知扩展字段透传（供未来新增键无损保留），避免保存时被静默清空。
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl Default for StudioUiPrefs {
    fn default() -> Self {
        Self {
            theme: PersistedThemeMode::default(),
            dashboard_layout: default_dashboard_layout(),
            minimize_to_tray: false,
            autostart_tray: false,
            sidebar_collapsed: false,
            fcitx5_fluent_ui_enabled: true,
            fcitx5_fluent_ui_theme: "auto".to_owned(),
            fcitx5_fluent_ui_palette: "otoha".to_owned(),
            fcitx5_fluent_ui_font_size: DEFAULT_FLUENT_UI_FONT_SIZE,
            fcitx5_fluent_ui_reduced_motion: false,
            fcitx5_fluent_ui_motion_mode: None,
            extra: BTreeMap::new(),
        }
    }
}

impl StudioUiPrefs {
    /// 返回与 `otoha-fluent-widgets` 对齐的主题模式枚举。
    pub fn theme_mode(&self) -> ThemeMode {
        self.theme.into()
    }

    /// 返回生效的流畅候选框动效模式（`"auto"` / `"full"` / `"reduced"`）。
    ///
    /// 当 `fcitx5_fluent_ui_motion_mode` 为合法三态值时优先使用；缺省或非法值时按旧键
    /// `fcitx5_fluent_ui_reduced_motion` 迁移（`true` 为 `"reduced"`，`false` 为 `"auto"`）。
    pub fn effective_fluent_ui_motion_mode(&self) -> &'static str {
        match self.fcitx5_fluent_ui_motion_mode.as_deref() {
            Some("auto") => "auto",
            Some("full") => "full",
            Some("reduced") => "reduced",
            _ => {
                if self.fcitx5_fluent_ui_reduced_motion {
                    "reduced"
                } else {
                    "auto"
                }
            }
        }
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

    /// 从指定路径读取界面偏好并对 `dashboard_layout` 执行归一化；文件不存在或损坏时返回默认值。
    pub fn load_from(path: &Path) -> Self {
        let mut prefs: Self = fs::read_to_string(path)
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default();
        prefs.dashboard_layout = normalize_layout(&prefs.dashboard_layout);
        prefs
    }

    /// 以「临时文件写入 + `sync_all` + 原子重命名」方式将偏好保存至指定路径。
    pub fn save_to(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("创建配置目录失败: {}", parent.display()))?;
        }
        let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp_name = format!(".studio_ui.{}.{}.tmp", std::process::id(), seq);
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
            ..StudioUiPrefs::default()
        };
        prefs.save_to(&path).expect("atomic save should succeed");
        assert_eq!(StudioUiPrefs::load_from(&path), prefs);

        fs::write(&path, "{broken json").unwrap();
        assert_eq!(StudioUiPrefs::load_from(&path), StudioUiPrefs::default());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn prefs_preserve_fluent_ui_fields_layout_and_unknown_keys_across_save() {
        let dir = std::env::temp_dir().join(format!(
            "otoha-studio-prefs-preserve-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("studio_ui.json");

        let seed = serde_json::json!({
            "theme": "dark",
            "minimize_to_tray": false,
            "autostart_tray": false,
            "fcitx5_fluent_ui_enabled": false,
            "fcitx5_fluent_ui_theme": "light",
            "fcitx5_fluent_ui_palette": "sakura",
            "fcitx5_fluent_ui_font_size": 19.0,
            "fcitx5_fluent_ui_reduced_motion": true,
            "dashboard_layout": [{"id": "speed_kpi", "enabled": true, "span": 6}],
            "future_plugin_flag": {"nested": 42}
        });
        fs::write(&path, serde_json::to_string_pretty(&seed).unwrap()).unwrap();

        let mut loaded = StudioUiPrefs::load_from(&path);
        assert!(!loaded.fcitx5_fluent_ui_enabled);
        assert_eq!(loaded.fcitx5_fluent_ui_theme, "light");
        assert_eq!(loaded.fcitx5_fluent_ui_palette, "sakura");
        assert_eq!(loaded.fcitx5_fluent_ui_font_size, 19.0);
        assert!(loaded.fcitx5_fluent_ui_reduced_motion);
        assert_eq!(loaded.dashboard_layout.len(), 12);
        assert_eq!(loaded.dashboard_layout[0].id, "speed_kpi");
        assert_eq!(loaded.dashboard_layout[0].span, 6);
        assert!(loaded.dashboard_layout[0].enabled);
        assert!(loaded.extra.contains_key("future_plugin_flag"));

        loaded.theme = PersistedThemeMode::Light;
        loaded.sidebar_collapsed = true;
        loaded.save_to(&path).unwrap();

        let raw: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(raw["theme"], "light");
        assert_eq!(raw["sidebar_collapsed"], true);
        assert_eq!(raw["fcitx5_fluent_ui_enabled"], false);
        assert_eq!(raw["fcitx5_fluent_ui_theme"], "light");
        assert_eq!(raw["fcitx5_fluent_ui_palette"], "sakura");
        assert_eq!(raw["fcitx5_fluent_ui_font_size"], 19.0);
        assert_eq!(raw["fcitx5_fluent_ui_reduced_motion"], true);
        assert_eq!(raw["dashboard_layout"][0]["id"], "speed_kpi");
        assert_eq!(raw["dashboard_layout"][0]["span"], 6);
        assert_eq!(raw["future_plugin_flag"], seed["future_plugin_flag"]);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn prefs_missing_fluent_ui_fields_use_expected_defaults() {
        let parsed: StudioUiPrefs = serde_json::from_str(r#"{"theme":"light"}"#).unwrap();
        assert_eq!(parsed.theme, PersistedThemeMode::Light);
        assert!(parsed.fcitx5_fluent_ui_enabled);
        assert_eq!(parsed.fcitx5_fluent_ui_theme, "auto");
        assert_eq!(parsed.fcitx5_fluent_ui_palette, "otoha");
        assert_eq!(parsed.fcitx5_fluent_ui_font_size, 17.5);
        assert!(!parsed.fcitx5_fluent_ui_reduced_motion);
        assert_eq!(parsed.fcitx5_fluent_ui_motion_mode, None);
        assert_eq!(parsed.effective_fluent_ui_motion_mode(), "auto");
        assert_eq!(parsed.dashboard_layout.len(), 12);
        assert!(parsed.extra.is_empty());
    }

    #[test]
    fn prefs_motion_mode_migrates_legacy_roundtrips_and_preserves_unknown() {
        let legacy_reduced: StudioUiPrefs =
            serde_json::from_str(r#"{"fcitx5_fluent_ui_reduced_motion":true}"#).unwrap();
        assert_eq!(legacy_reduced.fcitx5_fluent_ui_motion_mode, None);
        assert_eq!(legacy_reduced.effective_fluent_ui_motion_mode(), "reduced");

        let legacy_auto: StudioUiPrefs =
            serde_json::from_str(r#"{"fcitx5_fluent_ui_reduced_motion":false}"#).unwrap();
        assert_eq!(legacy_auto.fcitx5_fluent_ui_motion_mode, None);
        assert_eq!(legacy_auto.effective_fluent_ui_motion_mode(), "auto");

        let invalid_fallback: StudioUiPrefs = serde_json::from_str(
            r#"{"fcitx5_fluent_ui_reduced_motion":true,"fcitx5_fluent_ui_motion_mode":"turbo"}"#,
        )
        .unwrap();
        assert_eq!(invalid_fallback.effective_fluent_ui_motion_mode(), "reduced");

        let dir = std::env::temp_dir().join(format!(
            "otoha-studio-prefs-motion-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("studio_ui.json");

        let mut prefs = StudioUiPrefs {
            fcitx5_fluent_ui_motion_mode: Some("full".to_owned()),
            ..StudioUiPrefs::default()
        };
        prefs
            .extra
            .insert("unknown_ext".to_owned(), serde_json::json!({"flag": true}));
        prefs.save_to(&path).expect("save motion_mode");

        let loaded = StudioUiPrefs::load_from(&path);
        assert_eq!(loaded.fcitx5_fluent_ui_motion_mode.as_deref(), Some("full"));
        assert_eq!(loaded.effective_fluent_ui_motion_mode(), "full");
        assert_eq!(loaded.extra.get("unknown_ext"), Some(&serde_json::json!({"flag": true})));

        let raw: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(raw["fcitx5_fluent_ui_motion_mode"], "full");
        assert_eq!(raw["unknown_ext"], serde_json::json!({"flag": true}));

        let _ = fs::remove_dir_all(&dir);
    }
}
