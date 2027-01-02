//! 统计仪表板视图局部状态（`gpui::Global`）与分享卡片 1× 预览缓存。

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::sync::Arc;

use gpui::{App, AppContext, Context, Entity, Global, Image, ImageFormat, Subscription};
use otoha_fluent_widgets::{FluentTextInput, FluentTheme, TextInputEvent, ThemeMode};

use crate::data::{
    ShareCardAspect, ShareCardOptions, ShareCardTheme, StatsReport, build_share_card_svg,
    rasterize_share_card_png,
};
use crate::shell::StudioAppShell;

/// 每日趋势图右侧叠层指标类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum DailyOverlay {
    /// 首选命中率（`0..=100%`）。
    #[default]
    Top1,
    /// 每日平均字速（字/分）。
    Cpm,
}

impl DailyOverlay {
    /// 返回分段控件稳定键名。
    pub(super) fn as_key(self) -> &'static str {
        match self {
            Self::Top1 => "top1",
            Self::Cpm => "cpm",
        }
    }

    /// 按分段控件键名解析。
    pub(super) fn from_key(key: &str) -> Self {
        match key {
            "cpm" => Self::Cpm,
            _ => Self::Top1,
        }
    }
}

/// 里程碑卡片脱敏导出格式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ExportFormat {
    /// JSON 报表。
    Json,
    /// CSV 报表。
    Csv,
}

/// 分享卡片弹窗操作反馈语义级别。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ShareFeedbackTone {
    /// 成功。
    Ok,
    /// 告警。
    #[allow(dead_code)]
    Warn,
    /// 错误。
    Error,
}

/// 缓存后的分享卡片 1× 预览位图（按报表与选项哈希复用）。
#[derive(Clone)]
pub(super) struct CachedSharePreview {
    /// 生成该预览图时的内容与选项哈希。
    pub(super) hash: u64,
    /// GPUI 可直接渲染的 PNG 位图对象。
    pub(super) image: Arc<Image>,
}

/// 统计仪表板视图私有交互态，挂载为 `gpui::Global` 以保持 `dashboard::render` 签名稳定。
pub(super) struct DashboardUiState {
    /// 是否处于卡片顺序/宽窄编辑态。
    pub(super) edit_mode: bool,
    /// 模块自定义弹窗是否打开。
    pub(super) customizer_open: bool,
    /// 模块自定义弹窗打开代数（驱动入场动画）。
    pub(super) customizer_seq: u64,
    /// 分享卡片弹窗是否打开。
    pub(super) share_open: bool,
    /// 分享卡片弹窗打开代数（驱动入场动画）。
    pub(super) share_seq: u64,
    /// 每日趋势图右侧叠层指标。
    pub(super) daily_overlay: DailyOverlay,
    /// 每日趋势图当前鼠标悬停列索引。
    pub(super) daily_hovered: Option<usize>,
    /// 最近一次复制成功的导出格式（1.8 秒绿勾反馈）。
    pub(super) copied_format: Option<ExportFormat>,
    /// 复制提示定时器代次。
    pub(super) copied_seq: u64,
    /// 「清空统计」4 秒二次确认态。
    pub(super) confirming_reset: bool,
    /// 清空确认定时器代次。
    pub(super) reset_seq: u64,
    /// 分享卡片主题。
    pub(super) share_theme: ShareCardTheme,
    /// 分享卡片画幅比例。
    pub(super) share_aspect: ShareCardAspect,
    /// 是否显示主力输入方案。
    pub(super) share_show_scheme: bool,
    /// 是否显示主力模型名。
    pub(super) share_show_model: bool,
    /// 是否附带自定义署名。
    pub(super) share_show_signature: bool,
    /// 自定义署名当前文本。
    pub(super) share_signature_text: String,
    /// 署名输入框实体（懒初始化）。
    pub(super) share_signature_input: Option<Entity<FluentTextInput>>,
    /// 输入框变化订阅句柄。
    pub(super) _share_signature_sub: Option<Subscription>,
    /// 输入框最近一次同步的主题模式。
    pub(super) share_input_theme_mode: Option<ThemeMode>,
    /// 缓存的 1× 预览 PNG 图像。
    pub(super) share_preview_cache: Option<CachedSharePreview>,
    /// 复制 PNG 成功 2 秒反馈状态。
    pub(super) share_copied_png: bool,
    /// 复制 PNG 反馈定时器代次。
    pub(super) share_copied_seq: u64,
    /// 分享弹窗底部反馈提示。
    pub(super) share_feedback: Option<(ShareFeedbackTone, String)>,
    /// 最近一次成功保存的文件路径。
    pub(super) share_saved_path: Option<PathBuf>,
    /// 最近一次成功保存的目录路径。
    pub(super) share_saved_dir: Option<PathBuf>,
}

impl Default for DashboardUiState {
    fn default() -> Self {
        Self {
            edit_mode: false,
            customizer_open: false,
            customizer_seq: 0,
            share_open: false,
            share_seq: 0,
            daily_overlay: DailyOverlay::Top1,
            daily_hovered: None,
            copied_format: None,
            copied_seq: 0,
            confirming_reset: false,
            reset_seq: 0,
            share_theme: ShareCardTheme::Dark,
            share_aspect: ShareCardAspect::Landscape,
            share_show_scheme: true,
            share_show_model: true,
            share_show_signature: false,
            share_signature_text: String::new(),
            share_signature_input: None,
            _share_signature_sub: None,
            share_input_theme_mode: None,
            share_preview_cache: None,
            share_copied_png: false,
            share_copied_seq: 0,
            share_feedback: None,
            share_saved_path: None,
            share_saved_dir: None,
        }
    }
}

impl Global for DashboardUiState {}

/// 确保 `DashboardUiState` 已注册到 `App` 全局存储。
pub(super) fn ensure_ui_state(cx: &mut App) {
    if !cx.has_global::<DashboardUiState>() {
        cx.set_global(DashboardUiState::default());
    }
}

/// 读取 `DashboardUiState` 不可变快照。
pub(super) fn with_ui_state<R>(cx: &mut App, f: impl FnOnce(&DashboardUiState) -> R) -> R {
    ensure_ui_state(cx);
    f(cx.global::<DashboardUiState>())
}

/// 可变更新 `DashboardUiState`。
pub(super) fn update_ui_state<R>(cx: &mut App, f: impl FnOnce(&mut DashboardUiState) -> R) -> R {
    ensure_ui_state(cx);
    f(cx.global_mut::<DashboardUiState>())
}

/// 确保分享卡片署名输入框已创建、主题已同步并绑定实时预览订阅。
pub(super) fn ensure_signature_input(
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Entity<FluentTextInput> {
    ensure_ui_state(cx);
    let existing = cx.global::<DashboardUiState>().share_signature_input.clone();
    if let Some(input) = existing {
        if cx.global::<DashboardUiState>().share_input_theme_mode != Some(theme.mode) {
            let t = *theme;
            input.update(cx, |i, cx| i.set_theme(t, cx));
            cx.global_mut::<DashboardUiState>().share_input_theme_mode = Some(theme.mode);
        }
        return input;
    }

    let initial = cx.global::<DashboardUiState>().share_signature_text.clone();
    let t = *theme;
    let input = cx.new(|cx| {
        FluentTextInput::with_value(initial, "如 @你的 ID（最多 32 字）", t, cx)
    });
    let sub = cx.subscribe(&input, |_shell, _entity, ev: &TextInputEvent, cx| {
        if let TextInputEvent::Changed(next) = ev {
            let truncated: String = next.chars().take(32).collect();
            update_ui_state(cx, |st| st.share_signature_text = truncated);
            cx.notify();
        }
    });
    update_ui_state(cx, |st| {
        st.share_signature_input = Some(input.clone());
        st._share_signature_sub = Some(sub);
        st.share_input_theme_mode = Some(theme.mode);
    });
    input
}

/// 打开分享卡片弹窗并将卡片主题同步为当前 Studio 明暗主题。
pub(super) fn open_share_modal(theme_mode: ThemeMode, cx: &mut App) {
    update_ui_state(cx, |st| {
        st.share_open = true;
        st.share_seq = st.share_seq.wrapping_add(1);
        st.share_theme = match theme_mode {
            ThemeMode::Light => ShareCardTheme::Light,
            ThemeMode::Dark => ShareCardTheme::Dark,
        };
        st.share_feedback = None;
        st.share_saved_path = None;
        st.share_copied_png = false;
    });
}

/// 构造当前分享卡片渲染选项。
pub(super) fn current_share_options(
    st: &DashboardUiState,
    runtime_version: &str,
) -> ShareCardOptions {
    let app_version = if runtime_version.trim().is_empty() {
        env!("OTOHA_BUILD_VERSION").to_owned()
    } else {
        runtime_version.trim().to_owned()
    };
    ShareCardOptions {
        theme: st.share_theme,
        aspect: st.share_aspect,
        show_scheme: st.share_show_scheme,
        show_model: st.share_show_model,
        show_signature: st.share_show_signature,
        signature: st.share_signature_text.clone(),
        app_version,
    }
}

/// 按报表与选项计算缓存键并懒生成 1× PNG 预览图像。
pub(super) fn cached_share_preview(
    report: &StatsReport,
    opts: &ShareCardOptions,
    cx: &mut App,
) -> Result<Arc<Image>, String> {
    let mut hasher = DefaultHasher::new();
    if let Ok(json) = serde_json::to_string(report) {
        json.hash(&mut hasher);
    }
    if let Ok(opt_json) = serde_json::to_string(opts) {
        opt_json.hash(&mut hasher);
    }
    let key = hasher.finish();

    let hit = with_ui_state(cx, |st| {
        st.share_preview_cache
            .as_ref()
            .filter(|c| c.hash == key)
            .map(|c| Arc::clone(&c.image))
    });
    if let Some(img) = hit {
        return Ok(img);
    }

    let svg = build_share_card_svg(report, opts);
    let png = rasterize_share_card_png(&svg, 1.0).map_err(|e| format!("预览渲染失败：{e}"))?;
    let image = Arc::new(Image::from_bytes(ImageFormat::Png, png));
    update_ui_state(cx, |st| {
        st.share_preview_cache =
            Some(CachedSharePreview { hash: key, image: Arc::clone(&image) });
    });
    Ok(image)
}
