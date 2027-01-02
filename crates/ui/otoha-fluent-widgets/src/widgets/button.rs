//! Fluent 2 文本按钮、图文按钮与矢量图标按钮原语。
//!
//! - 提供 `Primary` / `Secondary` / `Ghost` / `Danger` / `CloseGhost` 五类语义变体；
//! - 显式约束 `.line_height(relative(1.0))` 并对内层文字施加光学居中修正；
//! - 采用「外层稳定命中盒 + 内层绝对定位视觉胶囊 + 同步微沉前景」双层结构：
//!   按压时外层命中区与周边布局零抖动、宽度保持不变，仅顶缘与前景同步微沉 `0.75px`
//!   （在 GPUI 0.3 `round_half_toward_zero` 下于 1x–2x 缩放均精确收敛为 `1` 物理像素），
//!   并配合 WinUI 3 表面按压着色、外投影收敛与克制的前景透明度反馈（内层显式挂载
//!   `.cursor_pointer()` 满足 GPUI 0.3 `should_insert_hitbox` 条件，确保 `.group_active` 稳定触发）。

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
    /// 带 WinUI 3 方向性高光边框（`ControlElevationBorder`）的次级按钮。
    #[default]
    Secondary,
    /// 无边框轻量透明按钮，悬停与按压时呈现表面层次与下压反馈。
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

/// 构造绝对定位视觉按钮胶囊，按压时仅顶缘微沉 `0.75px`（零水平收缩、零底边溢出）并收敛外投影。
fn build_visual_pill(
    pill_id: ElementId,
    grp: SharedString,
    variant: ButtonVariant,
    theme: &FluentTheme,
) -> Stateful<Div> {
    let pressed_shadows = theme.pressed_btn_shadows();
    let pill = div()
        .id(pill_id)
        .absolute()
        .inset_0()
        .rounded(theme.radius.sm)
        .cursor_pointer();

    match variant {
        ButtonVariant::Primary => {
            let (hover_bg, active_bg) = (theme.primary_hover, theme.primary_active);
            pill.bg(theme.primary)
                .border_1()
                .border_color(theme.primary_active)
                .shadow(theme.primary_btn_shadows())
                .group_hover(grp.clone(), move |s| s.bg(hover_bg).border_color(hover_bg))
                .group_active(grp, move |s| {
                    s.top(px(0.75))
                        .bottom(px(0.0))
                        .bg(active_bg)
                        .border_color(active_bg)
                        .shadow(pressed_shadows)
                })
        }
        ButtonVariant::Secondary => {
            let (hover_bg, hover_border) = (theme.bg_elevated, theme.border_strong);
            let (active_bg, active_border) = (theme.bg_sunken, theme.border);
            pill.bg(theme.bg_panel)
                .border_1()
                .border_color(theme.border)
                .shadow(theme.secondary_btn_shadows())
                .group_hover(grp.clone(), move |s| s.bg(hover_bg).border_color(hover_border))
                .group_active(grp, move |s| {
                    s.top(px(0.75))
                        .bottom(px(0.0))
                        .bg(active_bg)
                        .border_color(active_border)
                        .shadow(pressed_shadows)
                })
        }
        ButtonVariant::Ghost => {
            let (hover_bg, active_bg) = (theme.hover_tint, theme.nav_pressed());
            pill.group_hover(grp.clone(), move |s| s.bg(hover_bg))
                .group_active(grp, move |s| {
                    s.top(px(0.75)).bottom(px(0.0)).bg(active_bg).shadow(pressed_shadows)
                })
        }
        ButtonVariant::Danger => {
            let (hover_bg, hover_border) = (theme.error.opacity(0.16), theme.error);
            let (active_bg, active_border) = (theme.error.opacity(0.22), theme.error.opacity(0.65));
            pill.bg(theme.error_bg)
                .border_1()
                .border_color(theme.error.opacity(0.32))
                .shadow(theme.secondary_btn_shadows())
                .group_hover(grp.clone(), move |s| s.bg(hover_bg).border_color(hover_border))
                .group_active(grp, move |s| {
                    s.top(px(0.75))
                        .bottom(px(0.0))
                        .bg(active_bg)
                        .border_color(active_border)
                        .shadow(pressed_shadows)
                })
        }
        ButtonVariant::CloseGhost => {
            let (hover_bg, active_bg) = (theme.error_bg, theme.error.opacity(0.22));
            pill.group_hover(grp.clone(), move |s| s.bg(hover_bg))
                .group_active(grp, move |s| {
                    s.top(px(0.75)).bottom(px(0.0)).bg(active_bg).shadow(pressed_shadows)
                })
        }
    }
}

/// 为前景内容挂载与胶囊同步的悬停着色、`0.75px` 微沉与克制的按压透明度反馈。
fn apply_content_states(
    content: Stateful<Div>,
    grp: SharedString,
    variant: ButtonVariant,
    theme: &FluentTheme,
) -> Stateful<Div> {
    let base = content.relative().cursor_pointer();
    match variant {
        ButtonVariant::Primary => base.group_active(grp, |s| s.top(px(0.75)).opacity(0.90)),
        ButtonVariant::Secondary | ButtonVariant::Ghost => {
            let hover_fg = theme.text;
            base.group_hover(grp.clone(), move |s| s.text_color(hover_fg))
                .group_active(grp, move |s| s.top(px(0.75)).text_color(hover_fg).opacity(0.92))
        }
        ButtonVariant::Danger => base.group_active(grp, |s| s.top(px(0.75)).opacity(0.92)),
        ButtonVariant::CloseGhost => {
            let hover_fg = theme.error;
            base.group_hover(grp.clone(), move |s| s.text_color(hover_fg))
                .group_active(grp, move |s| s.top(px(0.75)).text_color(hover_fg).opacity(0.92))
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
    let pill = build_visual_pill(
        ElementId::Name(format!("otoha-btn-pill-{id}").into()),
        grp.clone(),
        variant,
        theme,
    );
    let content = apply_content_states(
        div()
            .id(ElementId::Name(format!("otoha-btn-in-{id}").into()))
            .flex()
            .items_center()
            .justify_center()
            .gap(px(6.0))
            .pb(px(1.0))
            .child(label.into()),
        grp.clone(),
        variant,
        theme,
    );

    div()
        .id(id)
        .group(grp)
        .relative()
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
        .text_color(button_fg(variant, theme))
        .child(pill)
        .child(content)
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
    let pill = build_visual_pill(
        ElementId::Name(format!("otoha-ibtn-pill-{id}").into()),
        grp.clone(),
        variant,
        theme,
    );
    let content = apply_content_states(
        div()
            .id(ElementId::Name(format!("otoha-ibtn-in-{id}").into()))
            .flex()
            .items_center()
            .justify_center()
            .gap(px(6.0))
            .child(icon(icon_name, px(14.0), fg))
            .child(div().pb(px(1.0)).line_height(relative(1.0)).child(label.into())),
        grp.clone(),
        variant,
        theme,
    );

    div()
        .id(id)
        .group(grp)
        .relative()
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
        .text_color(fg)
        .child(pill)
        .child(content)
}

/// 构造轻量矢量 SVG 图标按钮（默认 `28px × 28px`，图标 `15px`，按压胶囊顶缘与图标同步微沉 `0.75px`）。
pub fn icon_button(
    id: impl Into<ElementId>,
    icon_name: IconName,
    variant: ButtonVariant,
    theme: &FluentTheme,
) -> Stateful<Div> {
    let id = id.into();
    let grp: SharedString = format!("otoha-icobtn-grp-{id}").into();
    let fg = button_fg(variant, theme);
    let pill = build_visual_pill(
        ElementId::Name(format!("otoha-icobtn-pill-{id}").into()),
        grp.clone(),
        variant,
        theme,
    );
    let inner = apply_content_states(
        div()
            .id(ElementId::Name(format!("otoha-icobtn-in-{id}").into()))
            .flex()
            .items_center()
            .justify_center()
            .child(icon(icon_name, px(15.0), fg)),
        grp.clone(),
        variant,
        theme,
    );

    div()
        .id(id)
        .group(grp)
        .relative()
        .size(px(28.0))
        .rounded(theme.radius.sm)
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .text_color(fg)
        .child(pill)
        .child(inner)
}
