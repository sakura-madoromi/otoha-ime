//! 瘦身版固定布局输入与推理统计视图（`StatsView`）。
//!
//! 严格坚持减法原则，采用简洁的 CLI Proxy API 控制面固定布局：
//! - 时间窗分段选择（`today` / `7d` / `30d` / `all`）与二次确认「重置统计」；
//! - 顶部 4 项核心 KPI 摘要（总字数、击键效率、首选命中率、平均延迟）；
//! - 纯 GPUI 纵向柱状趋势图 + 模型/候选来源双列水平分布条（无拖拽 Bento、无分享卡片导出）。

use gpui::{
    Context, Div, FontWeight, IntoElement, ParentElement, SharedString, StatefulInteractiveElement,
    Styled, div, px,
};
use otoha_fluent::{
    BadgeTone, ButtonVariant, FluentTheme, SegmentOption, button, page_header, panel_surface,
    segmented_control, slider_track, status_badge, sunken_well,
};

use crate::state::{DistributionItem, StatsRange, StudioAction};
use crate::ui::StudioAppShell;

/// 渲染瘦身版固定布局统计分析视图。
pub fn render(shell: &StudioAppShell, theme: &FluentTheme, cx: &mut Context<StudioAppShell>) -> Div {
    let (online, stats, confirm_reset) = shell.controller().with_state(|s| {
        (
            s.snapshot.runtime_online,
            s.snapshot.stats.clone(),
            s.confirm_reset_stats,
        )
    });

    let range_opts = [
        SegmentOption::new("today", "今日"),
        SegmentOption::new("7d", "近 7 天"),
        SegmentOption::new("30d", "近 30 天"),
        SegmentOption::new("all", "全部"),
    ];
    let shell_range = cx.entity().clone();

    let reset_btn = if confirm_reset {
        div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(
                button("stats-reset-cancel", "取消", ButtonVariant::Ghost, theme).on_click(
                    cx.listener(|this, _ev, _w, cx| {
                        this.controller().set_confirm_reset_stats(false);
                        cx.notify();
                    }),
                ),
            )
            .child(
                button("stats-reset-confirm", "确认重置统计", ButtonVariant::Danger, theme)
                    .on_click(cx.listener(move |this, _ev, _w, cx| {
                        if online {
                            this.controller().dispatch(StudioAction::ResetStats);
                            cx.notify();
                        }
                    })),
            )
    } else {
        div().child(
            button("stats-reset-ask", "重置统计", ButtonVariant::Secondary, theme).on_click(
                cx.listener(move |this, _ev, _w, cx| {
                    if online {
                        this.controller().set_confirm_reset_stats(true);
                        cx.notify();
                    }
                }),
            ),
        )
    };

    let header_actions = div()
        .flex()
        .items_center()
        .gap(px(10.0))
        .child(segmented_control(
            "stats-range",
            &range_opts,
            stats.range.as_key(),
            theme,
            move |id: SharedString, _w, cx| {
                if let Some(next) = StatsRange::from_key(id.as_ref()) {
                    shell_range.update(cx, |s, cx| {
                        s.controller().dispatch(StudioAction::SetStatsRange(next));
                        cx.notify();
                    });
                }
            },
        ))
        .child(reset_btn)
        .into_any_element();

    // 顶部 4 项核心 KPI 固定网格
    let kpi_strip = div()
        .w_full()
        .flex()
        .gap(px(12.0))
        .child(kpi_card(
            "总输出字数",
            &format!("{}", stats.total_chars),
            &format!("有效击键 {} 次", stats.total_keystrokes),
            BadgeTone::Primary,
            theme,
        ))
        .child(kpi_card(
            "击键效率",
            &format!("{:.2} 字/键", stats.chars_per_keystroke),
            "含简拼与未完音节续写增益",
            BadgeTone::Signal,
            theme,
        ))
        .child(kpi_card(
            "首选命中率",
            &format!("{:.1}%", stats.top1_hit_rate * 100.0),
            "第一候选项直接上屏比例",
            BadgeTone::Info,
            theme,
        ))
        .child(kpi_card(
            "平均推理延迟",
            &format!("{:.1} ms", stats.avg_latency_ms),
            "本地离线守护进程单次前向耗时",
            BadgeTone::Neutral,
            theme,
        ));

    // 纯 GPUI 纵向柱状趋势图
    let max_chars = stats
        .trend
        .iter()
        .map(|p| p.chars)
        .max()
        .unwrap_or(1)
        .max(1);
    let mut bars = div()
        .w_full()
        .h(px(140.0))
        .pt(px(8.0))
        .flex()
        .items_end()
        .gap(px(10.0));

    if stats.trend.is_empty() {
        bars = bars.child(
            div()
                .text_size(px(12.5))
                .text_color(theme.text_muted)
                .child("当前时间窗暂无趋势采样数据。"),
        );
    } else {
        for point in &stats.trend {
            let ratio = (point.chars as f32 / max_chars as f32).clamp(0.06, 1.0);
            let bar_height = 96.0 * ratio;
            bars = bars.child(
                div()
                    .flex_1()
                    .h_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_end()
                    .gap(px(6.0))
                    .child(
                        div()
                            .text_size(px(10.5))
                            .text_color(theme.text_muted)
                            .child(format!("{}", point.chars)),
                    )
                    .child(
                        div()
                            .w(px(28.0))
                            .h(px(bar_height))
                            .rounded(theme.radius.xs)
                            .bg(theme.primary),
                    )
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(theme.text_secondary)
                            .child(point.label.clone()),
                    ),
            );
        }
    }

    let trend_card = panel_surface(theme)
        .w_full()
        .p(px(16.0))
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(13.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text)
                        .child("上屏字数趋势"),
                )
                .child(status_badge("本地统计", BadgeTone::Neutral, false, theme)),
        )
        .child(sunken_well(theme).child(bars));

    // 模型与候选来源双列分布卡片
    let dist_row = div()
        .w_full()
        .flex()
        .gap(px(12.0))
        .child(render_distribution_card(
            "模型使用分布",
            &stats.model_distribution,
            theme,
        ))
        .child(render_distribution_card(
            "候选来源分布",
            &stats.source_distribution,
            theme,
        ));

    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(20.0))
        .child(page_header(
            "数据统计",
            Some("仅保存在本机 SQLite 的轻量输入与推理效率汇总（严格遵守隐私无痕 ZDR 策略）".into()),
            None,
            Some(header_actions),
            theme,
        ))
        .child(kpi_strip)
        .child(trend_card)
        .child(dist_row)
}

fn kpi_card(label: &str, figure: &str, sub: &str, tone: BadgeTone, theme: &FluentTheme) -> Div {
    panel_surface(theme)
        .flex_1()
        .px(px(16.0))
        .py(px(14.0))
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(12.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.text_secondary)
                        .child(label.to_owned()),
                )
                .child(status_badge("核心", tone, true, theme)),
        )
        .child(
            div()
                .text_size(px(20.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text)
                .child(figure.to_owned()),
        )
        .child(div().text_size(px(11.5)).text_color(theme.text_muted).child(sub.to_owned()))
}

fn render_distribution_card(
    title: &str,
    items: &[DistributionItem],
    theme: &FluentTheme,
) -> Div {
    let mut rows = sunken_well(theme).flex().flex_col().gap(px(10.0));
    if items.is_empty() {
        rows = rows.child(
            div()
                .text_size(px(12.0))
                .text_color(theme.text_muted)
                .child("暂无分布记录。"),
        );
    } else {
        for item in items {
            rows = rows.child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(10.0))
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(12.5))
                            .text_color(theme.text)
                            .child(item.label.clone()),
                    )
                    .child(slider_track(item.ratio, theme))
                    .child(
                        div()
                            .min_w(px(48.0))
                            .text_size(px(11.5))
                            .text_color(theme.text_muted)
                            .child(format!("{:.0}%", item.ratio * 100.0)),
                    ),
            );
        }
    }

    panel_surface(theme)
        .flex_1()
        .p(px(16.0))
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(
            div()
                .text_size(px(13.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text)
                .child(title.to_owned()),
        )
        .child(rows)
}
