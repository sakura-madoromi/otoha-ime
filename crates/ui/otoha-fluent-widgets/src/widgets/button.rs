//! Fluent 2 文本按钮、图文按钮与矢量图标按钮原语。
//!
//! - 提供 `Primary` / `Secondary` / `Ghost` / `Danger` / `CloseGhost` 五类语义变体；
//! - 显式约束 `.line_height(relative(1.0))` 并对内层文字施加光学居中修正；
//! - 采用「外层稳定命中盒 + 内层绝对定位视觉胶囊 + 同步下压前景」双层结构：
//!   按压时外层命中区与周边布局零抖动，整枚视觉胶囊与前景同步下沉 `1.5px`、水平微收 `1px`，
//!   并翻转底部 `2px` 实体斜边与外投影为顶部内凹暗影（内层显式挂载 `.cursor_pointer()` 满足 GPUI 0.3
//!   `should_insert_hitbox` 条件，确保 `.group_active` 在任意位置按下稳定触发）。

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
    /// 带 WinUI 3 方向性高光边框与底唇厚度的次级按钮。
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

/// 构造绝对定位视觉按钮胶囊，在按压时整体下沉 `1.5px`、水平微收 `1px` 并塌陷底部斜边与外投影。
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
            let lip_border = theme.primary_active;
            let pressed_border = theme.elevation_bottom;
            pill.bg(theme.primary)
                .border_t_1()
                .border_l_1()
                .border_r_1()
                .border_b_2()
                .border_color(lip_border)
                .shadow(theme.primary_btn_shadows())
                .group_hover(grp.clone(), move |s| s.bg(hover_bg).border_color(lip_border))
                .group_active(grp, move |s| {
                    s.top(px(1.5))
                        .bottom(px(-0.5))
                        .left(px(1.0))
                        .right(px(1.0))
                        .border_1()
                        .bg(active_bg)
                        .border_color(pressed_border)
                        .shadow(pressed_shadows)
                })
        }
        ButtonVariant::Secondary => {
            let (hover_bg, hover_border) = (theme.bg_elevated, theme.border_strong);
            let active_bg = theme.bg_sunken;
            pill.bg(theme.bg_panel)
                .border_t_1()
                .border_l_1()
                .border_r_1()
                .border_b_2()
                .border_color(theme.border)
                .shadow(theme.secondary_btn_shadows())
                .group_hover(grp.clone(), move |s| s.bg(hover_bg).border_color(hover_border))
                .group_active(grp, move |s| {
                    s.top(px(1.5))
                        .bottom(px(-0.5))
                        .left(px(1.0))
                        .right(px(1.0))
                        .border_1()
                        .bg(active_bg)
                        .border_color(hover_border)
                        .shadow(pressed_shadows)
                })
        }
        ButtonVariant::Ghost => {
            let (hover_bg, active_bg, active_border) =
                (theme.hover_tint, theme.nav_pressed(), theme.border_subtle);
            pill.group_hover(grp.clone(), move |s| s.bg(hover_bg))
                .group_active(grp, move |s| {
                    s.top(px(1.5))
                        .bottom(px(-0.5))
                        .left(px(1.0))
                        .right(px(1.0))
                        .border_1()
                        .border_color(active_border)
                        .bg(active_bg)
                        .shadow(pressed_shadows)
                })
        }
        ButtonVariant::Danger => {
            let (hover_bg, hover_border, active_bg) =
                (theme.error.opacity(0.18), theme.error, theme.error.opacity(0.28));
            pill.bg(theme.error_bg)
                .border_t_1()
                .border_l_1()
                .border_r_1()
                .border_b_2()
                .border_color(theme.error.opacity(0.36))
                .shadow(theme.secondary_btn_shadows())
                .group_hover(grp.clone(), move |s| s.bg(hover_bg).border_color(hover_border))
                .group_active(grp, move |s| {
                    s.top(px(1.5))
                        .bottom(px(-0.5))
                        .left(px(1.0))
                        .right(px(1.0))
                        .border_1()
                        .bg(active_bg)
                        .border_color(hover_border)
                        .shadow(pressed_shadows)
                })
        }
        ButtonVariant::CloseGhost => {
            let (hover_bg, active_bg, active_border) =
                (theme.error_bg, theme.error.opacity(0.26), theme.error.opacity(0.45));
            pill.group_hover(grp.clone(), move |s| s.bg(hover_bg))
                .group_active(grp, move |s| {
                    s.top(px(1.5))
                        .bottom(px(-0.5))
                        .left(px(1.0))
                        .right(px(1.0))
                        .border_1()
                        .border_color(active_border)
                        .bg(active_bg)
                        .shadow(pressed_shadows)
                })
        }
    }
}

/// 为前景内容挂载与胶囊同步的悬停着色、下沉 `1.5px` 与按压前景微柔化。
fn apply_content_states(
    content: Stateful<Div>,
    grp: SharedString,
    variant: ButtonVariant,
    theme: &FluentTheme,
) -> Stateful<Div> {
    let base = content.relative().cursor_pointer();
    match variant {
        ButtonVariant::Primary => base.group_active(grp, |s| s.top(px(1.5)).opacity(0.82)),
        ButtonVariant::Secondary | ButtonVariant::Ghost => {
            let hover_fg = theme.text;
            base.group_hover(grp.clone(), move |s| s.text_color(hover_fg))
                .group_active(grp, move |s| s.top(px(1.5)).text_color(hover_fg).opacity(0.85))
        }
        ButtonVariant::Danger => base.group_active(grp, |s| s.top(px(1.5)).opacity(0.84)),
        ButtonVariant::CloseGhost => {
            let hover_fg = theme.error;
            base.group_hover(grp.clone(), move |s| s.text_color(hover_fg))
                .group_active(grp, move |s| s.top(px(1.5)).text_color(hover_fg).opacity(0.85))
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
            .pb(px(1.5))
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
            .pb(px(0.5))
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

/// 构造轻量矢量 SVG 图标按钮（默认 `28px × 28px`，图标 `15px`，按压胶囊与图标同步下沉 `1.5px`）。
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
