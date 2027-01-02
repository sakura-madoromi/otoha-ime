//! Otoha Studio 主窗口壳层（`StudioAppShell`）。
//!
//! 承载双轨融合的桌面壳层与全 7 个一级路由编排：
//! - 客户端顶栏（通过 `WindowControlArea::Drag/Min/Max/Close` 完整兼容 Wayland CSD）；
//! - 左侧 Magpie `sidebar_nav`（支持 `Ctrl+B` 快捷键、折叠切换与深浅主题热切换）；
//! - 全部 7 个正式视图路由接入、后台离线横幅、浮层 `toast_banner` 与 `ShellController`。

use std::sync::Arc;

use gpui::{
    App, Context, Div, ElementId, Entity, FocusHandle, Focusable, FontWeight, InteractiveElement,
    IntoElement, KeyDownEvent, ParentElement, Render, SharedString, StatefulInteractiveElement,
    Styled, Window, WindowControlArea, div, px,
};
use otoha_fluent::{
    BadgeTone, ButtonVariant, FluentTextInput, FluentTheme, NavItem, NavSection, ThemeMode,
    button, mica_shell, page_canvas, panel_surface, sidebar_nav, status_badge, toast_banner,
};

use crate::state::{Route, StudioAction};
pub use crate::ui::controller::ShellController;
use crate::ui::inputs::ShellInputs;
use crate::ui::{
    diagnostics_view, lexicon_view, models_view, preferences_view, schemes_view, stats_view,
    updates_view,
};

/// Otoha Studio 主窗口根视图实体。
pub struct StudioAppShell {
    controller: Arc<ShellController>,
    focus_handle: FocusHandle,
    inputs: ShellInputs,
}

impl StudioAppShell {
    /// 构造主窗口根视图实体。
    pub fn new(controller: Arc<ShellController>, cx: &mut Context<Self>) -> Self {
        let mode = controller.with_state(|s| s.prefs.theme_mode());
        let theme = FluentTheme::for_mode(mode);
        let inputs = ShellInputs::new(theme, cx);
        Self {
            controller,
            focus_handle: cx.focus_handle(),
            inputs,
        }
    }

    /// 响应外部单实例唤醒或托盘命令，切换路由并触发重绘。
    pub fn open_route(&mut self, route: Route, cx: &mut Context<Self>) {
        self.controller.navigate(route);
        cx.notify();
    }

    pub(crate) fn set_theme_mode(&mut self, mode: ThemeMode, cx: &mut Context<Self>) {
        self.controller.update_prefs(|p| p.theme = mode.into());
        self.inputs.apply_theme(FluentTheme::for_mode(mode), cx);
        cx.notify();
    }

    pub(crate) fn controller(&self) -> &Arc<ShellController> {
        &self.controller
    }

    pub(crate) fn app_mode_input(&self) -> &Entity<FluentTextInput> { &self.inputs.app_mode }
    pub(crate) fn model_import_input(&self) -> &Entity<FluentTextInput> { &self.inputs.model_import }
    pub(crate) fn mirror_endpoint_input(&self) -> &Entity<FluentTextInput> { &self.inputs.mirror_endpoint }
    pub(crate) fn custom_scheme_input(&self) -> &Entity<FluentTextInput> { &self.inputs.custom_scheme }
    pub(crate) fn lexicon_filter_input(&self) -> &Entity<FluentTextInput> { &self.inputs.lexicon_filter }
    pub(crate) fn phrase_code_input(&self) -> &Entity<FluentTextInput> { &self.inputs.phrase_code }
    pub(crate) fn phrase_text_input(&self) -> &Entity<FluentTextInput> { &self.inputs.phrase_text }

    fn on_key_down(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let mods = event.keystroke.modifiers;
        if (mods.control || mods.platform) && !mods.alt && event.keystroke.key == "b" {
            self.controller
                .update_prefs(|p| p.sidebar_collapsed = !p.sidebar_collapsed);
            cx.notify();
        }
    }

    fn nav_sections(update_badge: Option<String>) -> Vec<NavSection> {
        let mut updates = NavItem::new(Route::Updates.as_key(), "检查更新", "↻");
        if let Some(ver) = update_badge {
            updates = updates.with_badge(format!("v{ver}"));
        }
        vec![
            NavSection::titled(
                "引擎与资源",
                vec![
                    NavItem::new(Route::Models.as_key(), "推理引擎", "◈"),
                    NavItem::new(Route::Schemes.as_key(), "输入方案", "⌨"),
                    NavItem::new(Route::Lexicon.as_key(), "词库与短语", "▤"),
                    NavItem::new(Route::Stats.as_key(), "数据统计", "◔"),
                ],
            ),
            NavSection::titled(
                "配置与维护",
                vec![
                    NavItem::new(Route::Preferences.as_key(), "偏好设置", "⚙"),
                    updates,
                    NavItem::new(Route::Diagnostics.as_key(), "系统诊断", "✓"),
                ],
            ),
        ]
    }

    fn render_titlebar(&self, theme: &FluentTheme, cx: &mut Context<Self>) -> Div {
        let (mode, collapsed, online) = self.controller.with_state(|s| {
            (s.prefs.theme_mode(), s.prefs.sidebar_collapsed, s.snapshot.runtime_online)
        });
        let next_mode = if mode == ThemeMode::Dark { ThemeMode::Light } else { ThemeMode::Dark };
        let minimize_to_tray = self.controller.minimize_to_tray();
        let ctrl_close = Arc::clone(&self.controller);
        let icon_btn = |id: &'static str, glyph: &'static str| {
            button(id, glyph, ButtonVariant::Ghost, theme).size(px(28.0)).px(px(0.0))
        };

        div()
            .h(px(40.0))
            .w_full()
            .px(px(12.0))
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .window_control_area(WindowControlArea::Drag)
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text)
                            .child("Otoha Studio"),
                    )
                    .child(status_badge(
                        if online { "守护进程在线" } else { "离线" },
                        if online { BadgeTone::Signal } else { BadgeTone::Error },
                        true,
                        theme,
                    )),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .child(
                        icon_btn("titlebar-sidebar-toggle", if collapsed { "☰" } else { "◧" })
                            .on_click(cx.listener(|this, _ev, _w, cx| {
                                this.controller
                                    .update_prefs(|p| p.sidebar_collapsed = !p.sidebar_collapsed);
                                cx.notify();
                            })),
                    )
                    .child(
                        icon_btn(
                            "titlebar-theme-toggle",
                            if mode == ThemeMode::Dark { "☀" } else { "☾" },
                        )
                        .on_click(cx.listener(move |this, _ev, _w, cx| {
                            this.set_theme_mode(next_mode, cx);
                        })),
                    )
                    .child(
                        icon_btn("csd-min", "—")
                            .window_control_area(WindowControlArea::Min)
                            .on_click(|_ev, window, _cx| window.minimize_window()),
                    )
                    .child(
                        icon_btn("csd-max", "□")
                            .window_control_area(WindowControlArea::Max)
                            .on_click(|_ev, window, _cx| window.zoom_window()),
                    )
                    .child(
                        icon_btn("csd-close", "✕")
                            .window_control_area(WindowControlArea::Close)
                            .on_click(move |_ev, window, cx| {
                                if minimize_to_tray {
                                    window.remove_window();
                                } else {
                                    ctrl_close.shutdown_tray();
                                    cx.quit();
                                }
                            }),
                    ),
            )
    }
}

impl Focusable for StudioAppShell {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for StudioAppShell {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (route, theme, collapsed, online, update_ver, toast) = self.controller.with_state(|s| {
            (
                s.route,
                FluentTheme::for_mode(s.prefs.theme_mode()),
                s.prefs.sidebar_collapsed,
                s.snapshot.runtime_online,
                s.snapshot.available_update_version.clone(),
                s.toast.clone(),
            )
        });

        let shell_entity = cx.entity().clone();
        let nav = sidebar_nav(
            &Self::nav_sections(update_ver),
            route.as_key(),
            collapsed,
            Some(
                div()
                    .px(px(6.0))
                    .text_size(px(11.0))
                    .text_color(theme.text_muted)
                    .child(if collapsed { "v0.5" } else { "Otoha Studio v0.5.0" })
                    .into_any_element(),
            ),
            &theme,
            move |id: SharedString, _window, cx| {
                if let Some(target) = Route::from_key(id.as_ref()) {
                    shell_entity.update(cx, |shell, cx| shell.open_route(target, cx));
                }
            },
        );

        let page_body = match route {
            Route::Models => models_view::render(self, &theme, cx).into_any_element(),
            Route::Schemes => schemes_view::render(self, &theme, cx).into_any_element(),
            Route::Lexicon => lexicon_view::render(self, &theme, cx).into_any_element(),
            Route::Stats => stats_view::render(self, &theme, cx).into_any_element(),
            Route::Preferences => preferences_view::render(self, &theme, cx).into_any_element(),
            Route::Updates => updates_view::render(self, &theme, cx).into_any_element(),
            Route::Diagnostics => diagnostics_view::render(self, &theme, cx).into_any_element(),
        };

        let mut workspace_col = div()
            .w_full()
            .max_w(px(1080.0))
            .px(px(28.0))
            .py(px(22.0))
            .flex()
            .flex_col()
            .gap(px(20.0));

        if !online {
            workspace_col = workspace_col.child(render_offline_banner(&theme, cx));
        }
        workspace_col = workspace_col.child(page_body);

        let mut root = mica_shell(&theme)
            .relative()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key_down))
            .flex()
            .flex_col()
            .child(self.render_titlebar(&theme, cx))
            .child(
                div()
                    .flex_1()
                    .w_full()
                    .min_h(px(0.0))
                    .flex()
                    .child(nav)
                    .child(
                        page_canvas(&theme)
                            .id(ElementId::Name("otoha-page-scroll".into()))
                            .overflow_y_scroll()
                            .child(workspace_col),
                    ),
            );

        if let Some(toast_data) = toast {
            let dismiss_btn = button("toast-dismiss", "关闭", ButtonVariant::Ghost, &theme)
                .h(px(26.0))
                .on_click(cx.listener(|this, _ev, _w, cx| {
                    this.controller.dismiss_toast();
                    cx.notify();
                }))
                .into_any_element();
            root = root.child(
                div()
                    .absolute()
                    .right(px(24.0))
                    .bottom(px(20.0))
                    .max_w(px(420.0))
                    .child(toast_banner(
                        toast_data.message,
                        toast_data.tone,
                        Some(dismiss_btn),
                        &theme,
                    )),
            );
        }

        root
    }
}

fn render_offline_banner(theme: &FluentTheme, cx: &mut Context<StudioAppShell>) -> Div {
    panel_surface(theme)
        .w_full()
        .px(px(16.0))
        .py(px(12.0))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.0))
                .child(status_badge("离线模式", BadgeTone::Error, true, theme))
                .child(
                    div()
                        .text_size(px(12.5))
                        .text_color(theme.text_secondary)
                        .child("后台 OtohaRuntime 守护进程未连接，配置修改暂时不可用。"),
                ),
        )
        .child(
            button("offline-restart-btn", "重启守护进程", ButtonVariant::Primary, theme).on_click(
                cx.listener(|this, _ev, _w, cx| {
                    this.controller.dispatch(StudioAction::RestartRuntime);
                    cx.notify();
                }),
            ),
        )
}
