//! 顶部三大核心 KPI 分割卡片：`speed_kpi`、`efficiency_kpi`、`neural_kpi`。
//!
//! 1:1 对齐旧版 `SpeedKpiWidget.vue`、`EfficiencyKpiWidget.vue` 与 `NeuralKpiWidget.vue`：
//! - 双列等分结构 + 中央细分隔线；
//! - 主数值 `26px` 等宽半粗体，零值优雅显示 `—`；
//! - 退格回改率超过 `15%` 自动应用 `theme.warning` 警示着色。

use gpui::{Div, FontWeight, Hsla, ParentElement, Styled, div, px, relative};
use otoha_fluent_widgets::{FluentTheme, apply_mono};

use crate::data::StatsOverview;

/// 渲染「打字与击键速度」KPI 卡片（`cpm`/`peak_cpm` 与 `kpm`/`peak_kpm`）。
pub(super) fn render_speed_kpi(overview: &StatsOverview, theme: &FluentTheme) -> Div {
    let cpm_val = if overview.cpm > 0.0 {
        format!("{:.1}", overview.cpm)
    } else {
        "—".to_owned()
    };
    let peak_cpm = if overview.peak_cpm > 0.0 {
        format!("峰值 {:.1}", overview.peak_cpm)
    } else {
        "峰值 —".to_owned()
    };
    let kpm_val = if overview.kpm > 0.0 {
        format!("{:.1}", overview.kpm)
    } else {
        "—".to_owned()
    };
    let peak_kpm = if overview.peak_kpm > 0.0 {
        format!("峰值 {:.1}", overview.peak_kpm)
    } else {
        "峰值 —".to_owned()
    };

    split_kpi_card(
        kpi_column("打字速度", &cpm_val, Some("字/分"), &peak_cpm, theme.text, false, theme),
        kpi_column("击键速度", &kpm_val, Some("键/分"), &peak_kpm, theme.text, true, theme),
    )
}

/// 渲染「码长与手感效率」KPI 卡片（`avg_code_length`/`punct_commit_rate_pct` 与 `backspace_rate_pct`/`abort_rate_pct`）。
pub(super) fn render_efficiency_kpi(overview: &StatsOverview, theme: &FluentTheme) -> Div {
    let code_len = if overview.avg_code_length > 0.0 {
        format!("{:.2}", overview.avg_code_length)
    } else {
        "—".to_owned()
    };
    let punct_sub = format!("标点顶屏 {:.1}%", overview.punct_commit_rate_pct);
    let bs_val = format!("{:.1}%", overview.backspace_rate_pct);
    let bs_color = if overview.backspace_rate_pct > 15.0 {
        theme.warning
    } else {
        theme.text
    };
    let abort_sub = format!("放弃率 {:.1}%", overview.abort_rate_pct);

    split_kpi_card(
        kpi_column("平均码长", &code_len, Some("键/字"), &punct_sub, theme.text, false, theme),
        kpi_column("退格回改", &bs_val, None, &abort_sub, bs_color, true, theme),
    )
}

/// 渲染「神经引擎核心指标」KPI 卡片（`top1_hit_rate_pct`/`neural_assist_rate_pct` 与 `cache_hit_rate_pct`/`multipath_rate_pct`）。
pub(super) fn render_neural_kpi(overview: &StatsOverview, theme: &FluentTheme) -> Div {
    let top1_val = if overview.commits_total > 0 {
        format!("{:.1}%", overview.top1_hit_rate_pct)
    } else {
        "—".to_owned()
    };
    let assist_sub = format!("神经辅助 {:.1}%", overview.neural_assist_rate_pct);
    let cache_val = if overview.predict_calls > 0 {
        format!("{:.1}%", overview.cache_hit_rate_pct)
    } else {
        "—".to_owned()
    };
    let multipath_sub = format!("多路径 {:.1}%", overview.multipath_rate_pct);

    split_kpi_card(
        kpi_column("首选命中率", &top1_val, None, &assist_sub, theme.text, false, theme),
        kpi_column("缓存命中", &cache_val, None, &multipath_sub, theme.text, true, theme),
    )
}

fn split_kpi_card(left: Div, right: Div) -> Div {
    div()
        .w_full()
        .h_full()
        .grid()
        .grid_cols(2)
        .gap(px(16.0))
        .px(px(12.0))
        .py(px(8.0))
        .child(left)
        .child(right)
}

fn kpi_column(
    label: &str,
    value: &str,
    unit: Option<&str>,
    sub: &str,
    value_color: Hsla,
    with_left_divider: bool,
    theme: &FluentTheme,
) -> Div {
    let mut val_row = div().mt(px(4.0)).flex().items_baseline().gap(px(4.0)).child(
        apply_mono(div())
            .text_size(px(26.0))
            .font_weight(FontWeight::SEMIBOLD)
            .line_height(relative(1.0))
            .text_color(value_color)
            .child(value.to_owned()),
    );
    if let Some(u) = unit {
        val_row = val_row.child(
            div()
                .text_size(px(11.0))
                .text_color(theme.text_muted)
                .whitespace_nowrap()
                .child(u.to_owned()),
        );
    }

    let mut col = div()
        .min_w_0()
        .flex()
        .flex_col()
        .justify_center()
        .child(
            div()
                .text_size(px(11.5))
                .text_color(theme.text_muted)
                .child(label.to_owned()),
        )
        .child(val_row)
        .child(
            apply_mono(div())
                .mt(px(6.0))
                .text_size(px(11.0))
                .text_color(theme.text_muted)
                .truncate()
                .child(sub.to_owned()),
        );

    if with_left_divider {
        col = col.border_l_1().border_color(theme.border_subtle).pl(px(16.0));
    }
    col
}
