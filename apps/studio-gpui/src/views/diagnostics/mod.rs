//! 控制面风格系统诊断视图（`DiagnosticsView`）。
//!
//! 顶部附带「复制 `otohactl doctor`」「刷新体检」「重启后台守护进程」，
//! 下方展示三联指标汇总、异常告警卡片（每条修复建议支持一键复制）与已通过项折叠区。

use gpui::{
    ClipboardItem, Context, Div, FontWeight, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, px,
};
use otoha_fluent_widgets::{
    BadgeTone, ButtonVariant, FluentTheme, IconName, button, disclosure_section, icon,
    page_header, panel_surface, status_badge, sunken_well,
};

use crate::data::{DiagnosticCheck, DiagnosticSeverity, StudioAction};
use crate::shell::StudioAppShell;

/// 渲染系统诊断与后台守护进程体检视图。
pub fn render(shell: &StudioAppShell, theme: &FluentTheme, cx: &mut Context<StudioAppShell>) -> Div {
    let (online, report, passed_expanded) = shell.controller().with_state(|s| {
        (s.snapshot.runtime_online, s.snapshot.diagnostics.clone(), s.diagnostics_passed_expanded)
    });
    let (ok_count, warn_count, err_count) = report.counts();
    let attention_count = warn_count + err_count;
    let issues: Vec<&DiagnosticCheck> =
        report.checks.iter().filter(|c| c.severity != DiagnosticSeverity::Ok).collect();
    let passed: Vec<&DiagnosticCheck> =
        report.checks.iter().filter(|c| c.severity == DiagnosticSeverity::Ok).collect();

    let header_actions = div()
        .min_w_0().flex().flex_wrap().items_center().justify_end().gap(px(8.0))
        .child(
            button("diag-copy-cli", "复制 doctor 命令", ButtonVariant::Ghost, theme).on_click(
                cx.listener(|_this, _ev, _w, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string("otohactl doctor".to_owned()));
                }),
            ),
        )
        .child(
            button("diag-refresh-btn", "刷新体检", ButtonVariant::Secondary, theme).on_click(
                cx.listener(|this, _ev, _w, cx| {
                    this.controller().dispatch(StudioAction::Refresh);
                    cx.notify();
                }),
            ),
        )
        .child(
            button("diag-restart-runtime-btn", "重启后台守护进程", ButtonVariant::Primary, theme)
                .on_click(cx.listener(|this, _ev, _w, cx| {
                    this.controller().dispatch(StudioAction::RestartRuntime);
                    cx.notify();
                })),
        )
        .into_any_element();

    let version_label = if report.runtime_version.is_empty() {
        "未连接".to_owned()
    } else {
        format!("v{}", report.runtime_version)
    };
    let endpoint_label = if report.service_endpoint.is_empty() {
        "等待守护进程监听本地 Socket".to_owned()
    } else {
        report.service_endpoint.clone()
    };

    let summary_strip = div()
        .w_full().min_w_0().flex().flex_wrap().gap(px(12.0))
        .child(summary_card(
            IconName::Activity,
            "推理守护进程",
            &version_label,
            if online { "在线" } else { "离线" },
            &endpoint_label,
            if online { BadgeTone::Signal } else { BadgeTone::Error },
            theme,
        ))
        .child(summary_card(
            if attention_count > 0 { IconName::AlertTriangle } else { IconName::CheckCircle },
            "待处理与告警",
            &format!("{attention_count}"),
            if err_count > 0 { "有异常" } else if warn_count > 0 { "有提醒" } else { "正常" },
            &format!("异常 {err_count} 项 · 提醒 {warn_count} 项"),
            if err_count > 0 { BadgeTone::Error } else if warn_count > 0 { BadgeTone::Warning } else { BadgeTone::Signal },
            theme,
        ))
        .child(summary_card(
            IconName::Shield,
            "通过检查项",
            &format!("{ok_count}"),
            "已核验",
            &format!("共检测 {} 个系统依赖与运行时状态", report.checks.len()),
            BadgeTone::Info,
            theme,
        ));

    let mut issues_section = div().w_full().min_w_0().flex().flex_col().gap(px(10.0));
    if issues.is_empty() {
        issues_section = issues_section.child(
            panel_surface(theme)
                .w_full().min_w_0().px(px(16.0)).py(px(14.0))
                .flex().items_center().justify_between().gap(px(12.0))
                .child(div().flex_1().min_w_0().text_size(px(13.0)).text_color(theme.text)
                    .child("当前未发现异常或告警项，本地推理与输入法环境运行正常。"))
                .child(status_badge("健康", BadgeTone::Signal, true, theme)),
        );
    } else {
        for (idx, check) in issues.iter().enumerate() {
            issues_section = issues_section.child(render_check_card(idx, check, theme, cx));
        }
    }

    let mut passed_list = div().w_full().min_w_0().flex().flex_col().gap(px(8.0));
    if passed.is_empty() {
        passed_list = passed_list.child(div().text_size(px(12.0)).text_color(theme.text_muted).child("暂无已通过检查项。"));
    } else {
        for check in passed {
            passed_list = passed_list.child(
                div().w_full().min_w_0().flex().items_center().justify_between().gap(px(12.0))
                    .child(
                        div().flex_1().min_w_0().flex().flex_col().gap(px(2.0))
                            .child(div().w_full().min_w_0().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).text_color(theme.text).child(check.title.clone()))
                            .child(div().w_full().min_w_0().text_size(px(11.5)).text_color(theme.text_muted).child(check.summary.clone())),
                    )
                    .child(status_badge("通过", BadgeTone::Signal, true, theme)),
            );
        }
    }

    let shell_toggle = cx.entity().clone();
    let passed_disclosure = disclosure_section(
        "diag-passed-disclosure",
        "已通过的系统检查项",
        Some("点击展开查看守护进程与 Fcitx5 前端环境详情".into()),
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
    );

    div()
        .w_full().min_w_0().flex().flex_col().gap(px(20.0))
        .child(page_header(
            "系统诊断",
            Some("合并展示守护进程与 Wayland/Fcitx5 前端体检状态，支持一键复制修复建议".into()),
            None,
            Some(header_actions),
            theme,
        ))
        .child(summary_strip)
        .child(issues_section)
        .child(passed_disclosure)
}

fn summary_card(
    icon_name: IconName,
    label: &str,
    figure: &str,
    badge_label: &str,
    detail: &str,
    tone: BadgeTone,
    theme: &FluentTheme,
) -> Div {
    let icon_color = match tone {
        BadgeTone::Signal => theme.signal,
        BadgeTone::Warning => theme.warning,
        BadgeTone::Error => theme.error,
        BadgeTone::Info => theme.info,
        _ => theme.primary,
    };
    panel_surface(theme)
        .flex_1().min_w(px(210.0)).px(px(16.0)).py(px(14.0)).flex().flex_col().gap(px(6.0))
        .child(
            div().w_full().min_w_0().flex().items_center().justify_between().gap(px(8.0))
                .child(
                    div().min_w_0().flex().items_center().gap(px(6.0))
                        .child(icon(icon_name, px(14.0), icon_color))
                        .child(div().min_w_0().truncate().text_size(px(12.0)).font_weight(FontWeight::MEDIUM).text_color(theme.text_secondary).child(label.to_owned())),
                )
                .child(status_badge(badge_label.to_owned(), tone, true, theme)),
        )
        .child(div().font_family(theme.font_mono).w_full().min_w_0().truncate().text_size(px(20.0)).font_weight(FontWeight::SEMIBOLD).text_color(theme.text).child(figure.to_owned()))
        .child(div().font_family(theme.font_mono).w_full().min_w_0().truncate().text_size(px(11.5)).text_color(theme.text_muted).child(detail.to_owned()))
}

fn render_check_card(
    idx: usize,
    check: &DiagnosticCheck,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let (badge_text, tone) = match check.severity {
        DiagnosticSeverity::Ok => ("通过", BadgeTone::Signal),
        DiagnosticSeverity::Warning => ("提醒", BadgeTone::Warning),
        DiagnosticSeverity::Error => ("异常", BadgeTone::Error),
    };
    let mut card = panel_surface(theme)
        .w_full().min_w_0().p(px(16.0)).flex().flex_col().gap(px(10.0))
        .child(
            div().w_full().min_w_0().flex().items_start().justify_between().gap(px(12.0))
                .child(
                    div().flex_1().min_w_0().flex().flex_col().gap(px(2.0))
                        .child(div().w_full().min_w_0().text_size(px(13.5)).font_weight(FontWeight::SEMIBOLD).text_color(theme.text).child(check.title.clone()))
                        .child(div().w_full().min_w_0().text_size(px(12.0)).text_color(theme.text_secondary).child(check.summary.clone())),
                )
                .child(status_badge(badge_text, tone, true, theme)),
        );
    if let Some(suggestion) = &check.suggestion {
        let sug_copy = suggestion.clone();
        card = card.child(
            sunken_well(theme)
                .w_full().min_w_0().flex().items_center().justify_between().gap(px(10.0))
                .child(div().flex_1().min_w_0().text_size(px(12.0)).text_color(theme.text_secondary).child(format!("建议：{suggestion}")))
                .child(
                    button(format!("diag-copy-sug-{idx}"), "复制建议", ButtonVariant::Ghost, theme)
                        .h(px(26.0))
                        .on_click(cx.listener(move |_this, _ev, _w, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(sug_copy.clone()));
                        })),
                ),
        );
    }
    card
}
