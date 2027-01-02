//! 全局 5 类状态横幅调度与 Trace/隐私/版本失配三类高危提醒条。
//!
//! 严格按旧版 `AppStatusBanners.vue` 优先级顺序渲染：
//! 1. **Trace 加密输入诊断语料采集常驻红危横幅**（`trace_capture_active && !privacy_mode`）；
//! 2. **隐私无痕（ZDR）常驻条**（含一键退出隐私模式）；
//! 3. **后台推理引擎版本失配提醒条**（含一键平滑重启）；
//! 4. **零模型首次引导卡**（详见 `banners_ext`）；
//! 5. **官方签名公告条**（详见 `banners_ext`）。

use gpui::{
    Context, Div, FontWeight, ParentElement, StatefulInteractiveElement, Styled, div, px,
};
use otoha_fluent_widgets::{
    BadgeTone, ButtonVariant, FluentTheme, IconName, button, button_with_icon, icon, mono_text,
    panel_surface, status_badge,
};

use super::banners_ext::{render_announcement_banner, render_zero_model_banner};
use crate::data::{Route, StudioAction};
use crate::shell::StudioAppShell;

pub(super) use super::banners_ext::render_clear_trace_confirm_modal;

/// 按优先级构造顶部全局状态横幅列表。
pub(super) fn render_global_banners(
    shell: &StudioAppShell,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Vec<Div> {
    let busy = shell.controller().is_busy();
    let (
        online,
        trace_active,
        privacy_mode,
        version_mismatch,
        runtime_ver,
        model_ready,
        consent_decided,
        update_check_enabled,
        progress,
        rec_model,
        announcements,
    ) = shell.controller().with_state(|s| {
        let trace_act = !s.snapshot.config.privacy_mode
            && (s.snapshot.trace_capture_active
                || s.snapshot.trace_status.as_ref().is_some_and(|ts| ts.active));
        let recommended = s
            .snapshot
            .updater_ext
            .online_models
            .iter()
            .find(|m| m.preferred && m.compatible && !m.deprecated)
            .cloned();
        (
            s.snapshot.runtime_online,
            trace_act,
            s.snapshot.config.privacy_mode,
            s.snapshot.version_mismatch,
            s.snapshot.runtime_version.clone(),
            s.snapshot.model_ready,
            s.snapshot.updater.consent_decided,
            s.snapshot.updater.update_check_enabled,
            s.snapshot.updater.progress.clone(),
            recommended,
            s.snapshot.updater_ext.active_announcements.clone(),
        )
    });

    let mut banners = Vec::new();
    if online && trace_active {
        banners.push(render_trace_danger_banner(busy, theme, cx));
    }
    if online && privacy_mode {
        banners.push(render_privacy_banner(busy, theme, cx));
    }
    if online && version_mismatch {
        banners.push(render_version_mismatch_banner(&runtime_ver, busy, theme, cx));
    }
    if online && !model_ready && consent_decided {
        banners.push(render_zero_model_banner(
            update_check_enabled,
            rec_model,
            progress,
            busy,
            theme,
            cx,
        ));
    }
    for ann in announcements {
        banners.push(render_announcement_banner(ann, theme, cx));
    }
    banners
}

fn render_trace_danger_banner(
    busy: bool,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    panel_surface(theme)
        .w_full()
        .min_w_0()
        .border_color(theme.error.opacity(0.38))
        .bg(theme.error_bg)
        .px(px(16.0))
        .py(px(10.0))
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(10.0))
                .child(icon(IconName::Shield, px(16.0), theme.error))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            div()
                                .text_size(px(12.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.error)
                                .child("加密输入诊断语料采集已开启"),
                        )
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(theme.text)
                                .child("仅使用您的 OpenPGP 公钥加密并存放于本机私有目录，绝不联网；密码框、排除应用与敏感词命中的回合不会落盘。"),
                        ),
                ),
        )
        .child(
            div()
                .flex_shrink_0()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    button("banner-trace-manage", "前往管理 / 关闭", ButtonVariant::Secondary, theme)
                        .h(px(28.0))
                        .on_click(cx.listener(|this, _ev, _w, cx| {
                            this.open_route(Route::Preferences, cx);
                        })),
                )
                .child(
                    button_with_icon(
                        "banner-trace-clear",
                        IconName::Trash,
                        "一键删除密文",
                        ButtonVariant::Danger,
                        theme,
                    )
                    .h(px(28.0))
                    .on_click(cx.listener(move |this, _ev, _w, cx| {
                        if !busy {
                            this.open_trace_clear_confirm(cx);
                        }
                    })),
                ),
        )
}

fn render_privacy_banner(
    busy: bool,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    panel_surface(theme)
        .w_full()
        .min_w_0()
        .border_color(theme.primary.opacity(0.32))
        .bg(theme.primary_bg)
        .px(px(16.0))
        .py(px(10.0))
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(10.0))
                .child(icon(IconName::EyeOff, px(16.0), theme.primary))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(8.0))
                        .child(status_badge("隐私模式 ZDR", BadgeTone::Primary, true, theme))
                        .child(
                            div()
                                .min_w_0()
                                .text_size(px(12.0))
                                .text_color(theme.text)
                                .child("不读不写本地习惯库、暂停打字统计并绕过跨会话缓存；中文神经输入正常工作。"),
                        ),
                ),
        )
        .child(
            button("banner-exit-privacy", "退出隐私模式", ButtonVariant::Secondary, theme)
                .h(px(28.0))
                .on_click(cx.listener(move |this, _ev, _w, cx| {
                    if !busy {
                        this.controller().dispatch(StudioAction::SetPrivacyMode(false));
                        cx.notify();
                    }
                })),
        )
}

fn render_version_mismatch_banner(
    runtime_ver: &str,
    busy: bool,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    panel_surface(theme)
        .w_full()
        .min_w_0()
        .border_color(theme.warning.opacity(0.38))
        .bg(theme.warning_bg)
        .px(px(16.0))
        .py(px(10.0))
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(10.0))
                .child(icon(IconName::AlertTriangle, px(16.0), theme.warning))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            div()
                                .text_size(px(12.5))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.text)
                                .child("后台推理引擎仍运行旧版本，重启引擎后新特性即可即时生效"),
                        )
                        .child(
                            mono_text(theme)
                                .text_size(px(11.0))
                                .text_color(theme.text_muted)
                                .child(format!(
                                    "Runtime v{runtime_ver} · Studio v{}",
                                    env!("OTOHA_BUILD_VERSION")
                                )),
                        ),
                ),
        )
        .child(
            button_with_icon(
                "banner-restart-mismatch",
                IconName::RefreshCw,
                if busy { "重启中…" } else { "立即平滑重启引擎" },
                ButtonVariant::Primary,
                theme,
            )
            .h(px(28.0))
            .on_click(cx.listener(move |this, _ev, _w, cx| {
                if !busy {
                    this.run_action_async(StudioAction::RestartRuntime, cx);
                }
            })),
        )
}
