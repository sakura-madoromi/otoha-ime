//! 直方图统计模块：`margin_confidence`（8 桶置信度分差）与 `latency_histogram`（12 桶推理延迟）。

use gpui::{Div, FontWeight, Hsla, ParentElement, Styled, div, prelude::FluentBuilder, px, relative};
use otoha_fluent_widgets::{FluentTheme, apply_mono};

use crate::data::StatsOverview;
use crate::views::dashboard::overlay::format_u64;

const MARGIN_LABELS: [&str; 8] = [
    "<0.2", "0.2–0.5", "0.5–1.0", "1.0–1.5", "1.5–2.5", "2.5–4.0", "4.0–6.0", "≥6.0",
];

const LATENCY_LABELS: [&str; 12] = [
    "<2", "2-4", "4-6", "6-8", "8-10", "10-14", "14-20", "20-30", "30-50", "50-100", "100-200",
    "200+",
];

/// 渲染「神经置信度与轮换漏斗」卡片（顶部 3 KPI + 8 桶分差直方图，前 3 桶 `theme.warning`）。
pub(super) fn render_margin_confidence(
    overview: &StatsOverview,
    histogram: &[u64; 8],
    theme: &FluentTheme,
) -> Div {
    let avg_str = if overview.avg_margin > 0.0 {
        format!("{:.2}", overview.avg_margin)
    } else {
        "—".to_owned()
    };
    let top_row = div()
        .w_full()
        .grid()
        .grid_cols(3)
        .border_b_1()
        .border_color(theme.border_subtle)
        .child(mini_stat_cell("平均分差", &avg_str, "nats", theme.text, false, theme))
        .child(mini_stat_cell(
            "低分差 Tab 提示",
            &format_u64(overview.hint_shown_total),
            "次",
            theme.text,
            true,
            theme,
        ))
        .child(mini_stat_cell(
            "Tab 轮换救回",
            &format!("{}", overview.tab_rescues_total),
            &format!("({:.0}%)", overview.tab_rescue_rate_pct),
            theme.text,
            true,
            theme,
        ));

    let total: u64 = histogram.iter().sum();
    let max_val = histogram.iter().copied().max().unwrap_or(1).max(1);

    let mut bars = div()
        .w_full()
        .h(px(96.0))
        .flex()
        .items_end()
        .gap(px(6.0))
        .border_b_1()
        .border_color(theme.border)
        .pb(px(4.0));
    let mut labels_row = apply_mono(div()).mt(px(4.0)).w_full().flex().gap(px(6.0));

    for (idx, (&count, &lbl)) in histogram.iter().zip(MARGIN_LABELS.iter()).enumerate() {
        let ratio = if count > 0 {
            (count as f32 / max_val as f32).clamp(0.08, 1.0)
        } else {
            0.04
        };
        let color = if idx < 3 { theme.warning } else { theme.primary };
        let opacity = if count > 0 { 0.88 } else { 0.14 };

        bars = bars.child(
            div()
                .flex_1()
                .min_w_0()
                .h_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_end()
                .gap(px(3.0))
                .child(
                    apply_mono(div())
                        .h(px(12.0))
                        .text_size(px(9.5))
                        .line_height(relative(1.0))
                        .text_color(theme.text_muted)
                        .child(if count > 0 { format!("{count}") } else { String::new() }),
                )
                .child(
                    div()
                        .w_full()
                        .h(px(74.0 * ratio))
                        .rounded_t(px(2.0))
                        .bg(color.opacity(opacity)),
                ),
        );

        labels_row = labels_row.child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .justify_center()
                .text_size(px(9.5))
                .text_color(theme.text_muted)
                .child(lbl),
        );
    }

    div().w_full().flex().flex_col().child(top_row).child(
        div()
            .px(px(12.0))
            .py(px(10.0))
            .flex()
            .flex_col()
            .child(
                div()
                    .mb(px(8.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .text_size(px(11.0))
                    .text_color(theme.text_muted)
                    .child("Top1–Top2 分差直方图（琥珀 = 低分差区）")
                    .child(apply_mono(div()).child(format!("n={total}"))),
            )
            .child(bars)
            .child(labels_row),
    )
}

/// 渲染「推理延迟与剪枝省算力」卡片（顶部 4 KPI + P99/AVG + 12 桶延迟直方图，后 4 桶 `theme.error`）。
pub(super) fn render_latency_histogram(
    overview: &StatsOverview,
    histogram: &[u64; 12],
    theme: &FluentTheme,
) -> Div {
    let top_row = div()
        .w_full()
        .grid()
        .grid_cols(4)
        .border_b_1()
        .border_color(theme.border_subtle)
        .child(mini_stat_cell(
            "P50",
            &format!("{:.1}", overview.p50_latency_ms),
            "ms",
            theme.text,
            false,
            theme,
        ))
        .child(mini_stat_cell(
            "P90",
            &format!("{:.1}", overview.p90_latency_ms),
            "ms",
            theme.text,
            true,
            theme,
        ))
        .child(mini_stat_cell(
            "P95",
            &format!("{:.1}", overview.p95_latency_ms),
            "ms",
            theme.text,
            true,
            theme,
        ))
        .child(mini_stat_cell(
            "Beam 剪枝",
            &format!("{:.1}%", overview.beam_pruned_pct),
            "",
            theme.signal,
            true,
            theme,
        ));

    let max_val = histogram.iter().copied().max().unwrap_or(1).max(1);
    let mut bars = div()
        .w_full()
        .h(px(96.0))
        .flex()
        .items_end()
        .gap(px(4.0))
        .border_b_1()
        .border_color(theme.border)
        .pb(px(4.0));
    let mut labels_row = apply_mono(div()).mt(px(4.0)).w_full().flex().gap(px(4.0));

    for (idx, (&count, &lbl)) in histogram.iter().zip(LATENCY_LABELS.iter()).enumerate() {
        let ratio = if count > 0 {
            (count as f32 / max_val as f32).clamp(0.06, 1.0)
        } else {
            0.03
        };
        let color = if idx >= 8 { theme.error } else { theme.primary };
        let opacity = if count > 0 { 0.88 } else { 0.14 };

        bars = bars.child(
            div()
                .flex_1()
                .min_w_0()
                .h_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_end()
                .child(
                    div()
                        .w_full()
                        .h(px(88.0 * ratio))
                        .rounded_t(px(2.0))
                        .bg(color.opacity(opacity)),
                ),
        );

        labels_row = labels_row.child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .justify_center()
                .text_size(px(9.0))
                .text_color(theme.text_muted)
                .child(if idx % 2 == 0 { lbl } else { "" }),
        );
    }

    div().w_full().flex().flex_col().child(top_row).child(
        div()
            .px(px(12.0))
            .py(px(10.0))
            .flex()
            .flex_col()
            .child(
                div()
                    .mb(px(8.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .text_size(px(11.0))
                    .text_color(theme.text_muted)
                    .child("单次神经推理延迟分布（ms）")
                    .child(apply_mono(div()).child(format!(
                        "P99 {:.1}ms · AVG {:.1}ms",
                        overview.p99_latency_ms, overview.avg_latency_ms
                    ))),
            )
            .child(bars)
            .child(labels_row),
    )
}

fn mini_stat_cell(
    label: &str,
    value: &str,
    unit: &str,
    color: Hsla,
    left_divider: bool,
    theme: &FluentTheme,
) -> Div {
    let mut val_row = div().mt(px(2.0)).flex().items_baseline().gap(px(3.0)).child(
        apply_mono(div())
            .text_size(px(14.0))
            .font_weight(FontWeight::BOLD)
            .text_color(color)
            .child(value.to_owned()),
    );
    if !unit.is_empty() {
        val_row = val_row.child(
            apply_mono(div())
                .text_size(px(10.0))
                .text_color(theme.text_muted)
                .child(unit.to_owned()),
        );
    }

    div()
        .px(px(12.0))
        .py(px(8.0))
        .min_w_0()
        .when(left_divider, |d| d.border_l_1().border_color(theme.border_subtle))
        .child(
            div()
                .text_size(px(11.0))
                .text_color(theme.text_muted)
                .truncate()
                .child(label.to_owned()),
        )
        .child(val_row)
}
