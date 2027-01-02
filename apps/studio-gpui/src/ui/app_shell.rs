//! Otoha Studio 主窗口壳层（`StudioAppShell`）。
//!
//! 承载双轨融合的桌面壳层与全 7 个一级路由编排：
//! - 顶部轻量工具栏与条件化 CSD 窗口控制（委托 `shell_chrome`）；
//! - 左侧 Magpie `sidebar_nav`（品牌头、物理滑动主色竖条、神经整句快捷主控卡）；
//! - `EntranceNavigationTransition` 页面切换入场、统一 `reduce_motion` 门控与 Toast 异步自动消失。

use std::sync::Arc;
use std::time::Duration;

use gpui::{
    App, Context, ElementId, Entity, FocusHandle, Focusable, InteractiveElement, IntoElement,
    KeyDownEvent, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Task,
    Window, div, px,
};
use otoha_fluent::{
    ButtonVariant, FluentTextInput, FluentTheme, IconName, NavItem, NavSection, ThemeMode,
    ToastTone, button, effective_reduced_motion, entrance_transition, mica_shell, page_canvas,
    sidebar_nav, toast_banner,
};

use crate::state::Route;
pub use crate::ui::controller::ShellController;
use crate::ui::inputs::ShellInputs;
use crate::ui::shell_chrome::{
    render_brand_header, render_offline_banner, render_sidebar_footer, render_titlebar,
};
use crate::ui::{
    diagnostics_view, lexicon_view, models_view, preferences_view, schemes_view, stats_view,
    updates_view,
};

/// Otoha Studio 主窗口根视图实体。
pub struct StudioAppShell {
    controller: Arc<ShellController>,
    focus_handle: FocusHandle,
    inputs: ShellInputs,
    last_route: Route,
    route_generation: u64,
    last_toast_key: Option<(String, ToastTone)>,
    toast_generation: u64,
    toast_timer: Option<Task<()>>,
}

impl StudioAppShell {
    /// 构造主窗口根视图实体。
    pub fn new(controller: Arc<ShellController>, cx: &mut Context<Self>) -> Self {
        let (route, mode, user_reduced) = controller.with_state(|s| {
            (
                s.route,
                s.prefs.theme_mode(),
                s.prefs.fcitx5_fluent_ui_reduced_motion,
            )
        });
        let reduced = effective_reduced_motion(cx.reduce_motion(), user_reduced);
        let theme = FluentTheme::for_mode(mode).with_reduced_motion(reduced);
        let inputs = ShellInputs::new(theme, cx);
        Self {
            controller,
            focus_handle: cx.focus_handle(),
            inputs,
            last_route: route,
            route_generation: 0,
            last_toast_key: None,
            toast_generation: 0,
            toast_timer: None,
        }
    }

    /// 响应外部单实例唤醒或托盘命令，切换路由并触发入场过渡。
    pub fn open_route(&mut self, route: Route, cx: &mut Context<Self>) {
        if self.last_route != route {
            self.last_route = route;
            self.route_generation = self.route_generation.wrapping_add(1);
        }
        self.controller.navigate(route);
        cx.notify();
    }

    pub(crate) fn set_theme_mode(&mut self, mode: ThemeMode, cx: &mut Context<Self>) {
        self.controller.update_prefs(|p| p.theme = mode.into());
        let user_reduced = self
            .controller
            .with_state(|s| s.prefs.fcitx5_fluent_ui_reduced_motion);
        let reduced = effective_reduced_motion(cx.reduce_motion(), user_reduced);
        self.inputs
            .apply_theme(FluentTheme::for_mode(mode).with_reduced_motion(reduced), cx);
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

    fn sync_toast_timer(
        &mut self,
        toast: &Option<crate::state::StudioToast>,
        cx: &mut Context<Self>,
    ) {
        let current_key = toast.as_ref().map(|t| (t.message.clone(), t.tone));
        if current_key == self.last_toast_key {
            return;
        }
        self.last_toast_key = current_key.clone();
        self.toast_timer = None;
        let Some((_, tone)) = current_key else {
            return;
        };
        let delay_ms = if tone == ToastTone::Error { 4500 } else { 2600 };
        self.toast_generation = self.toast_generation.wrapping_add(1);
        let toast_gen = self.toast_generation;
        self.toast_timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(delay_ms))
                .await;
            let _ = this.update(cx, |shell, cx| {
                if shell.toast_generation == toast_gen {
                    shell.controller.dismiss_toast();
                    shell.last_toast_key = None;
                    shell.toast_timer = None;
                    cx.notify();
                }
            });
        }));
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let mods = event.keystroke.modifiers;
        if (mods.control || mods.platform) && !mods.alt && event.keystroke.key == "b" {
            self.controller
                .update_prefs(|p| p.sidebar_collapsed = !p.sidebar_collapsed);
            cx.notify();
        }
    }

    fn nav_sections(update_badge: Option<String>) -> Vec<NavSection> {
        let mut updates = NavItem::new(Route::Updates.as_key(), "检查更新", IconName::RefreshCw);
        if let Some(ver) = update_badge {
            updates = updates.with_badge(format!("v{ver}"));
        }
        vec![
            NavSection::titled(
                "引擎与资源",
                vec![
                    NavItem::new(Route::Models.as_key(), "推理引擎", IconName::Cpu),
                    NavItem::new(Route::Schemes.as_key(), "输入方案", IconName::Keyboard),
                    NavItem::new(Route::Lexicon.as_key(), "词库与短语", IconName::BookOpen),
                    NavItem::new(Route::Stats.as_key(), "数据统计", IconName::BarChart),
                ],
            ),
            NavSection::titled(
                "配置与维护",
                vec![
                    NavItem::new(Route::Preferences.as_key(), "偏好设置", IconName::Sliders),
                    updates,
                    NavItem::new(Route::Diagnostics.as_key(), "系统诊断", IconName::Activity),
                ],
            ),
        ]
    }
}

impl Focusable for StudioAppShell {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for StudioAppShell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let decorations = window.window_decorations();
        let controls = window.window_controls();
        let sys_reduced = cx.reduce_motion();
        let (route, theme, collapsed, online, neural_enabled, update_ver, toast) =
            self.controller.with_state(|s| {
                let reduced = effective_reduced_motion(
                    sys_reduced,
                    s.prefs.fcitx5_fluent_ui_reduced_motion,
                );
                (
                    s.route,
                    FluentTheme::for_mode(s.prefs.theme_mode()).with_reduced_motion(reduced),
                    s.prefs.sidebar_collapsed,
                    s.snapshot.runtime_online,
                    s.snapshot.config.enabled,
                    s.snapshot.available_update_version.clone(),
                    s.toast.clone(),
                )
            });

        if self.last_route != route {
            self.last_route = route;
            self.route_generation = self.route_generation.wrapping_add(1);
        }
        self.sync_toast_timer(&toast, cx);

        let shell_entity = cx.entity().clone();
        let nav = sidebar_nav(
            &Self::nav_sections(update_ver),
            route.as_key(),
            collapsed,
            Some(render_brand_header(collapsed, &theme).into_any_element()),
            Some(render_sidebar_footer(collapsed, online, neural_enabled, &theme, cx).into_any_element()),
            &theme,
            move |id: SharedString, _window, cx| {
                if let Some(target) = Route::from_key(id.as_ref()) {
                    shell_entity.update(cx, |shell, cx| shell.open_route(target, cx));
                }
            },
        );

        let page_body = match route {
            Route::Models => models_view::render(self, &theme, cx),
            Route::Schemes => schemes_view::render(self, &theme, cx),
            Route::Lexicon => lexicon_view::render(self, &theme, cx),
            Route::Stats => stats_view::render(self, &theme, cx),
            Route::Preferences => preferences_view::render(self, &theme, cx),
            Route::Updates => updates_view::render(self, &theme, cx),
            Route::Diagnostics => diagnostics_view::render(self, &theme, cx),
        };
        let transitioned = entrance_transition(
            ElementId::Name(format!("otoha-route-enter-{}", self.route_generation).into()),
            page_body,
            &theme,
        );

        let mut workspace_col = div()
            .w_full()
            .min_w_0()
            .max_w(px(1080.0))
            .mx_auto()
            .px(px(28.0))
            .py(px(22.0))
            .flex()
            .flex_col()
            .gap(px(20.0));

        if !online {
            workspace_col = workspace_col.child(render_offline_banner(&theme, cx));
        }
        workspace_col = workspace_col.child(transitioned);

        let mut root = mica_shell(&theme)
            .relative()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key_down))
            .flex()
            .flex_col()
            .child(render_titlebar(self, &theme, decorations, controls, cx))
            .child(
                div()
                    .flex_1()
                    .w_full()
                    .min_w_0()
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
                    this.last_toast_key = None;
                    this.toast_timer = None;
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
