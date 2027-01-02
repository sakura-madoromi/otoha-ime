//! Otoha Studio 壳层视觉组件子模块（侧栏品牌头、神经快捷卡、顶栏与离线横幅）。
//!
//! 从 `app_shell` 拆出，使主窗口实体与壳层渲染均保持在 280 行以内。

use std::sync::Arc;

use gpui::{
    Context, Decorations, Div, FontWeight, InteractiveElement, ParentElement,
    StatefulInteractiveElement, Styled, WindowControlArea, WindowControls, div,
    prelude::FluentBuilder, px,
};
use otoha_fluent_widgets::{
    BadgeTone, ButtonVariant, FluentTheme, IconName, ThemeMode, button, icon, icon_button,
    mono_text, panel_surface, status_badge, toggle_switch,
};

use crate::data::StudioAction;
use crate::shell::StudioAppShell;

pub(super) fn render_brand_header(collapsed: bool, theme: &FluentTheme) -> Div {
    let badge = div()
        .flex_shrink_0().size(px(28.0)).rounded(theme.radius.sm)
        .bg(theme.primary_bg).border_1().border_color(theme.border_subtle)
        .flex().items_center().justify_center()
        .text_size(px(14.0)).font_weight(FontWeight::SEMIBOLD).text_color(theme.primary)
        .child("音");

    if collapsed {
        return div().w_full().flex().justify_center().py(px(2.0)).child(badge);
    }

    div().w_full().min_w_0().px(px(4.0)).py(px(4.0)).flex().items_center().gap(px(10.0))
        .child(badge)
        .child(
            div().flex_1().min_w_0().flex().flex_col()
                .child(div().truncate().text_size(px(13.0)).font_weight(FontWeight::SEMIBOLD).text_color(theme.text).child("Otoha Studio"))
                .child(mono_text(theme).text_size(px(10.5)).text_color(theme.text_muted).child(format!("v{}", env!("OTOHA_BUILD_VERSION")))),
        )
}

pub(super) fn render_sidebar_footer(
    collapsed: bool,
    online: bool,
    neural_enabled: bool,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let accent = if online && neural_enabled { theme.primary } else { theme.text_muted };

    if collapsed {
        let variant = if online && neural_enabled { ButtonVariant::Secondary } else { ButtonVariant::Ghost };
        return div().w_full().flex().justify_center().child(
            icon_button("sidebar-neural-icon-btn", IconName::Sparkles, variant, theme).on_click(
                cx.listener(move |this, _ev, _w, cx| {
                    if online {
                        this.controller().dispatch(StudioAction::SetEnabled(!neural_enabled));
                        cx.notify();
                    }
                }),
            ),
        );
    }

    let state_text = if !online { "守护进程离线" } else if neural_enabled { "运行中" } else { "已暂停" };
    let state_color = if online && neural_enabled { theme.signal } else { theme.text_muted };

    div().w_full().min_w_0().px(px(10.0)).py(px(8.0)).rounded(theme.radius.md)
        .bg(theme.bg_sunken).border_1().border_color(theme.border_subtle)
        .flex().items_center().justify_between().gap(px(8.0))
        .child(
            div().flex_1().min_w_0().flex().items_center().gap(px(8.0))
                .child(icon(IconName::Sparkles, px(15.0), accent))
                .child(
                    div().flex_1().min_w_0().flex().flex_col()
                        .child(div().truncate().text_size(px(12.0)).font_weight(FontWeight::MEDIUM).text_color(theme.text).child("神经整句"))
                        .child(div().truncate().text_size(px(10.5)).text_color(state_color).child(state_text)),
                ),
        )
        .child(
            toggle_switch("sidebar-neural-toggle", neural_enabled, !online, theme).on_click(
                cx.listener(move |this, _ev, _w, cx| {
                    if online {
                        this.controller().dispatch(StudioAction::SetEnabled(!neural_enabled));
                        cx.notify();
                    }
                }),
            ),
        )
}

pub(super) fn render_titlebar(
    shell: &StudioAppShell,
    theme: &FluentTheme,
    decorations: Decorations,
    controls: WindowControls,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let (mode, collapsed, online) = shell.controller().with_state(|s| {
        (s.prefs.theme_mode(), s.prefs.sidebar_collapsed, s.snapshot.runtime_online)
    });
    let is_csd = matches!(decorations, Decorations::Client { .. });
    let next_mode = if mode == ThemeMode::Dark { ThemeMode::Light } else { ThemeMode::Dark };
    let hover_border = theme.border_strong;

    let search_slot = div()
        .id("titlebar-search-slot")
        .h(px(28.0)).min_w(px(180.0)).max_w(px(260.0)).px(px(10.0))
        .rounded(theme.radius.sm).bg(theme.bg_sunken).border_1().border_color(theme.border_subtle)
        .flex().items_center().justify_between().gap(px(10.0)).cursor_pointer()
        .hover(move |s| s.border_color(hover_border))
        .on_click(cx.listener(|this, _ev, window, cx| {
            this.open_command_palette(window, cx);
        }))
        .child(
            div().flex().items_center().gap(px(6.0)).text_size(px(12.0)).text_color(theme.text_muted)
                .child(icon(IconName::Search, px(13.0), theme.text_muted))
                .child("快速搜索…"),
        )
        .child(
            mono_text(theme).px(px(5.0)).py(px(1.0)).rounded(theme.radius.xs)
                .bg(theme.bg_panel).border_1().border_color(theme.border_subtle)
                .text_size(px(10.0)).text_color(theme.text_muted).child("Ctrl+K"),
        );

    let mut right = div().flex_shrink_0().flex().items_center().gap(px(6.0))
        .child(status_badge(
            if online { "守护进程在线" } else { "离线" },
            if online { BadgeTone::Signal } else { BadgeTone::Error },
            true,
            theme,
        ))
        .child(
            icon_button(
                "titlebar-theme-toggle",
                if mode == ThemeMode::Dark { IconName::Sun } else { IconName::Moon },
                ButtonVariant::Ghost,
                theme,
            )
            .on_click(cx.listener(move |this, _ev, _w, cx| this.set_theme_mode(next_mode, cx))),
        );

    if is_csd {
        let minimize_to_tray = shell.controller().minimize_to_tray();
        let ctrl_close = Arc::clone(shell.controller());
        let (hover_close, hover_close_fg) = (theme.error_bg, theme.error);
        right = right
            .child(div().w(px(1.0)).h(px(16.0)).bg(theme.border_subtle))
            .when(controls.minimize, |d| {
                d.child(
                    icon_button("csd-min", IconName::Minus, ButtonVariant::Ghost, theme)
                        .window_control_area(WindowControlArea::Min)
                        .on_click(|_ev, window, _cx| window.minimize_window()),
                )
            })
            .when(controls.maximize, |d| {
                d.child(
                    icon_button("csd-max", IconName::Square, ButtonVariant::Ghost, theme)
                        .window_control_area(WindowControlArea::Max)
                        .on_click(|_ev, window, _cx| window.zoom_window()),
                )
            })
            .child(
                icon_button("csd-close", IconName::X, ButtonVariant::Ghost, theme)
                    .hover(move |s| s.bg(hover_close).text_color(hover_close_fg))
                    .window_control_area(WindowControlArea::Close)
                    .on_click(move |_ev, window, cx| {
                        if minimize_to_tray { window.remove_window(); }
                        else { ctrl_close.shutdown_tray(); cx.quit(); }
                    }),
            );
    }

    div().h(px(42.0)).w_full().min_w_0().px(px(10.0))
        .flex().items_center().justify_between().gap(px(10.0))
        .child(
            div().flex_1().min_w_0().h_full().flex().items_center().gap(px(8.0))
                .when(is_csd, |d| d.window_control_area(WindowControlArea::Drag))
                .child(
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
                )
                .child(search_slot),
        )
        .child(right)
}

pub(super) fn render_offline_banner(theme: &FluentTheme, cx: &mut Context<StudioAppShell>) -> Div {
    panel_surface(theme)
        .w_full().min_w_0().px(px(16.0)).py(px(12.0))
        .flex().items_center().justify_between().gap(px(12.0))
        .child(
            div().flex_1().min_w_0().flex().items_center().gap(px(10.0))
                .child(status_badge("离线模式", BadgeTone::Error, true, theme))
                .child(
                    div().flex_1().min_w_0().text_size(px(12.5)).text_color(theme.text_secondary)
                        .child("后台 OtohaRuntime 守护进程未连接，配置修改暂时不可用。"),
                ),
        )
        .child(
            button("offline-restart-btn", "重启守护进程", ButtonVariant::Primary, theme).on_click(
                cx.listener(|this, _ev, _w, cx| {
                    this.controller().dispatch(StudioAction::RestartRuntime);
                    cx.notify();
                }),
            ),
        )
}
