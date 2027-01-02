//! 模型包与输入方案横向对比表格模块：`model_compare`、`scheme_compare`。

use gpui::{
    Div, FontWeight, Hsla, InteractiveElement, ParentElement, Styled, div, prelude::FluentBuilder,
    px,
};
use otoha_fluent_widgets::{FluentTheme, apply_mono};

use crate::data::{
    LEGACY_SCHEME_LABELS, ModelStatsRow, SchemeStatsRow, format_stats_scheme_label,
    scheme_display_name,
};
use crate::views::dashboard::overlay::format_u64;

/// 渲染「模型包个人实测对比」表格卡片。
pub(super) fn render_model_compare(models: &[ModelStatsRow], theme: &FluentTheme) -> Div {
    if models.is_empty() {
        return empty_table_box("暂无模型包实测数据", theme);
    }
    let mut table = div().w_full().flex().flex_col().child(table_header(
        &[("模型包", false), ("字数", true), ("P@1", true), ("分差", true), ("P50 / P95", true)],
        [4, 2, 2, 1, 3],
        theme,
    ));
    let hover_bg = theme.bg_sunken.opacity(0.5);

    for (idx, m) in models.iter().enumerate() {
        let margin_str = if m.avg_margin > 0.0 {
            format!("{:.2}", m.avg_margin)
        } else {
            "—".to_owned()
        };
        table = table.child(
            div()
                .w_full()
                .grid()
                .grid_cols(12)
                .items_center()
                .px(px(10.0))
                .py(px(8.0))
                .text_size(px(12.0))
                .when(idx > 0, |d| d.border_t_1().border_color(theme.border_subtle))
                .hover(move |s| s.bg(hover_bg))
                .child(
                    div()
                        .col_span(4)
                        .min_w_0()
                        .truncate()
                        .text_color(theme.text)
                        .child(m.model_id.clone()),
                )
                .child(right_mono_cell(2, format_u64(m.chars), theme.text_secondary, false))
                .child(right_mono_cell(2, format!("{:.1}%", m.top1_hit_rate_pct), theme.text, true))
                .child(right_mono_cell(1, margin_str, theme.text_secondary, false))
                .child(right_mono_cell(
                    3,
                    format!("{:.1} / {:.1}ms", m.p50_latency_ms, m.p95_latency_ms),
                    theme.text_secondary,
                    false,
                )),
        );
    }
    table
}

/// 渲染「全拼与双拼效率横评」表格卡片（集成 `format_stats_scheme_label` 兼容旧方案别名）。
pub(super) fn render_scheme_compare(schemes: &[SchemeStatsRow], theme: &FluentTheme) -> Div {
    if schemes.is_empty() {
        return empty_table_box("暂无分方案统计记录", theme);
    }
    let mut table = div().w_full().flex().flex_col().child(table_header(
        &[("方案", false), ("字数", true), ("CPM", true), ("码长", true), ("P@1", true)],
        [4, 2, 2, 2, 2],
        theme,
    ));
    let hover_bg = theme.bg_sunken.opacity(0.5);

    for (idx, s) in schemes.iter().enumerate() {
        let label = format_stats_scheme_label(&s.scheme, true);
        let short_id = scheme_short_id(&s.scheme);
        let mut name_cell = div()
            .col_span(4)
            .min_w_0()
            .flex()
            .items_baseline()
            .gap(px(6.0))
            .child(
                div()
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.text)
                    .child(label),
            );
        if let Some(tag) = short_id {
            name_cell = name_cell.child(
                apply_mono(div())
                    .text_size(px(10.5))
                    .text_color(theme.text_muted)
                    .child(tag),
            );
        }

        table = table.child(
            div()
                .w_full()
                .grid()
                .grid_cols(12)
                .items_center()
                .px(px(10.0))
                .py(px(8.0))
                .text_size(px(12.0))
                .when(idx > 0, |d| d.border_t_1().border_color(theme.border_subtle))
                .hover(move |st| st.bg(hover_bg))
                .child(name_cell)
                .child(right_mono_cell(2, format_u64(s.chars), theme.text_secondary, false))
                .child(right_mono_cell(2, format!("{:.1}", s.cpm), theme.text, true))
                .child(right_mono_cell(
                    2,
                    format!("{:.2}", s.avg_code_length),
                    theme.text_secondary,
                    false,
                ))
                .child(right_mono_cell(2, format!("{:.1}%", s.top1_hit_rate_pct), theme.text, true)),
        );
    }
    table
}

fn empty_table_box(msg: &str, theme: &FluentTheme) -> Div {
    div()
        .w_full()
        .py(px(24.0))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(12.0))
        .text_color(theme.text_muted)
        .child(msg.to_owned())
}

fn table_header(cols: &[(&str, bool); 5], spans: [u16; 5], theme: &FluentTheme) -> Div {
    let mut row = div()
        .w_full()
        .grid()
        .grid_cols(12)
        .px(px(10.0))
        .py(px(7.0))
        .bg(theme.bg_sunken.opacity(0.70))
        .border_b_1()
        .border_color(theme.border)
        .text_size(px(11.0))
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme.text_muted);

    for ((title, right), span) in cols.iter().zip(spans) {
        row = row.child(
            div()
                .col_span(span)
                .flex()
                .when(*right, |d| d.justify_end())
                .child((*title).to_owned()),
        );
    }
    row
}

fn right_mono_cell(span: u16, text: String, color: Hsla, bold: bool) -> Div {
    apply_mono(div())
        .col_span(span)
        .flex()
        .justify_end()
        .text_color(color)
        .when(bold, |d| d.font_weight(FontWeight::SEMIBOLD))
        .child(text)
}

fn scheme_short_id(id: &str) -> Option<String> {
    let known = scheme_display_name(id) != id
        || LEGACY_SCHEME_LABELS.iter().any(|&(k, _)| k == id);
    if !known {
        return None;
    }
    if id.starts_with("otoha_") {
        Some("legacy".to_owned())
    } else {
        Some(id.to_owned())
    }
}
