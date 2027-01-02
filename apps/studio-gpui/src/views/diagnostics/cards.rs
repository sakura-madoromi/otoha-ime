//! 系统诊断视图卡片辅助组件（三联状态摘要卡与异常/提醒排查卡）。

use gpui::{
    Context, Div, FontWeight, Hsla, ParentElement, StatefulInteractiveElement, Styled, div, px,
};
use otoha_fluent_widgets::{
    BadgeTone, ButtonVariant, FluentTheme, IconName, button_with_icon, icon, mono_text,
    panel_surface, status_badge, sunken_well,
};

use super::copy_with_feedback;
use crate::data::{DiagnosticCheck, DiagnosticSeverity};
use crate::shell::StudioAppShell;

/// 渲染「通过检查项」与「待处理项」单指标摘要卡。
pub(super) fn metric_summary_card(
    icon_name: IconName,
    label: &str,
    value: String,
    value_color: Hsla,
    theme: &FluentTheme,
) -> Div {
    panel_surface(theme)
        .min_w_0()
        .px(px(16.0))
        .py(px(14.0))
        .flex()
        .items_center()
        .gap(px(12.0))
        .child(
            div()
                .size(px(36.0))
                .flex_shrink_0()
                .rounded(theme.radius.sm)
                .bg(theme.bg_sunken)
                .flex()
                .items_center()
                .justify_center()
                .child(icon(icon_name, px(18.0), theme.text_secondary)),
        )
        .child(
            div()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(div().text_size(px(11.5)).text_color(theme.text_muted).child(label.to_owned()))
                .child(mono_text(theme).text_size(px(15.0)).font_weight(FontWeight::SEMIBOLD).text_color(value_color).child(value)),
        )
}

/// 渲染单条异常或提醒诊断卡片（修复建议以等宽 `theme.primary` 命令槽呈现并带 1.8s 绿勾复制反馈）。
pub(super) fn render_check_card(
    idx: usize,
    check: &DiagnosticCheck,
    copied_key: Option<&str>,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let (badge_text, tone, border_tint) = match check.severity {
        DiagnosticSeverity::Ok => ("通过", BadgeTone::Signal, theme.border),
        DiagnosticSeverity::Warning => ("提醒", BadgeTone::Warning, theme.warning.opacity(0.35)),
        DiagnosticSeverity::Error => ("异常", BadgeTone::Error, theme.error.opacity(0.35)),
    };
    let mut card = panel_surface(theme)
        .w_full()
        .min_w_0()
        .p(px(15.0))
        .border_color(border_tint)
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(
            div()
                .w_full()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(status_badge(badge_text, tone, true, theme))
                .child(div().flex_1().min_w_0().text_size(px(13.0)).font_weight(FontWeight::SEMIBOLD).text_color(theme.text).child(check.title.clone())),
        )
        .child(div().text_size(px(12.0)).text_color(theme.text_secondary).child(check.summary.clone()));

    if let Some(suggestion) = &check.suggestion {
        let key = format!("sug-{idx}");
        let is_copied = copied_key == Some(key.as_str());
        let sug_copy = suggestion.clone();
        card = card.child(
            sunken_well(theme)
                .w_full()
                .min_w_0()
                .py(px(8.0))
                .px(px(12.0))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(10.0))
                .child(mono_text(theme).flex_1().min_w_0().text_size(px(11.5)).text_color(theme.primary).child(suggestion.clone()))
                .child(
                    button_with_icon(
                        format!("diag-copy-sug-{idx}"),
                        if is_copied { IconName::Check } else { IconName::Copy },
                        if is_copied { "已复制" } else { "复制" },
                        ButtonVariant::Ghost,
                        theme,
                    )
                    .h(px(26.0))
                    .on_click(cx.listener(move |_this, _ev, _w, cx| {
                        copy_with_feedback(key.clone(), sug_copy.clone(), cx);
                    })),
                ),
        );
    }
    card
}
