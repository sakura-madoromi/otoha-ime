//! 比例进度条与步进数值调节行原语（`slider_track` / `slider_row`）。
//!
//! 组合矢量加减按钮、进度轨道与方案 B2 等宽数值展示，用于页大小、束宽、字号与阈值调节。

use gpui::{
    App, Div, ElementId, FontWeight, ParentElement, SharedString, StatefulInteractiveElement,
    Styled, Window, div, prelude::FluentBuilder, px, relative,
};

use crate::foundation::icons::IconName;
use crate::foundation::theme::FluentTheme;
use crate::layout::surface::mono_text;
use crate::widgets::button::{ButtonVariant, icon_button};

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

/// 构造步进数值调节控件（减号矢量按钮 + 进度条 + 等宽数值 + 加号矢量按钮）。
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

    let dec = icon_button(
        ElementId::Name(format!("{prefix}-dec").into()),
        IconName::Minus,
        ButtonVariant::Secondary,
        theme,
    )
    .when(!can_decrement, |d| d.opacity(0.4))
    .when(can_decrement, |d| d.on_click(move |_, w, cx| on_decrement(w, cx)));

    let inc = icon_button(
        ElementId::Name(format!("{prefix}-inc").into()),
        IconName::Plus,
        ButtonVariant::Secondary,
        theme,
    )
    .when(!can_increment, |d| d.opacity(0.4))
    .when(can_increment, |d| d.on_click(move |_, w, cx| on_increment(w, cx)));

    div()
        .flex()
        .items_center()
        .gap(px(8.0))
        .child(dec)
        .child(slider_track(ratio, theme))
        .child(
            mono_text(theme)
                .min_w(px(44.0))
                .pb(px(1.0))
                .text_size(px(12.5))
                .line_height(relative(1.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.text)
                .flex()
                .justify_center()
                .child(value_text.into()),
        )
        .child(inc)
}
