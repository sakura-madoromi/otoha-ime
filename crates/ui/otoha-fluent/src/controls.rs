//! 通用交互控件原语。
//!
//! 实现 `DESIGN.md` 中的核心 Fluent 2 原子控件：
//! - `button`：四类语义按钮（Primary / Secondary / Ghost / Danger）；
//! - `toggle_switch`：WinUI 3 `40px × 22px` 胶囊开关；
//! - `segmented_control`：下沉轨道 + 抬升胶囊的多选项分段控制器；
//! - `status_badge`：六种 WCAG AA 语义状态胶囊（可选状态圆点）；
//! - `slider_row` / `slider_track`：步进数值调节行与可视化进度条。

use std::rc::Rc;

use gpui::{
    App, Div, ElementId, FontWeight, Hsla, InteractiveElement, ParentElement, SharedString,
    Stateful, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
    relative,
};

use crate::theme::FluentTheme;

/// 按钮语义变体。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ButtonVariant {
    /// Otoha Teal 主操作实心填充按钮。
    Primary,
    /// 带 WinUI 3 方向性高光边框的次级按钮。
    #[default]
    Secondary,
    /// 无边框轻量透明按钮，仅悬停时显示底色。
    Ghost,
    /// 破坏性操作警告按钮（错误语义着色）。
    Danger,
}

/// 状态胶囊语义色板。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BadgeTone {
    /// 主交互色（Otoha Teal）。
    Primary,
    /// 在线 / 正常状态（Signal Green）。
    Signal,
    /// 需要注意 / 警告状态（Amber）。
    Warning,
    /// 错误 / 离线 / 破坏状态（Crimson）。
    Error,
    /// 信息提示状态（Blue）。
    Info,
    /// 中性辅助标签。
    #[default]
    Neutral,
}

/// 分段控制器的单个选项定义。
#[derive(Debug, Clone)]
pub struct SegmentOption {
    /// 选项唯一键值。
    pub id: SharedString,
    /// 选项显示文案。
    pub label: SharedString,
}

impl SegmentOption {
    /// 构造分段选项。
    pub fn new(id: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
        }
    }
}

/// 构造 Fluent 2 按钮元素，调用方可继续链式挂载 `.on_click(...)` 与尺寸覆盖。
pub fn button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    variant: ButtonVariant,
    theme: &FluentTheme,
) -> Stateful<Div> {
    let base = div()
        .id(id.into())
        .h(px(32.0))
        .px(px(12.0))
        .rounded(theme.radius.sm)
        .flex().flex_shrink_0().whitespace_nowrap()
        .items_center()
        .justify_center()
        .gap(px(6.0))
        .cursor_pointer()
        .text_size(px(13.0))
        .font_weight(FontWeight::MEDIUM)
        .child(label.into());

    match variant {
        ButtonVariant::Primary => {
            let hover_bg = theme.primary_hover;
            let active_bg = theme.primary_active;
            base.bg(theme.primary)
                .text_color(theme.text_on_color)
                .hover(move |s| s.bg(hover_bg))
                .active(move |s| s.bg(active_bg))
        }
        ButtonVariant::Secondary => {
            let hover_bg = theme.bg_elevated;
            let hover_border = theme.border_strong;
            base.bg(theme.bg_panel)
                .text_color(theme.text)
                .border_1()
                .border_color(theme.border_strong)
                .shadow(theme.card_shadows())
                .hover(move |s| s.bg(hover_bg).border_color(hover_border))
        }
        ButtonVariant::Ghost => {
            let hover_bg = theme.hover_tint;
            let hover_text = theme.text;
            base.text_color(theme.text_secondary)
                .hover(move |s| s.bg(hover_bg).text_color(hover_text))
        }
        ButtonVariant::Danger => {
            let hover_border = theme.error;
            base.bg(theme.error_bg)
                .text_color(theme.error)
                .border_1()
                .border_color(theme.border)
                .hover(move |s| s.border_color(hover_border))
        }
    }
}

/// 构造 WinUI 3 风格胶囊开关（`40px × 22px`）。
///
/// 返回 `Stateful<Div>` 便于调用方直接绑定 `.on_click(...)` 切换布尔状态；
/// `disabled` 为 `true` 时降低不透明度并取消手形光标。
pub fn toggle_switch(
    id: impl Into<ElementId>,
    checked: bool,
    disabled: bool,
    theme: &FluentTheme,
) -> Stateful<Div> {
    let track_bg = if checked { theme.primary } else { theme.bg_sunken };
    let track_border = if checked { theme.primary } else { theme.border_strong };
    let thumb_color = if checked { theme.text_on_color } else { theme.text_secondary };
    let hover_bg = if checked { theme.primary_hover } else { theme.bg_elevated };

    div()
        .id(id.into())
        .w(px(40.0))
        .h(px(22.0)).flex_shrink_0()
        .px(px(3.0))
        .rounded(px(999.0))
        .bg(track_bg)
        .border_1()
        .border_color(track_border)
        .flex()
        .items_center()
        .when(checked, |d| d.justify_end())
        .when(!checked, |d| d.justify_start())
        .when(disabled, |d| d.opacity(0.45))
        .when(!disabled, |d| d.cursor_pointer().hover(move |s| s.bg(hover_bg)))
        .child(div().w(px(14.0)).h(px(14.0)).rounded(px(999.0)).bg(thumb_color))
}

/// 构造多选项分段选择器（下沉轨道 + 抬升选中胶囊）。
///
/// 点击任意未选或已选项后触发 `on_select(option_id, window, cx)`。
pub fn segmented_control<F>(
    id_prefix: impl Into<SharedString>,
    options: &[SegmentOption],
    selected_id: &str,
    theme: &FluentTheme,
    on_select: F,
) -> Div
where
    F: Fn(SharedString, &mut Window, &mut App) + 'static,
{
    let prefix = id_prefix.into();
    let on_select = Rc::new(on_select);

    let mut track = div().flex_shrink_0()
        .bg(theme.bg_sunken)
        .rounded(theme.radius.md)
        .border_1()
        .border_color(theme.border_subtle)
        .p(px(3.0))
        .flex()
        .items_center()
        .gap(px(2.0));

    for opt in options {
        let is_selected = opt.id.as_ref() == selected_id;
        let opt_id = opt.id.clone();
        let cb = Rc::clone(&on_select);
        let hover_text = theme.text;

        let item = div()
            .id(ElementId::Name(format!("{prefix}-{}", opt.id).into()))
            .h(px(26.0))
            .px(px(10.0))
            .rounded(theme.radius.sm)
            .flex().flex_shrink_0().whitespace_nowrap()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .text_size(px(12.5))
            .when(is_selected, |d| {
                d.bg(theme.bg_elevated)
                    .text_color(theme.text)
                    .font_weight(FontWeight::MEDIUM)
                    .shadow(theme.segment_shadows())
            })
            .when(!is_selected, |d| {
                d.text_color(theme.text_secondary)
                    .hover(move |s| s.text_color(hover_text))
            })
            .on_click(move |_ev, window, cx| {
                cb(opt_id.clone(), window, cx);
            })
            .child(opt.label.clone());

        track = track.child(item);
    }

    track
}

/// 解析状态胶囊对应的 `(前景文字/圆点色, 浅底背景色)`。
fn badge_colors(tone: BadgeTone, theme: &FluentTheme) -> (Hsla, Hsla) {
    match tone {
        BadgeTone::Primary => (theme.primary, theme.primary_bg),
        BadgeTone::Signal => (theme.signal, theme.signal_bg),
        BadgeTone::Warning => (theme.warning, theme.warning_bg),
        BadgeTone::Error => (theme.error, theme.error_bg),
        BadgeTone::Info => (theme.info, theme.info_bg),
        BadgeTone::Neutral => (theme.text_secondary, theme.neutral_bg),
    }
}

/// 构造语义状态胶囊（`StatusBadge`）。
///
/// 当 `show_dot` 为 `true` 时在文案左侧绘制 `6px` 语义圆点。
pub fn status_badge(
    label: impl Into<SharedString>,
    tone: BadgeTone,
    show_dot: bool,
    theme: &FluentTheme,
) -> Div {
    let (fg, bg) = badge_colors(tone, theme);

    div()
        .px(px(8.0))
        .py(px(2.0))
        .rounded(px(999.0))
        .bg(bg)
        .text_color(fg)
        .text_size(px(11.5))
        .font_weight(FontWeight::MEDIUM)
        .flex().flex_shrink_0().whitespace_nowrap()
        .items_center()
        .gap(px(5.0))
        .when(show_dot, |d| {
            d.child(div().w(px(6.0)).h(px(6.0)).rounded(px(999.0)).bg(fg))
        })
        .child(label.into())
}

/// 构造只读比例进度条（用于 `slider_row` 或指标占比展示）。
///
/// `ratio` 自动夹紧至 `[0.0, 1.0]`。
pub fn slider_track(ratio: f32, theme: &FluentTheme) -> Div {
    let clamped = ratio.clamp(0.0, 1.0);
    div()
        .w(px(108.0))
        .h(px(4.0))
        .rounded(px(999.0))
        .bg(theme.bg_sunken)
        .border_1()
        .border_color(theme.border_subtle)
        .overflow_hidden()
        .child(
            div()
                .h_full()
                .w(relative(clamped))
                .rounded(px(999.0))
                .bg(theme.primary),
        )
}

/// 构造步进数值调节控件（减号按钮 + 进度条 + 等宽数值 + 加号按钮）。
///
/// 适用于候选词数量、字体大小、推理并发等离散或步进参数调节。
#[allow(clippy::too_many_arguments)]
pub fn slider_row<FD, FI>(
    id_prefix: impl Into<SharedString>,
    value_text: impl Into<SharedString>,
    ratio: f32,
    can_decrement: bool,
    can_increment: bool,
    theme: &FluentTheme,
    on_decrement: FD,
    on_increment: FI,
) -> Div
where
    FD: Fn(&mut Window, &mut App) + 'static,
    FI: Fn(&mut Window, &mut App) + 'static,
{
    let prefix = id_prefix.into();

    let dec = button(
        ElementId::Name(format!("{prefix}-dec").into()),
        "−",
        ButtonVariant::Secondary,
        theme,
    )
    .size(px(28.0))
    .px(px(0.0))
    .when(!can_decrement, |d| d.opacity(0.4))
    .when(can_decrement, |d| d.on_click(move |_, w, cx| on_decrement(w, cx)));

    let inc = button(
        ElementId::Name(format!("{prefix}-inc").into()),
        "+",
        ButtonVariant::Secondary,
        theme,
    )
    .size(px(28.0))
    .px(px(0.0))
    .when(!can_increment, |d| d.opacity(0.4))
    .when(can_increment, |d| d.on_click(move |_, w, cx| on_increment(w, cx)));

    div()
        .flex()
        .items_center()
        .gap(px(8.0))
        .child(dec)
        .child(slider_track(ratio, theme))
        .child(
            div()
                .min_w(px(40.0))
                .text_size(px(12.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.text)
                .flex()
                .justify_center()
                .child(value_text.into()),
        )
        .child(inc)
}
