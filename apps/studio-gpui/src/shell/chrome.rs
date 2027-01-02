//! 右侧 `52px` 轻顶栏组件（侧栏折叠钮、居中 `320px` 搜索框、3 态状态徽章、主题与 CSD 窗口控制）。
//!
//! CSD 窗口关闭按钮使用 `ButtonVariant::CloseGhost` 避免二次 `.hover()` 断言冲突。

use std::sync::Arc;

use gpui::{
    Context, Decorations, Div, FontWeight, InteractiveElement, ParentElement,
    StatefulInteractiveElement, Styled, WindowControlArea, WindowControls, div,
    prelude::FluentBuilder, px, relative,
};
use otoha_fluent_widgets::{
    BadgeTone, ButtonVariant, FluentTheme, IconName, ThemeMode, button_with_icon, icon,
    icon_button, mono_text, status_badge,
};

use crate::data::{Route, StudioAction, scheme_display_name};
use crate::shell::StudioAppShell;
use crate::shell::window_resize::{attach_csd_drag_handlers, stop_titlebar_drag};

/// 渲染右侧 `52px` 轻顶栏。
pub(super) fn render_titlebar(
    shell: &StudioAppShell,
    theme: &FluentTheme,
    decorations: Decorations,
    controls: WindowControls,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let mode = shell.controller().effective_theme_mode();
    let busy = shell.controller().is_busy();
    let (collapsed, online, model_ready, scheme_id) = shell.controller().with_state(|s| {
        (
            s.prefs.sidebar_collapsed,
            s.snapshot.runtime_online,
            s.snapshot.model_ready,
            s.snapshot.config.input_scheme.clone(),
        )
    });
    let is_csd = matches!(decorations, Decorations::Client { .. });
    let next_mode = if mode == ThemeMode::Dark { ThemeMode::Light } else { ThemeMode::Dark };
    let (hover_border, hover_bg, hover_fg) = (theme.border_strong, theme.bg_panel, theme.text);

    let search_slot = stop_titlebar_drag(
        div()
            .id("titlebar-search-slot")
            .h(px(30.0))
            .w(px(320.0))
            .max_w(px(320.0))
            .px(px(12.0))
            .rounded(px(7.0))
            .bg(theme.bg_panel.opacity(0.78))
            .border_1()
            .border_color(theme.border)
            .shadow(theme.card_shadows())
            .flex()
            .items_center()
            .justify_between()
            .gap(px(10.0))
            .cursor_pointer()
            .hover(move |s| s.border_color(hover_border).bg(hover_bg).text_color(hover_fg))
            .on_click(cx.listener(|this, _ev, window, cx| {
                this.open_command_palette(window, cx);
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .text_size(px(12.0))
                    .line_height(relative(1.0))
                    .text_color(theme.text_muted)
                    .child(icon(IconName::Search, px(14.0), theme.text_muted))
                    .child(div().pb(px(1.0)).child("快速搜索设置或命令…")),
            )
            .child(
                mono_text(theme)
                    .px(px(5.0))
                    .py(px(2.0))
                    .rounded(px(4.0))
                    .bg(theme.bg_sunken)
                    .border_1()
                    .border_color(theme.border)
                    .text_size(px(10.0))
                    .line_height(relative(1.0))
                    .text_color(theme.text_muted)
                    .child("Ctrl+K"),
            ),
    );

    let (badge_label, badge_tone) = if !online {
        ("服务离线".to_owned(), BadgeTone::Error)
    } else if !model_ready {
        ("等待导入模型".to_owned(), BadgeTone::Warning)
    } else {
        (scheme_display_name(&scheme_id).to_owned(), BadgeTone::Signal)
    };

    let mut right = div()
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap(px(8.0))
        .child(
            status_badge(badge_label, badge_tone, true, theme)
                .when(is_csd, |d| d.window_control_area(WindowControlArea::Drag)),
        );

    if !online {
        right = right.child(stop_titlebar_drag(
            button_with_icon(
                "titlebar-restart-btn",
                IconName::RefreshCw,
                if busy { "拉起中…" } else { "拉起" },
                ButtonVariant::Primary,
                theme,
            )
            .h(px(26.0))
            .px(px(10.0))
            .on_click(cx.listener(move |this, _ev, _w, cx| {
                if !busy {
                    this.run_action_async(StudioAction::RestartRuntime, cx);
                }
            })),
        ));
    } else if !model_ready {
        let warn_hover = theme.warning.opacity(0.22);
        right = right.child(stop_titlebar_drag(
            div()
                .id("titlebar-import-model-btn")
                .h(px(26.0))
                .px(px(10.0))
                .rounded(theme.radius.sm)
                .bg(theme.warning_bg)
                .border_1()
                .border_color(theme.warning.opacity(0.35))
                .text_size(px(11.5))
                .line_height(relative(1.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.warning)
                .flex()
                .items_center()
                .justify_center()
                .pb(px(1.0))
                .cursor_pointer()
                .hover(move |s| s.bg(warn_hover))
                .on_click(cx.listener(|this, _ev, _w, cx| {
                    this.open_route(Route::Models, cx);
                }))
                .child("去导入"),
        ));
    }

    right = right.child(stop_titlebar_drag(
        icon_button(
            "titlebar-theme-toggle",
            if mode == ThemeMode::Dark { IconName::Sun } else { IconName::Moon },
            ButtonVariant::Ghost,
            theme,
        )
        .on_click(cx.listener(move |this, _ev, _w, cx| this.set_theme_mode(next_mode, cx))),
    ));

    if is_csd {
        let minimize_to_tray = shell.controller().minimize_to_tray();
        let ctrl_close = Arc::clone(shell.controller());
        right = right
            .child(div().w(px(1.0)).h(px(16.0)).bg(theme.border_subtle))
            .when(controls.minimize, |d| {
                d.child(stop_titlebar_drag(
                    icon_button("csd-min", IconName::Minus, ButtonVariant::Ghost, theme)
                        .window_control_area(WindowControlArea::Min)
                        .on_click(|_ev, window, _cx| window.minimize_window()),
                ))
            })
            .when(controls.maximize, |d| {
                d.child(stop_titlebar_drag(
                    icon_button("csd-max", IconName::Square, ButtonVariant::Ghost, theme)
                        .window_control_area(WindowControlArea::Max)
                        .on_click(|_ev, window, _cx| window.zoom_window()),
                ))
            })
            .child(stop_titlebar_drag(
                icon_button("csd-close", IconName::X, ButtonVariant::CloseGhost, theme)
                    .window_control_area(WindowControlArea::Close)
                    .on_click(move |_ev, window, cx| {
                        if minimize_to_tray {
                            window.remove_window();
                        } else {
                            ctrl_close.shutdown_tray();
                            cx.quit();
                        }
                    }),
            ));
    }

    let titlebar = div()
        .h(px(52.0))
        .w_full()
        .min_w_0()
        .px(px(14.0))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .child(
            div().flex_shrink_0().h_full().flex().items_center().child(stop_titlebar_drag(
                icon_button(
                    "titlebar-sidebar-toggle",
                    if collapsed { IconName::PanelLeftOpen } else { IconName::PanelLeft },
                    ButtonVariant::Ghost,
                    theme,
                )
                .on_click(cx.listener(|this, _ev, _w, cx| {
                    this.controller().update_prefs(|p| p.sidebar_collapsed = !p.sidebar_collapsed);
                    cx.notify();
                })),
            )),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .h_full()
                .flex()
                .items_center()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .when(is_csd, |d| d.window_control_area(WindowControlArea::Drag)),
                )
                .child(search_slot)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .when(is_csd, |d| d.window_control_area(WindowControlArea::Drag)),
                ),
        )
        .child(right);

    attach_csd_drag_handlers(titlebar, decorations, controls)
}
