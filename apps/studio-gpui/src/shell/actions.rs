//! `StudioAppShell` 异步后台任务执行、浮层控制与键盘快捷键处理（从 `shell/mod.rs` 拆出）。

use std::sync::Arc;
use std::time::Duration;

use gpui::{Context, Focusable, KeyDownEvent, Window};
use otoha_fluent_widgets::{
    FluentTheme, OverlayTransition, ThemeMode, ToastTone, effective_reduced_motion,
};

use super::consent_modal::{self, ConsentDraft};
use super::palette_commands;
use super::{ShellController, StudioAppShell};
use crate::data::{CustomKeymapSummary, Route, StudioAction, StudioActionExt};
use crate::views::schemes;

impl StudioAppShell {
    /// 响应外部单实例唤醒、侧栏点击或托盘命令，切换路由并触发轻量后台刷新。
    pub fn open_route(&mut self, route: Route, cx: &mut Context<Self>) {
        if self.last_route != route {
            self.last_route = route;
            self.route_generation = self.route_generation.wrapping_add(1);
        }
        self.confirm_reset_app_modes = false;
        self.controller.navigate(route);
        self.trigger_background_refresh(cx);
        cx.notify();
    }

    /// 在后台工作线程异步执行慢操作，每 `150ms` 轮询 `live_progress()` 实时刷新进度条。
    pub(crate) fn run_action_async(&mut self, action: StudioAction, cx: &mut Context<Self>) {
        if !ShellController::is_slow_action(&action) {
            self.controller.dispatch(action);
            cx.notify();
            return;
        }
        let ctrl = Arc::clone(&self.controller);
        ctrl.begin_async_write(&action);
        let action_bg = action.clone();
        let ctrl_bg = Arc::clone(&ctrl);

        let bg_task = cx
            .background_executor()
            .spawn(async move { ctrl_bg.run_backend_blocking(&action_bg) });

        let ctrl_poll = Arc::clone(&ctrl);
        let poll_task = cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(150)).await;
            if ctrl_poll.sync_live_progress()
                && this.update(cx, |_shell, cx| cx.notify()).is_err()
            {
                break;
            }
        });

        cx.spawn(async move |this, cx| {
            let result = bg_task.await;
            drop(poll_task);
            let exit_requested = ctrl.commit_async_result(&action, result);
            let _ = this.update(cx, |_shell, cx| cx.notify());
            if exit_requested {
                cx.background_executor().timer(Duration::from_millis(300)).await;
                ctrl.shutdown_tray();
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
        cx.notify();
    }

    /// 在后台异步执行扩展指令（自动分流慢操作与实时进度同步）。
    pub(crate) fn run_action_ext_async(&mut self, ext: StudioActionExt, cx: &mut Context<Self>) {
        self.run_action_async(StudioAction::Ext(Box::new(ext)), cx);
    }

    pub(super) fn trigger_background_refresh(&self, cx: &mut Context<Self>) {
        let ctrl = Arc::clone(&self.controller);
        cx.spawn(async move |this, cx| {
            let (epoch, next) = cx
                .background_executor()
                .spawn(async move { ctrl.fetch_polled_snapshot_blocking() })
                .await;
            if let Some(snap) = next {
                let _ = this.update(cx, |shell, cx| {
                    if shell.controller.apply_polled_snapshot(epoch, snap) {
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    pub(crate) fn set_theme_mode(&mut self, mode: ThemeMode, cx: &mut Context<Self>) {
        self.controller.set_theme_override(None);
        self.controller.update_prefs(|p| p.theme = mode.into());
        let reduced = self.is_reduced_motion(cx);
        self.inputs.apply_theme(FluentTheme::for_mode(mode).with_reduced_motion(reduced), cx);
        cx.notify();
    }

    pub(super) fn is_reduced_motion(&self, cx: &Context<Self>) -> bool {
        let user_reduced = self.controller.with_state(|s| s.prefs.fcitx5_fluent_ui_reduced_motion);
        effective_reduced_motion(cx.reduce_motion(), user_reduced)
    }

    pub(crate) fn open_command_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.palette_active_idx = 0;
        self.palette_transition.open();
        self.inputs.command_palette.update(cx, |i, cx| {
            i.set_text("", cx);
            i.focus_handle(cx).focus(window, cx);
        });
        cx.notify();
    }

    pub(crate) fn close_command_palette(&mut self, cx: &mut Context<Self>) {
        let reduced = self.is_reduced_motion(cx);
        self.palette_transition.close(reduced, cx, |s| &mut s.palette_transition);
    }

    pub(super) fn palette_transition(&self) -> &OverlayTransition { &self.palette_transition }
    pub(super) fn palette_active_idx(&self) -> usize { self.palette_active_idx }
    pub(super) fn set_palette_active_idx(&mut self, idx: usize, cx: &mut Context<Self>) {
        if self.palette_active_idx != idx { self.palette_active_idx = idx; cx.notify(); }
    }

    pub(super) fn execute_selected_palette_entry(&mut self, cx: &mut Context<Self>) {
        let entries = palette_commands::filtered_entries(self, cx);
        if let Some(entry) = entries.get(self.palette_active_idx) {
            let act = entry.action.clone();
            palette_commands::execute_entry(act, self, cx);
        }
    }

    pub(super) fn consent_transition(&self) -> &OverlayTransition { &self.consent_transition }
    pub(super) fn consent_draft(&self) -> ConsentDraft { self.consent_draft }
    pub(super) fn toggle_consent_updates(&mut self, cx: &mut Context<Self>) {
        self.consent_draft.allow_updates = !self.consent_draft.allow_updates;
        if !self.consent_draft.allow_updates { self.consent_draft.allow_telemetry = false; }
        cx.notify();
    }
    pub(super) fn toggle_consent_auto_model(&mut self, cx: &mut Context<Self>) {
        self.consent_draft.auto_update_model = !self.consent_draft.auto_update_model;
        cx.notify();
    }
    pub(super) fn toggle_consent_telemetry(&mut self, cx: &mut Context<Self>) {
        self.consent_draft.allow_telemetry = !self.consent_draft.allow_telemetry;
        cx.notify();
    }
    pub(super) fn toggle_consent_fields(&mut self, cx: &mut Context<Self>) {
        self.consent_draft.show_fields = !self.consent_draft.show_fields;
        cx.notify();
    }
    pub(super) fn submit_consent_choice(
        &mut self,
        allow_updates: bool,
        allow_telemetry: bool,
        auto_update_model: bool,
        cx: &mut Context<Self>,
    ) {
        let reduced = self.is_reduced_motion(cx);
        self.consent_transition.close(reduced, cx, |s| &mut s.consent_transition);
        self.run_action_ext_async(
            consent_modal::consent_action(allow_updates, allow_telemetry, auto_update_model),
            cx,
        );
    }

    pub(super) fn trace_clear_transition(&self) -> &OverlayTransition { &self.trace_clear_transition }
    pub(crate) fn open_trace_clear_confirm(&mut self, cx: &mut Context<Self>) {
        self.trace_clear_transition.open();
        cx.notify();
    }
    pub(crate) fn close_trace_clear_confirm(&mut self, cx: &mut Context<Self>) {
        let reduced = self.is_reduced_motion(cx);
        self.trace_clear_transition.close(reduced, cx, |s| &mut s.trace_clear_transition);
    }

    pub(crate) fn pref_ui_flags(&self) -> (bool, bool) { (self.pref_advanced_expanded, self.confirm_reset_app_modes) }
    pub(crate) fn toggle_pref_advanced(&mut self, cx: &mut Context<Self>) { self.pref_advanced_expanded = !self.pref_advanced_expanded; cx.notify(); }
    pub(crate) fn set_confirm_reset_app_modes(&mut self, confirm: bool, cx: &mut Context<Self>) { self.confirm_reset_app_modes = confirm; cx.notify(); }
    pub(crate) fn schemes_fuzzy_expanded(&self) -> bool { self.schemes_fuzzy_expanded }
    pub(crate) fn toggle_schemes_fuzzy(&mut self, cx: &mut Context<Self>) { self.schemes_fuzzy_expanded = !self.schemes_fuzzy_expanded; cx.notify(); }
    pub(crate) fn custom_keymap_draft(&self) -> Option<&CustomKeymapSummary> { self.custom_keymap_draft.as_ref() }
    pub(crate) fn selected_keymap_final(&self) -> &str { &self.selected_keymap_final }
    pub(crate) fn close_custom_keymap_modal(&mut self, cx: &mut Context<Self>) { self.custom_keymap_modal_open = false; cx.notify(); }
    pub(crate) fn set_custom_keymap_draft(&mut self, draft: CustomKeymapSummary, cx: &mut Context<Self>) { self.custom_keymap_draft = Some(draft); cx.notify(); }
    pub(crate) fn set_selected_keymap_final(&mut self, fin: String, cx: &mut Context<Self>) { self.selected_keymap_final = fin; cx.notify(); }
    pub(crate) fn mutate_custom_keymap_draft(&mut self, f: impl FnOnce(&mut CustomKeymapSummary), cx: &mut Context<Self>) {
        if let Some(d) = self.custom_keymap_draft.as_mut() { f(d); cx.notify(); }
    }
    pub(crate) fn open_custom_keymap_modal(&mut self, cx: &mut Context<Self>) {
        let initial = self.controller.with_state(|s| {
            s.snapshot.custom_keymap.clone().or_else(|| {
                s.snapshot.schemes.iter().find(|sc| sc.id == "flypy").map(schemes::keymap_modal::import_template)
            })
        });
        self.custom_keymap_draft = initial;
        self.custom_keymap_modal_open = true;
        cx.notify();
    }

    pub(super) fn sync_toast_timer(&mut self, toast: &Option<crate::data::StudioToast>, cx: &mut Context<Self>) {
        let current_key = toast.as_ref().map(|t| (t.message.clone(), t.tone));
        if current_key == self.last_toast_key { return; }
        self.last_toast_key = current_key.clone();
        self.toast_timer = None;
        let Some((_, tone)) = current_key else { return; };
        let delay_ms = if tone == ToastTone::Error { 4500 } else { 2600 };
        self.toast_generation = self.toast_generation.wrapping_add(1);
        let toast_gen = self.toast_generation;
        self.toast_timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(delay_ms)).await;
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

    pub(super) fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let (mods, key) = (event.keystroke.modifiers, event.keystroke.key.as_str());
        if self.palette_transition.is_open() {
            let count = palette_commands::filtered_entries(self, cx).len();
            match key {
                "escape" => { self.close_command_palette(cx); return; }
                "down" if count > 0 => { self.palette_active_idx = (self.palette_active_idx + 1) % count; cx.notify(); return; }
                "up" if count > 0 => { self.palette_active_idx = (self.palette_active_idx + count - 1) % count; cx.notify(); return; }
                "enter" => { self.execute_selected_palette_entry(cx); return; }
                _ => {}
            }
        }
        if key == "escape" {
            if self.trace_clear_transition.is_open() { self.close_trace_clear_confirm(cx); }
            else if self.custom_keymap_modal_open { self.close_custom_keymap_modal(cx); }
            return;
        }
        if (mods.control || mods.platform) && !mods.alt {
            match key {
                "b" => { self.controller.update_prefs(|p| p.sidebar_collapsed = !p.sidebar_collapsed); cx.notify(); }
                "k" if !self.consent_transition.is_open() => {
                    if self.palette_transition.is_open() { self.close_command_palette(cx); }
                    else { self.open_command_palette(window, cx); }
                }
                _ => {}
            }
        }
    }
}
