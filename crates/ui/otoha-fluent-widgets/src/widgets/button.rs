//! Fluent 2 文本按钮、图文按钮与矢量图标按钮原语。
//!
//! - 提供 `Primary` / `Secondary` / `Ghost` / `Danger` / `CloseGhost` 五类语义变体；
//! - 显式约束 `.line_height(relative(1.0))` 并对内层文字施加 `pb(px(1.0))` 光学居中修正；
//! - 按压态保持外层盒子与命中区完全不动，通过阴影收敛 + 内层 `.group_active(grp, |s| s.top(px(1.0)))`
//!   提供零抖动物理下压触感。

use gpui::{
    Div, ElementId, FontWeight, Hsla, InteractiveElement, ParentElement, SharedString, Stateful,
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
    /// 窗口关闭等轻量幽灵按钮，悬停/按压切换为错误语义底色与前景（避免二次 `.hover()` 冲突）。
    CloseGhost,
}

fn button_fg(variant: ButtonVariant, theme: &FluentTheme) -> Hsla {
    match variant {
        ButtonVariant::Primary => theme.text_on_color,
        ButtonVariant::Danger => theme.error,
        ButtonVariant::Secondary | ButtonVariant::Ghost | ButtonVariant::CloseGhost => {
            theme.text_secondary
        }
    }
}

fn apply_button_variant(
    base: Stateful<Div>,
    variant: ButtonVariant,
    theme: &FluentTheme,
) -> Stateful<Div> {
    let pressed_shadows = theme.pressed_btn_shadows();
    match variant {
        ButtonVariant::Primary => {
            let (hover_bg, active_bg) = (theme.primary_hover, theme.primary_active);
            base.bg(theme.primary)
                .text_color(theme.text_on_color)
                .shadow(theme.primary_btn_shadows())
                .hover(move |s| s.bg(hover_bg))
                .active(move |s| s.bg(active_bg).shadow(pressed_shadows))
        }
        ButtonVariant::Secondary => {
            let (hover_bg, hover_border, hover_fg) =
                (theme.bg_elevated, theme.border_strong, theme.text);
            let active_bg = theme.bg_sunken;
            base.bg(theme.bg_panel)
                .text_color(theme.text_secondary)
                .border_1()
                .border_color(theme.border)
                .shadow(theme.card_shadows())
                .hover(move |s| s.bg(hover_bg).border_color(hover_border).text_color(hover_fg))
                .active(move |s| {
                    s.bg(active_bg)
                        .border_color(hover_border)
                        .text_color(hover_fg)
                        .shadow(pressed_shadows)
                })
        }
        ButtonVariant::Ghost => {
            let (hover_bg, active_bg, hover_fg) =
                (theme.hover_tint, theme.nav_active(), theme.text);
            base.text_color(theme.text_secondary)
                .hover(move |s| s.bg(hover_bg).text_color(hover_fg))
                .active(move |s| s.bg(active_bg).text_color(hover_fg))
        }
        ButtonVariant::Danger => {
            let (hover_border, active_bg) = (theme.error, theme.error.opacity(0.22));
            base.bg(theme.error_bg)
                .text_color(theme.error)
                .border_1()
                .border_color(theme.error.opacity(0.30))
                .hover(move |s| s.border_color(hover_border))
                .active(move |s| s.bg(active_bg).border_color(hover_border).shadow(pressed_shadows))
        }
        ButtonVariant::CloseGhost => {
            let (hover_bg, hover_fg, active_bg) =
                (theme.error_bg, theme.error, theme.error.opacity(0.24));
            base.text_color(theme.text_secondary)
                .hover(move |s| s.bg(hover_bg).text_color(hover_fg))
                .active(move |s| s.bg(active_bg).text_color(hover_fg))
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
    let id = id.into();
    let grp: SharedString = format!("otoha-btn-grp-{id}").into();
    let content = div()
        .id(ElementId::Name(format!("otoha-btn-in-{id}").into()))
        .relative()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(6.0))
        .pb(px(1.0))
        .group_active(grp.clone(), |s| s.top(px(1.0)))
        .child(label.into());

    let base = div()
        .id(id)
        .group(grp)
        .h(px(32.0))
        .px(px(12.0))
        .rounded(theme.radius.sm)
        .flex()
        .flex_shrink_0()
        .whitespace_nowrap()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .text_size(px(13.0))
        .line_height(relative(1.0))
        .font_weight(FontWeight::MEDIUM)
        .child(content);
    apply_button_variant(base, variant, theme)
}

/// 构造带前置纤细矢量图标的 Fluent 2 按钮（`14px` 图标 + `6px` 间距 + 光学居中单行文字）。
pub fn button_with_icon(
    id: impl Into<ElementId>,
    icon_name: IconName,
    label: impl Into<SharedString>,
    variant: ButtonVariant,
    theme: &FluentTheme,
) -> Stateful<Div> {
    let id = id.into();
    let grp: SharedString = format!("otoha-ibtn-grp-{id}").into();
    let fg = button_fg(variant, theme);
    let content = div()
        .id(ElementId::Name(format!("otoha-ibtn-in-{id}").into()))
        .relative()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(6.0))
        .group_active(grp.clone(), |s| s.top(px(1.0)))
        .child(icon(icon_name, px(14.0), fg))
        .child(div().pb(px(1.0)).line_height(relative(1.0)).child(label.into()));

    let base = div()
        .id(id)
        .group(grp)
        .h(px(32.0))
        .px(px(12.0))
        .rounded(theme.radius.sm)
        .flex()
        .flex_shrink_0()
        .whitespace_nowrap()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .text_size(px(13.0))
        .line_height(relative(1.0))
        .font_weight(FontWeight::MEDIUM)
        .child(content);
    apply_button_variant(base, variant, theme)
}

/// 构造轻量矢量 SVG 图标按钮（默认 `28px × 28px`，图标 `15px`，按压内层下沉 `1px`）。
pub fn icon_button(
    id: impl Into<ElementId>,
    icon_name: IconName,
    variant: ButtonVariant,
    theme: &FluentTheme,
) -> Stateful<Div> {
    let id = id.into();
    let grp: SharedString = format!("otoha-icobtn-grp-{id}").into();
    let fg = button_fg(variant, theme);
    let inner = div()
        .id(ElementId::Name(format!("otoha-icobtn-in-{id}").into()))
        .relative()
        .flex()
        .items_center()
        .justify_center()
        .group_active(grp.clone(), |s| s.top(px(1.0)))
        .child(icon(icon_name, px(15.0), fg));

    let base = div()
        .id(id)
        .group(grp)
        .size(px(28.0))
        .rounded(theme.radius.sm)
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .child(inner);
    apply_button_variant(base, variant, theme)
}
