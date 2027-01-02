//! 控制面风格系统诊断视图（`DiagnosticsView`，1:1 对齐 `DiagnosticsView.vue`）。
//!
//! - 页头 `#actions`：「重新检测」+「重启本地服务」；
//! - 三联摘要卡：「整体健康状态」「通过检查项（`ok / total` 及离线 `—`）」「待处理项（`N 项`）」；
//! - 离线专属 `otohactl doctor` 终端命令卡（带 1.8s 绿勾复制反馈）；
//! - 「需要注意的项目（N）」异常与提醒分组（等宽 `theme.primary` 修复命令槽 + 1.8s 绿勾复制反馈）；
//! - 默认折叠的健康检查明细（`ok_count == 0` 时自动隐藏）。

mod cards;

use std::time::Duration;

use gpui::prelude::FluentBuilder;
use gpui::{
    ClipboardItem, Context, Div, FontWeight, Global, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, px,
};
use otoha_fluent_widgets::{
    BadgeTone, ButtonVariant, FluentTheme, IconName, button_with_icon, disclosure_section, icon,
    mono_text, page_header, panel_surface, status_badge, sunken_well,
};

use cards::{metric_summary_card, render_check_card};
use crate::data::{DiagnosticCheck, DiagnosticSeverity, StudioAction};
use crate::shell::StudioAppShell;

#[derive(Default)]
struct DiagnosticsViewState {
    copied_key: Option<String>,
    copy_seq: u64,
}

impl Global for DiagnosticsViewState {}

pub(super) fn copy_with_feedback(key: String, text: String, cx: &mut Context<StudioAppShell>) {
    cx.write_to_clipboard(ClipboardItem::new_string(text));
    let seq = {
        let st = cx.default_global::<DiagnosticsViewState>();
        st.copy_seq = st.copy_seq.wrapping_add(1);
        st.copied_key = Some(key);
        st.copy_seq
    };
    cx.notify();
    cx.spawn(async move |this, cx| {
        cx.background_executor()
            .timer(Duration::from_millis(1800))
            .await;
        let _ = this.update(cx, |_shell, cx| {
            let st = cx.default_global::<DiagnosticsViewState>();
            if st.copy_seq == seq {
                st.copied_key = None;
                cx.notify();
            }
        });
    })
    .detach();
}

/// 渲染系统诊断与后台守护进程体检视图。
pub fn render(shell: &StudioAppShell, theme: &FluentTheme, cx: &mut Context<StudioAppShell>) -> Div {
    let (online, report, passed_expanded) = shell.controller().with_state(|s| {
        (
            s.snapshot.runtime_online,
            s.snapshot.diagnostics.clone(),
            s.diagnostics_passed_expanded,
        )
    });
    let copied_key = cx.default_global::<DiagnosticsViewState>().copied_key.clone();

    let (ok_count, warn_count, err_count) = report.counts();
    let total_count = report.checks.len();
    let issues: Vec<&DiagnosticCheck> =
        report.checks.iter().filter(|c| c.severity != DiagnosticSeverity::Ok).collect();
    let passed: Vec<&DiagnosticCheck> =
        report.checks.iter().filter(|c| c.severity == DiagnosticSeverity::Ok).collect();

    let header_actions = div()
        .min_w_0()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_end()
        .gap(px(8.0))
        .child(
            button_with_icon("diag-refresh-btn", IconName::RefreshCw, "重新检测", ButtonVariant::Secondary, theme)
                .on_click(cx.listener(|this, _ev, _w, cx| {
                    this.controller().dispatch(StudioAction::Refresh);
                    cx.notify();
                })),
        )
        .child(
            button_with_icon("diag-restart-runtime-btn", IconName::RotateCcw, "重启本地服务", ButtonVariant::Primary, theme)
                .on_click(cx.listener(|this, _ev, _w, cx| {
                    this.controller().dispatch(StudioAction::RestartRuntime);
                    cx.notify();
                })),
        )
        .into_any_element();

    let (health_icon, health_bg, health_fg, health_title, health_badge, health_tone) = if !online {
        (IconName::XCircle, theme.error_bg, theme.error, "推理服务离线".to_owned(), "离线", BadgeTone::Error)
    } else if err_count > 0 {
        (IconName::XCircle, theme.error_bg, theme.error, format!("{err_count} 项异常"), "异常", BadgeTone::Error)
    } else if warn_count > 0 {
        (IconName::AlertTriangle, theme.warning_bg, theme.warning, format!("{warn_count} 项提醒"), "留意", BadgeTone::Warning)
    } else {
        (IconName::CheckCircle, theme.signal_bg, theme.signal, "运行健康".to_owned(), "正常", BadgeTone::Signal)
    };

    let version_meta = if online && !report.runtime_version.is_empty() {
        format!("v{} · {}", report.runtime_version, report.service_endpoint)
    } else if !report.service_endpoint.is_empty() {
        report.service_endpoint.clone()
    } else {
        "本地推理服务".to_owned()
    };

    let summary_strip = div()
        .w_full()
        .min_w_0()
        .grid()
        .grid_cols(3)
        .gap(px(12.0))
        .child(
            panel_surface(theme)
                .min_w_0()
                .px(px(16.0))
                .py(px(14.0))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(10.0))
                .child(
                    div()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap(px(12.0))
                        .child(
                            div()
                                .size(px(36.0))
                                .flex_shrink_0()
                                .rounded(theme.radius.sm)
                                .bg(health_bg)
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(icon(health_icon, px(18.0), health_fg)),
                        )
                        .child(
                            div()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(2.0))
                                .child(div().text_size(px(11.5)).text_color(theme.text_muted).child("整体健康状态"))
                                .child(div().min_w_0().truncate().text_size(px(14.0)).font_weight(FontWeight::SEMIBOLD).text_color(theme.text).child(health_title))
                                .child(mono_text(theme).min_w_0().truncate().text_size(px(10.5)).text_color(theme.text_muted).child(version_meta)),
                        ),
                )
                .child(status_badge(health_badge, health_tone, true, theme)),
        )
        .child(metric_summary_card(
            IconName::Activity,
            "通过检查项",
            if online { format!("{ok_count} / {total_count}") } else { "—".to_owned() },
            theme.text,
            theme,
        ))
        .child(metric_summary_card(
            IconName::Shield,
            "待处理项",
            format!("{} 项", issues.len()),
            if err_count > 0 { theme.error } else if !issues.is_empty() { theme.warning } else { theme.signal },
            theme,
        ));

    let mut page = div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(20.0))
        .child(page_header(
            "系统诊断",
            Some("检查本地推理服务、模型加载与输入法前端连接状态".into()),
            None,
            Some(header_actions),
            theme,
        ))
        .child(summary_strip);

    if !online {
        let offline_copied = copied_key.as_deref() == Some("offline_cmd");
        page = page.child(
            panel_surface(theme)
                .w_full()
                .min_w_0()
                .p(px(16.0))
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(div().text_size(px(12.5)).text_color(theme.text_secondary).child("可以在终端运行以下命令查看完整环境与服务诊断信息："))
                .child(
                    sunken_well(theme)
                        .w_full()
                        .min_w_0()
                        .py(px(10.0))
                        .px(px(14.0))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(10.0))
                        .child(mono_text(theme).flex_1().min_w_0().text_size(px(12.5)).text_color(theme.primary).child("otohactl doctor"))
                        .child(
                            button_with_icon(
                                "diag-copy-offline-doctor",
                                if offline_copied { IconName::Check } else { IconName::Copy },
                                if offline_copied { "已复制" } else { "复制命令" },
                                ButtonVariant::Ghost,
                                theme,
                            )
                            .h(px(26.0))
                            .on_click(cx.listener(|_this, _ev, _w, cx| {
                                copy_with_feedback("offline_cmd".to_owned(), "otohactl doctor".to_owned(), cx);
                            })),
                        ),
                ),
        );
    }

    if !issues.is_empty() {
        let mut issues_section = div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                div()
                    .px(px(2.0))
                    .text_size(px(12.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text_secondary)
                    .child(format!("需要注意的项目（{}）", issues.len())),
            );
        for (idx, check) in issues.iter().enumerate() {
            issues_section = issues_section.child(render_check_card(
                idx,
                check,
                copied_key.as_deref(),
                theme,
                cx,
            ));
        }
        page = page.child(issues_section);
    } else if online {
        page = page.child(
            panel_surface(theme)
                .w_full()
                .min_w_0()
                .px(px(16.0))
                .py(px(14.0))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .child(div().flex_1().min_w_0().text_size(px(13.0)).text_color(theme.text).child("当前未发现异常或告警项，本地推理与输入法环境运行正常。"))
                .child(status_badge("健康", BadgeTone::Signal, true, theme)),
        );
    }

    if !passed.is_empty() {
        let mut passed_list = div().w_full().min_w_0().flex().flex_col();
        for (idx, check) in passed.iter().enumerate() {
            passed_list = passed_list.child(
                div()
                    .w_full()
                    .min_w_0()
                    .py(px(10.0))
                    .when(idx > 0, |r| r.border_t_1().border_color(theme.border_subtle))
                    .flex()
                    .flex_wrap()
                    .items_start()
                    .justify_between()
                    .gap(px(10.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(div().size(px(6.0)).rounded_full().bg(theme.signal))
                            .child(div().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).text_color(theme.text).child(check.title.clone())),
                    )
                    .child(div().text_size(px(12.0)).text_color(theme.text_muted).child(check.summary.clone())),
            );
        }

        let shell_toggle = cx.entity().clone();
        page = page.child(disclosure_section(
            "diag-passed-disclosure",
            "全部健康检查明细",
            Some(format!("{ok_count} 项全部正常").into()),
            Some(status_badge(format!("{ok_count} 项通过"), BadgeTone::Signal, false, theme).into_any_element()),
            passed_expanded,
            theme,
            move |_w, cx| {
                shell_toggle.update(cx, |s, cx| {
                    s.controller().toggle_diagnostics_passed();
                    cx.notify();
                });
            },
            passed_list.into_any_element(),
        ));
    }

    page
}
