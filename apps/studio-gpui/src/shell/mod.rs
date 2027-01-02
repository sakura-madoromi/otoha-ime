//! Otoha Studio 主窗口壳层（`StudioAppShell`）与跨窗口控制器。
//!
//! 1:1 对齐旧版 `App.vue` + `DESIGN.md` 双轨融合结构：
//! - 左侧全高 3 组 Magpie `sidebar_nav`（`概览` / `输入设置` / `系统`，含更新与公告圆点、AI 原生神经引擎状态卡）；
//! - 右侧 `52px` 轻顶栏 + 圆角内嵌工作画布（默认路由 `Route::Stats`，工作区 `1160px` / 偏好页 `920px`）；
//! - 后台非阻塞慢操作执行 + `150ms` 实时进度条同步 + `snapshot_epoch` 8s 轮询防覆盖 + 优雅退出；
//! - 全局 5 类状态横幅、顶锚定 `CommandPalette`（键盘导航）、首次联网 `ConsentDialog` 与 Trace 删密文确认弹窗。

use std::sync::Arc;
use std::time::Duration;

use gpui::{
    App, Context, ElementId, Entity, FocusHandle, Focusable, InteractiveElement, IntoElement,
    ParentElement, Render, SharedString, StatefulInteractiveElement, Subscription, Styled, Task,
    Window, div, px,
};
use otoha_fluent_widgets::{
    ButtonVariant, FluentTextInput, FluentTheme, IconName, NavItem, NavSection, OverlayTransition,
    TextInputEvent, ToastTone, button, effective_reduced_motion, entrance_transition, mica_shell,
    page_canvas, sidebar_nav, toast_banner,
};

use crate::data::{CustomKeymapSummary, Route};
use crate::views::{dashboard, diagnostics, lexicon, models, preferences, schemes, updates};

mod actions;
mod banners;
mod banners_ext;
mod chrome;
mod consent_modal;
pub mod controller;
mod inputs;
mod overlay_guard;
mod palette;
mod palette_commands;
mod sidebar_chrome;
mod window_resize;

pub use controller::ShellController;
pub(crate) use overlay_guard::{lock_overlay_scroll, viewport_modal_overlay};

use banners::{render_clear_trace_confirm_modal, render_global_banners};
use chrome::render_titlebar;
use consent_modal::ConsentDraft;
use inputs::ShellInputs;
use sidebar_chrome::{render_brand_header, render_sidebar_footer};

/// Otoha Studio 主窗口根视图实体。
pub struct StudioAppShell {
    pub(super) controller: Arc<ShellController>,
    focus_handle: FocusHandle,
    pub(super) inputs: ShellInputs,
    _palette_input_sub: Subscription,
    pub(super) last_route: Route,
    pub(super) route_generation: u64,
    pub(super) last_toast_key: Option<(String, ToastTone)>,
    pub(super) toast_generation: u64,
    pub(super) toast_timer: Option<Task<()>>,
    _auto_refresh_task: Task<()>,
    pub(super) palette_transition: OverlayTransition,
    pub(super) palette_active_idx: usize,
    pub(super) consent_transition: OverlayTransition,
    consent_draft: ConsentDraft,
    pub(super) trace_clear_transition: OverlayTransition,
    pub(super) pref_advanced_expanded: bool,
    pub(super) confirm_reset_app_modes: bool,
    pub(super) schemes_fuzzy_expanded: bool,
    pub(super) custom_keymap_modal_open: bool,
    pub(super) custom_keymap_draft: Option<CustomKeymapSummary>,
    pub(super) selected_keymap_final: String,
}

impl StudioAppShell {
    /// 构造主窗口根视图实体并启动非阻塞 8s 周期后台刷新任务。
    pub fn new(controller: Arc<ShellController>, cx: &mut Context<Self>) -> Self {
        let mode = controller.effective_theme_mode();
        let (route, user_reduced, need_consent) = controller.with_state(|s| {
            (
                s.route,
                s.prefs.fcitx5_fluent_ui_reduced_motion,
                !s.snapshot.updater.consent_decided,
            )
        });
        let reduced = effective_reduced_motion(cx.reduce_motion(), user_reduced);
        let theme = FluentTheme::for_mode(mode).with_reduced_motion(reduced);
        let inputs = ShellInputs::new(theme, cx);

        let palette_input_sub = cx.subscribe(&inputs.command_palette, |this, _input, ev, cx| {
            match ev {
                TextInputEvent::Changed(_) => {
                    this.palette_active_idx = 0;
                    cx.notify();
                }
                TextInputEvent::Submitted(_) => this.execute_selected_palette_entry(cx),
            }
        });

        let auto_refresh = cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_secs(8)).await;
            let ctrl_opt = this.update(cx, |shell, _| Arc::clone(&shell.controller)).ok();
            let Some(ctrl) = ctrl_opt else { break; };
            let (epoch, next) = cx
                .background_executor()
                .spawn(async move { ctrl.fetch_polled_snapshot_blocking() })
                .await;
            let Some(snap) = next else { continue; };
            let ok = this
                .update(cx, |shell, cx| {
                    if shell.controller.apply_polled_snapshot(epoch, snap) {
                        cx.notify();
                    }
                })
                .is_ok();
            if !ok {
                break;
            }
        });

        let mut consent_transition = OverlayTransition::new();
        if need_consent {
            consent_transition.open();
        }

        Self {
            controller,
            focus_handle: cx.focus_handle(),
            inputs,
            _palette_input_sub: palette_input_sub,
            last_route: route,
            route_generation: 0,
            last_toast_key: None,
            toast_generation: 0,
            toast_timer: None,
            _auto_refresh_task: auto_refresh,
            palette_transition: OverlayTransition::new(),
            palette_active_idx: 0,
            consent_transition,
            consent_draft: ConsentDraft::default(),
            trace_clear_transition: OverlayTransition::new(),
            pref_advanced_expanded: false,
            confirm_reset_app_modes: false,
            schemes_fuzzy_expanded: false,
            custom_keymap_modal_open: false,
            custom_keymap_draft: None,
            selected_keymap_final: "ang".to_owned(),
        }
    }

    pub(crate) fn controller(&self) -> &Arc<ShellController> { &self.controller }
    pub(crate) fn command_palette_input(&self) -> &Entity<FluentTextInput> { &self.inputs.command_palette }
    pub(crate) fn app_mode_input(&self) -> &Entity<FluentTextInput> { &self.inputs.app_mode }
    pub(crate) fn excluded_app_input(&self) -> &Entity<FluentTextInput> { &self.inputs.excluded_app }
    pub(crate) fn stats_excluded_app_input(&self) -> &Entity<FluentTextInput> { &self.inputs.stats_excluded_app }
    pub(crate) fn model_import_input(&self) -> &Entity<FluentTextInput> { &self.inputs.model_import }
    pub(crate) fn mirror_endpoint_input(&self) -> &Entity<FluentTextInput> { &self.inputs.mirror_endpoint }
    pub(crate) fn lexicon_filter_input(&self) -> &Entity<FluentTextInput> { &self.inputs.lexicon_filter }
    pub(crate) fn phrase_code_input(&self) -> &Entity<FluentTextInput> { &self.inputs.phrase_code }
    pub(crate) fn phrase_text_input(&self) -> &Entity<FluentTextInput> { &self.inputs.phrase_text }

    fn nav_sections(has_updates_badge: bool) -> Vec<NavSection> {
        vec![
            NavSection::titled(
                "概览",
                vec![NavItem::new(Route::Stats.as_key(), "统计概览", IconName::BarChart)],
            ),
            NavSection::titled(
                "输入设置",
                vec![
                    NavItem::new(Route::Schemes.as_key(), "输入方案", IconName::Keyboard),
                    NavItem::new(Route::Lexicon.as_key(), "词库与短语", IconName::BookOpen),
                    NavItem::new(Route::Models.as_key(), "推理引擎", IconName::Cpu),
                    NavItem::new(Route::Preferences.as_key(), "手感与隐私", IconName::Sliders),
                ],
            ),
            NavSection::titled(
                "系统",
                vec![
                    NavItem::new(Route::Updates.as_key(), "更新与公告", IconName::Radio)
                        .with_dot(has_updates_badge),
                    NavItem::new(Route::Diagnostics.as_key(), "系统诊断", IconName::Activity),
                ],
            ),
        ]
    }
}

impl Focusable for StudioAppShell {
    fn focus_handle(&self, _cx: &App) -> FocusHandle { self.focus_handle.clone() }
}

impl Render for StudioAppShell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let decorations = window.window_decorations();
        let controls = window.window_controls();
        let sys_reduced = cx.reduce_motion();
        let mode = self.controller.effective_theme_mode();

        let (route, theme, collapsed, online, model_ready, runtime_ver, has_updates_badge, consent_decided, toast) =
            self.controller.with_state(|s| {
                let reduced = effective_reduced_motion(sys_reduced, s.prefs.fcitx5_fluent_ui_reduced_motion);
                let has_badge = s.snapshot.available_update_version.is_some()
                    || s.snapshot.updater_ext.app_update_available
                    || !s.snapshot.updater_ext.active_announcements.is_empty();
                (
                    s.route,
                    FluentTheme::for_mode(mode).with_reduced_motion(reduced),
                    s.prefs.sidebar_collapsed,
                    s.snapshot.runtime_online,
                    s.snapshot.model_ready,
                    s.snapshot.runtime_version.clone(),
                    has_badge,
                    s.snapshot.updater.consent_decided,
                    s.toast.clone(),
                )
            });

        if !consent_decided && !self.consent_transition.is_mounted() {
            self.consent_transition.open();
        }
        if self.last_route != route {
            self.last_route = route;
            self.route_generation = self.route_generation.wrapping_add(1);
        }
        self.sync_toast_timer(&toast, cx);

        let shell_entity = cx.entity().clone();
        let rail_w = if collapsed { px(58.0) } else { px(228.0) };
        let nav = sidebar_nav(
            &Self::nav_sections(has_updates_badge),
            route.as_key(),
            collapsed,
            Some(
                render_brand_header(collapsed, &runtime_ver, &theme, decorations, controls)
                    .into_any_element(),
            ),
            Some(render_sidebar_footer(collapsed, online, model_ready, &theme, cx).into_any_element()),
            &theme,
            move |id: SharedString, _window, cx| {
                if let Some(target) = Route::from_key(id.as_ref()) {
                    shell_entity.update(cx, |shell, cx| shell.open_route(target, cx));
                }
            },
        )
        .w(rail_w)
        .min_w(rail_w);

        let page_body = match route {
            Route::Models => models::render(self, &theme, cx),
            Route::Schemes => schemes::render(self, &theme, cx),
            Route::Lexicon => lexicon::render(self, &theme, cx),
            Route::Stats => dashboard::render(self, &theme, cx),
            Route::Preferences => preferences::render(self, &theme, cx),
            Route::Updates => updates::render(self, &theme, cx),
            Route::Diagnostics => diagnostics::render(self, &theme, cx),
        };
        let transitioned = entrance_transition(
            ElementId::Name(format!("otoha-route-enter-{}", self.route_generation).into()),
            page_body,
            &theme,
        );

        let content_max_w = if route == Route::Preferences { px(920.0) } else { px(1160.0) };
        let mut workspace_col = div()
            .w_full()
            .min_w_0()
            .max_w(content_max_w)
            .mx_auto()
            .px(px(28.0))
            .py(px(24.0))
            .flex()
            .flex_col()
            .gap(px(18.0));
        for banner in render_global_banners(self, &theme, cx) {
            workspace_col = workspace_col.child(banner);
        }
        workspace_col = workspace_col.child(transitioned);

        let right_pane = div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .child(render_titlebar(self, &theme, decorations, controls, cx))
            .child(
                page_canvas(&theme)
                    .id(ElementId::Name("otoha-page-scroll".into()))
                    .overflow_y_scroll()
                    .child(workspace_col),
            );

        let mut root = mica_shell(&theme)
            .relative()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key_down))
            .flex()
            .child(nav)
            .child(right_pane);

        if self.consent_transition.is_mounted() {
            root = root.child(consent_modal::render(self, &theme, cx));
        } else if self.trace_clear_transition.is_mounted() {
            root = root.child(render_clear_trace_confirm_modal(self, &theme, cx));
        } else if self.palette_transition.is_mounted() {
            root = root.child(palette::render(self, &theme, cx));
        } else if self.custom_keymap_modal_open {
            root = root.child(schemes::keymap_modal::render(self, &theme, cx));
        }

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
            root = root.child(lock_overlay_scroll(
                div()
                    .absolute()
                    .right(px(24.0))
                    .bottom(px(20.0))
                    .max_w(px(420.0))
                    .child(toast_banner(toast_data.message, toast_data.tone, Some(dismiss_btn), &theme)),
            ));
        }
        root.children(window_resize::render_resize_handles(decorations, window))
    }
}
