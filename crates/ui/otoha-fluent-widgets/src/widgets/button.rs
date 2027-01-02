//! Fluent 2 文本按钮与矢量图标按钮原语。
//!
//! 提供 Primary / Secondary / Ghost / Danger 四类语义变体，
//! 显式设置 `.line_height(relative(1.0))` 防止继承外层阅读行高导致 CJK 按钮文字下沉。

use gpui::{
    Div, ElementId, FontWeight, InteractiveElement, ParentElement, SharedString, Stateful,
    StatefulInteractiveElement, Styled, div, px, relative,
};

use crate::foundation::icons::{IconName, icon};
use crate::foundation::theme::FluentTheme;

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

fn apply_button_variant(
    base: Stateful<Div>,
    variant: ButtonVariant,
    theme: &FluentTheme,
) -> Stateful<Div> {
    match variant {
        ButtonVariant::Primary => {
            let (hover_bg, active_bg) = (theme.primary_hover, theme.primary_active);
            base.bg(theme.primary)
                .text_color(theme.text_on_color)
                .hover(move |s| s.bg(hover_bg))
                .active(move |s| s.bg(active_bg))
        }
        ButtonVariant::Secondary => {
            let (hover_bg, hover_border) = (theme.bg_elevated, theme.border_strong);
            base.bg(theme.bg_panel)
                .text_color(theme.text)
                .border_1()
                .border_color(theme.border_strong)
                .shadow(theme.card_shadows())
                .hover(move |s| s.bg(hover_bg).border_color(hover_border))
        }
        ButtonVariant::Ghost => {
            let (hover_bg, hover_text) = (theme.hover_tint, theme.text);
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

/// 构造 Fluent 2 文本按钮元素，调用方可继续链式挂载 `.on_click(...)` 与尺寸覆盖。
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
        .flex()
        .flex_shrink_0()
        .whitespace_nowrap()
        .items_center()
        .justify_center()
        .gap(px(6.0))
        .cursor_pointer()
        .text_size(px(13.0))
        .line_height(relative(1.0))
        .font_weight(FontWeight::MEDIUM)
        .child(label.into());
    apply_button_variant(base, variant, theme)
}

/// 构造轻量矢量 SVG 图标按钮（默认 `28px × 28px`，图标 `15px`）。
pub fn icon_button(
    id: impl Into<ElementId>,
    icon_name: IconName,
    variant: ButtonVariant,
    theme: &FluentTheme,
) -> Stateful<Div> {
    let fg = match variant {
        ButtonVariant::Primary => theme.text_on_color,
        ButtonVariant::Danger => theme.error,
        ButtonVariant::Ghost => theme.text_secondary,
        ButtonVariant::Secondary => theme.text,
    };
    let base = div()
        .id(id.into())
        .size(px(28.0))
        .rounded(theme.radius.sm)
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .child(icon(icon_name, px(15.0), fg));
    apply_button_variant(base, variant, theme)
}
