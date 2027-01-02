//! 侧栏顶部品牌头与底部神经引擎状态卡（从 `shell/chrome.rs` 拆出以保持每文件 ≤ 350 行）。

use gpui::{
    Context, Decorations, Div, FontWeight, InteractiveElement, ParentElement,
    StatefulInteractiveElement, Styled, WindowControlArea, WindowControls, div,
    prelude::FluentBuilder, px, relative,
};
use otoha_fluent_widgets::{FluentTheme, IconName, icon, mono_text};

use crate::data::Route;
use crate::shell::StudioAppShell;
use crate::shell::window_resize::attach_csd_drag_handlers;

/// 渲染侧栏顶部品牌头（高度与右侧 `52px` 顶栏视觉齐平，CSD 模式下支持拖拽与双击最大化）。
pub(super) fn render_brand_header(
    collapsed: bool,
    runtime_version: &str,
    theme: &FluentTheme,
    decorations: Decorations,
    controls: WindowControls,
) -> Div {
    let is_csd = matches!(decorations, Decorations::Client { .. });
    let ver = if runtime_version.trim().is_empty() {
        env!("OTOHA_BUILD_VERSION")
    } else {
        runtime_version.trim()
    };

    let badge = div()
        .flex_shrink_0()
        .size(px(26.0))
        .rounded(px(7.0))
        .bg(theme.primary_bg)
        .border_1()
        .border_color(theme.primary.opacity(0.28))
        .flex()
        .items_center()
        .justify_center()
        .pb(px(1.0))
        .text_size(px(12.5))
        .line_height(relative(1.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme.primary)
        .child("音");

    let header = if collapsed {
        div().w_full().h(px(42.0)).flex().items_center().justify_center().child(badge)
    } else {
        div()
            .w_full()
            .min_w_0()
            .h(px(42.0))
            .px(px(6.0))
            .flex()
            .items_center()
            .gap(px(10.0))
            .child(badge)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .truncate()
                            .text_size(px(13.5))
                            .line_height(relative(1.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text)
                            .child("Otoha Studio"),
                    )
                    .child(
                        mono_text(theme)
                            .truncate()
                            .text_size(px(10.5))
                            .line_height(relative(1.0))
                            .text_color(theme.text_muted)
                            .child(format!("v{ver}")),
                    ),
            )
    }
    .when(is_csd, |d| d.window_control_area(WindowControlArea::Drag));

    attach_csd_drag_handlers(header, decorations, controls)
}

/// 渲染侧栏底部 AI 原生神经引擎状态卡（点击跳转至对应模型或诊断页）。
pub(super) fn render_sidebar_footer(
    collapsed: bool,
    online: bool,
    model_ready: bool,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    if !online {
        let hover_bg = theme.error.opacity(0.18);
        let hover_border = theme.error.opacity(0.42);
        let mut offline_card = div()
            .id("sidebar-engine-card")
            .w_full()
            .h(px(36.0))
            .rounded(px(7.0))
            .bg(theme.error_bg)
            .border_1()
            .border_color(theme.error.opacity(0.28))
            .flex()
            .items_center()
            .text_size(px(11.5))
            .line_height(relative(1.0))
            .text_color(theme.error)
            .cursor_pointer()
            .hover(move |s| s.bg(hover_bg).border_color(hover_border))
            .on_click(cx.listener(|this, _ev, _w, cx| {
                this.open_route(Route::Diagnostics, cx);
            }));

        if collapsed {
            offline_card = offline_card
                .justify_center()
                .child(div().w(px(7.0)).h(px(7.0)).rounded(px(999.0)).bg(theme.error));
        } else {
            offline_card = offline_card
                .justify_between()
                .px(px(10.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(div().w(px(6.0)).h(px(6.0)).rounded(px(999.0)).bg(theme.error))
                        .child(div().pb(px(1.0)).font_weight(FontWeight::MEDIUM).child("引擎离线")),
                )
                .child(mono_text(theme).text_size(px(10.5)).opacity(0.8).child("UDS"));
        }
        return div().w_full().child(offline_card);
    }

    let (accent, base_bg, base_border, hover_bg, hover_border, status_text) = if model_ready {
        (
            theme.signal,
            theme.hover_tint,
            theme.border_subtle,
            theme.nav_active(),
            theme.border,
            "就绪",
        )
    } else {
        (
            theme.warning,
            theme.warning_bg,
            theme.warning.opacity(0.32),
            theme.warning.opacity(0.18),
            theme.warning.opacity(0.45),
            "待导入",
        )
    };

    let mut card = div()
        .id("sidebar-engine-card")
        .w_full()
        .h(px(36.0))
        .rounded(px(7.0))
        .bg(base_bg)
        .border_1()
        .border_color(base_border)
        .flex()
        .items_center()
        .text_size(px(12.0))
        .line_height(relative(1.0))
        .cursor_pointer()
        .hover(move |s| s.bg(hover_bg).border_color(hover_border))
        .active(move |s| s.bg(hover_bg))
        .on_click(cx.listener(|this, _ev, _w, cx| {
            this.open_route(Route::Models, cx);
        }));

    if collapsed {
        card = card.justify_center().child(icon(IconName::Zap, px(15.0), accent));
    } else {
        card = card
            .justify_between()
            .px(px(10.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(icon(IconName::Zap, px(14.0), accent))
                    .child(
                        div()
                            .pb(px(1.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.text)
                            .child("神经引擎"),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(5.0))
                    .text_size(px(11.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(accent)
                    .child(div().w(px(6.0)).h(px(6.0)).rounded(px(999.0)).bg(accent))
                    .child(div().pb(px(1.0)).child(status_text)),
            );
    }

    div().w_full().child(card)
}
