//! 分布与热力图模块：`source_breakdown`、`sentence_length`、`hourly_heatmap`。

use gpui::{Div, FontWeight, Hsla, ParentElement, Styled, div, prelude::FluentBuilder, px, relative};
use otoha_fluent_widgets::{FluentTheme, apply_mono};

use crate::data::{HourlyPoint, SourceBreakdown};
use crate::views::dashboard::overlay::{blend_hsla, format_u64};

const LENGTH_LABELS: [&str; 6] = ["1 字", "2 字", "3 字", "4–6 字", "7–12 字", "13+ 字"];

/// 渲染「候选取词来源构成」卡片（6 色堆叠圆角进度条 + 6 行明细）。
pub(super) fn render_source_breakdown(sources: &SourceBreakdown, theme: &FluentTheme) -> Div {
    let total = sources.total();
    let rows = [
        ("神经首选整句", sources.otoha_top1, theme.signal),
        ("备选 / Tab 轮换", sources.otoha_alt, theme.primary),
        ("神经前缀词组", sources.otoha_word, theme.primary_active),
        ("用户自定义短语", sources.user_phrase, theme.warning),
        ("原生工具 / Emoji", sources.utility, theme.text_muted),
        ("内置词库 / 单字", sources.rime_fallback, theme.border_strong),
    ];

    let mut bar = div()
        .w_full()
        .h(px(8.0))
        .rounded(px(999.0))
        .bg(theme.bg_sunken)
        .overflow_hidden()
        .flex();
    let mut list = div().flex_1().flex().flex_col().gap(px(9.0));

    for (label, count, color) in rows {
        let ratio = if total > 0 { count as f32 / total as f32 } else { 0.0 };
        if ratio > 0.0 {
            bar = bar.child(div().h_full().w(relative(ratio)).bg(color));
        }
        list = list.child(
            div()
                .w_full()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(10.0))
                .text_size(px(12.0))
                .child(
                    div()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .text_color(theme.text_secondary)
                        .child(div().size(px(8.0)).flex_shrink_0().rounded(px(999.0)).bg(color))
                        .child(div().truncate().child(label)),
                )
                .child(
                    apply_mono(div())
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .child(div().text_color(theme.text).child(format_u64(count)))
                        .child(
                            div()
                                .w(px(44.0))
                                .flex()
                                .justify_end()
                                .text_color(theme.text_muted)
                                .child(format!("{:.1}%", ratio * 100.0)),
                        ),
                ),
        );
    }

    div()
        .w_full()
        .h_full()
        .px(px(12.0))
        .py(px(8.0))
        .flex()
        .flex_col()
        .justify_between()
        .gap(px(14.0))
        .child(bar)
        .child(list)
}

/// 渲染「输入句长分布」横条图（4+ 字长句用 `theme.primary`，短词用 `theme.border_strong`）。
pub(super) fn render_sentence_length(histogram: &[u64; 6], theme: &FluentTheme) -> Div {
    let total: u64 = histogram.iter().sum();
    let max_val = histogram.iter().copied().max().unwrap_or(1).max(1);
    let mut col = div().w_full().flex().flex_col().gap(px(8.0));

    for (idx, (&count, &label)) in histogram.iter().zip(LENGTH_LABELS.iter()).enumerate() {
        let pct = if total > 0 { count as f64 / total as f64 * 100.0 } else { 0.0 };
        let bar_ratio = (count as f32 / max_val as f32).clamp(0.0, 1.0);
        let fill_color = if idx >= 3 { theme.primary } else { theme.border_strong };

        col = col.child(
            div()
                .w_full()
                .flex()
                .items_center()
                .gap(px(10.0))
                .text_size(px(12.0))
                .child(div().w(px(48.0)).flex_shrink_0().text_color(theme.text_secondary).child(label))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h(px(10.0))
                        .rounded(px(999.0))
                        .bg(theme.bg_sunken)
                        .overflow_hidden()
                        .child(div().h_full().w(relative(bar_ratio)).bg(fill_color)),
                )
                .child(
                    apply_mono(div())
                        .w(px(84.0))
                        .flex_shrink_0()
                        .flex()
                        .justify_end()
                        .gap(px(4.0))
                        .text_color(theme.text_secondary)
                        .child(format!("{count}"))
                        .child(div().text_color(theme.text_muted).child(format!("({pct:.0}%)"))),
                ),
        );
    }
    col
}

/// 渲染「24 小时活跃节律」2×12 热力矩阵与 5 级色标图例。
pub(super) fn render_hourly_heatmap(hourly: &[HourlyPoint], theme: &FluentTheme) -> Div {
    let mut by_hour = [0u64; 24];
    for pt in hourly {
        if let Some(slot) = by_hour.get_mut(pt.hour as usize) {
            *slot = pt.chars;
        }
    }
    let max_chars = by_hour.iter().copied().max().unwrap_or(1).max(1);
    let mut grid = div().w_full().grid().grid_cols(12).gap(px(4.0));

    for (hour, &chars) in by_hour.iter().enumerate() {
        let ratio = chars as f32 / max_chars as f32;
        let bg = heatmap_cell_bg(ratio, theme);
        let high_contrast = ratio >= 0.70;
        let hr_fg = if high_contrast { theme.text_on_color } else { theme.text_secondary };
        let val_fg = if high_contrast { theme.text_on_color.opacity(0.85) } else { theme.text_muted };

        grid = grid.child(
            div()
                .rounded(px(4.0))
                .bg(bg)
                .py(px(7.0))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .line_height(relative(1.0))
                .child(
                    apply_mono(div())
                        .text_size(px(10.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(hr_fg)
                        .child(format!("{hour:02}")),
                )
                .child(
                    apply_mono(div())
                        .mt(px(3.0))
                        .text_size(px(9.5))
                        .text_color(val_fg)
                        .child(if chars > 0 { format!("{chars}") } else { "-".to_owned() }),
                ),
        );
    }

    let swatch = |ratio: f32, bordered: bool| {
        div()
            .size(px(10.0))
            .rounded(px(2.0))
            .bg(heatmap_cell_bg(ratio, theme))
            .when(bordered, |d| d.border_1().border_color(theme.border))
    };

    let legend = apply_mono(div())
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .text_size(px(10.5))
        .text_color(theme.text_muted)
        .child("LOCAL 00–23H")
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(4.0))
                .child("LOW")
                .child(swatch(0.0, true))
                .child(swatch(0.20, false))
                .child(swatch(0.50, false))
                .child(swatch(0.95, false))
                .child("HIGH"),
        );

    div().w_full().flex().flex_col().gap(px(8.0)).child(grid).child(legend)
}

fn heatmap_cell_bg(ratio: f32, theme: &FluentTheme) -> Hsla {
    if ratio <= 0.0 {
        theme.bg_sunken
    } else if ratio < 0.25 {
        blend_hsla(theme.bg_sunken, theme.primary, 0.22)
    } else if ratio < 0.55 {
        blend_hsla(theme.bg_sunken, theme.primary, 0.48)
    } else if ratio < 0.82 {
        blend_hsla(theme.bg_sunken, theme.primary, 0.75)
    } else {
        theme.primary
    }
}
