//! 瘦身版固定布局输入与推理统计视图（`StatsView`）。
//!
//! 统计暂停提示条 + 时间窗分段 + 刷新 / JSON·CSV 脱敏导出 / 重置 +
//! 核心 KPI（总字数、CPM、击键效率、首选命中率、均值/P95 延迟）+ 趋势柱图 + 双列分布。

use gpui::{
    ClipboardItem, Context, Div, FontWeight, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div, px,
};
use otoha_fluent_widgets::{
    BadgeTone, ButtonVariant, FluentTheme, IconName, SegmentOption, button, icon, page_header,
    panel_surface, segmented_control, slider_track, status_badge, sunken_well,
};

use crate::data::{
    DistributionItem, ExtendedConfigPatch, StatsRange, StudioAction, StudioActionExt,
};
use crate::shell::StudioAppShell;

/// 渲染瘦身版固定布局统计分析视图。
pub fn render(shell: &StudioAppShell, theme: &FluentTheme, cx: &mut Context<StudioAppShell>) -> Div {
    let (online, privacy_mode, stats, confirm_reset, last_export) =
        shell.controller().with_state(|s| {
            (
                s.snapshot.runtime_online,
                s.snapshot.config.privacy_mode,
                s.snapshot.stats.clone(),
                s.confirm_reset_stats,
                s.snapshot.last_export_content.clone(),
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
        div().flex().items_center().gap(px(6.0))
            .child(button("stats-reset-cancel", "取消", ButtonVariant::Ghost, theme).on_click(
                cx.listener(|this, _ev, _w, cx| {
                    this.controller().set_confirm_reset_stats(false);
                    cx.notify();
                }),
            ))
            .child(button("stats-reset-confirm", "确认重置", ButtonVariant::Danger, theme).on_click(
                cx.listener(move |this, _ev, _w, cx| {
                    if online {
                        this.controller().dispatch(StudioAction::ResetStats);
                        cx.notify();
                    }
                }),
            ))
    } else {
        div().child(button("stats-reset-ask", "重置统计", ButtonVariant::Secondary, theme).on_click(
            cx.listener(move |this, _ev, _w, cx| {
                if online {
                    this.controller().set_confirm_reset_stats(true);
                    cx.notify();
                }
            }),
        ))
    };

    let export_btn = |id: &'static str, label: &'static str, fmt: &'static str, cx: &mut Context<StudioAppShell>| {
        button(id, label, ButtonVariant::Secondary, theme).on_click(cx.listener(move |this, _ev, _w, cx| {
            if online {
                this.controller().dispatch(StudioAction::Ext(Box::new(
                    StudioActionExt::ExportStats { format: fmt.to_owned() },
                )));
                if let Some(txt) = this.controller().with_state(|s| s.snapshot.last_export_content.clone()) {
                    cx.write_to_clipboard(ClipboardItem::new_string(txt));
                }
                cx.notify();
            }
        }))
    };

    let header_actions = div()
        .min_w_0().flex().flex_wrap().items_center().justify_end().gap(px(8.0))
        .child(segmented_control("stats-range", &range_opts, stats.range.as_key(), theme, move |id: SharedString, _w, cx| {
            if let Some(next) = StatsRange::from_key(id.as_ref()) {
                shell_range.update(cx, |s, cx| {
                    s.controller().dispatch(StudioAction::SetStatsRange(next));
                    cx.notify();
                });
            }
        }))
        .child(button("stats-refresh-btn", "刷新", ButtonVariant::Ghost, theme).on_click(cx.listener(|this, _ev, _w, cx| {
            this.controller().dispatch(StudioAction::Refresh);
            cx.notify();
        })))
        .child(export_btn("stats-export-json", "导出 JSON", "json", cx))
        .child(export_btn("stats-export-csv", "导出 CSV", "csv", cx))
        .child(reset_btn.flex_shrink_0())
        .into_any_element();

    let mut page = div()
        .w_full().min_w_0().flex().flex_col().gap(px(20.0))
        .child(page_header(
            "数据统计",
            Some("仅保存在本机 SQLite 的纯数值输入与推理效率汇总（零明文、支持脱敏导出）".into()),
            None,
            Some(header_actions),
            theme,
        ));

    if stats.stats_paused || privacy_mode {
        page = page.child(render_paused_banner(online, privacy_mode, theme, cx));
    }

    let kpi_strip = div()
        .w_full().min_w_0().flex().flex_wrap().gap(px(12.0))
        .child(kpi_card("总输出字数", &format!("{}", stats.total_chars), &format!("有效击键 {} 次", stats.total_keystrokes), BadgeTone::Primary, theme))
        .child(kpi_card("输入速度 (CPM)", &format!("{:.0} 字/分", stats.cpm), &format!("击键效率 {:.2} 字/键", stats.chars_per_keystroke), BadgeTone::Signal, theme))
        .child(kpi_card("首选命中率", &format!("{:.1}%", stats.top1_hit_rate * 100.0), "第一候选项直接上屏比例", BadgeTone::Info, theme))
        .child(kpi_card("推理延迟 (均值 / P95)", &format!("{:.1} / {:.1} ms", stats.avg_latency_ms, stats.p95_latency_ms), "本地离线守护进程前向耗时", BadgeTone::Neutral, theme));

    page = page
        .child(kpi_strip)
        .child(render_trend_card(&stats, theme))
        .child(
            div().w_full().min_w_0().flex().flex_wrap().gap(px(12.0))
                .child(render_distribution_card("模型使用分布", &stats.model_distribution, theme))
                .child(render_distribution_card("候选来源分布", &stats.source_distribution, theme)),
        );

    if let Some(content) = last_export {
        let copy_txt = content.clone();
        let preview: String = content.chars().take(400).collect();
        page = page.child(
            panel_surface(theme)
                .w_full().min_w_0().p(px(14.0)).flex().flex_col().gap(px(8.0))
                .child(
                    div().w_full().min_w_0().flex().items_center().justify_between().gap(px(8.0))
                        .child(div().text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).text_color(theme.text).child("最近导出预览（已尝试复制至剪贴板）"))
                        .child(button("stats-copy-export", "再次复制", ButtonVariant::Ghost, theme).h(px(26.0)).on_click(
                            cx.listener(move |_this, _ev, _w, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(copy_txt.clone()));
                            }),
                        )),
                )
                .child(sunken_well(theme).w_full().min_w_0().child(
                    div().font_family(theme.font_mono).text_size(px(11.0)).text_color(theme.text_secondary).child(preview),
                )),
        );
    }
    page
}

fn render_paused_banner(online: bool, privacy_mode: bool, theme: &FluentTheme, cx: &mut Context<StudioAppShell>) -> Div {
    let msg = if privacy_mode {
        "全局隐私无痕模式（ZDR）已开启，统计记录已暂停；退出隐私模式后恢复。"
    } else {
        "本地打字统计已手动关闭，当前仅展示历史汇总数据。"
    };
    let btn = if privacy_mode {
        button("stats-exit-privacy", "退出隐私模式", ButtonVariant::Primary, theme).on_click(cx.listener(move |this, _ev, _w, cx| {
            if online {
                this.controller().dispatch(StudioAction::SetPrivacyMode(false));
                cx.notify();
            }
        }))
    } else {
        button("stats-enable-btn", "启用统计", ButtonVariant::Primary, theme).on_click(cx.listener(move |this, _ev, _w, cx| {
            if online {
                this.controller().dispatch(StudioAction::Ext(Box::new(
                    StudioActionExt::PatchConfig(ExtendedConfigPatch::StatsEnabled(true)),
                )));
                cx.notify();
            }
        }))
    };
    panel_surface(theme)
        .w_full().min_w_0().px(px(16.0)).py(px(12.0)).flex().flex_wrap().items_center().justify_between().gap(px(10.0))
        .child(
            div().flex_1().min_w_0().flex().items_center().gap(px(8.0))
                .child(icon(IconName::AlertTriangle, px(15.0), theme.warning))
                .child(div().flex_1().min_w_0().text_size(px(12.5)).text_color(theme.text).child(msg)),
        )
        .child(btn)
}

fn render_trend_card(stats: &crate::data::StatsSnapshot, theme: &FluentTheme) -> Div {
    let max_chars = stats.trend.iter().map(|p| p.chars).max().unwrap_or(1).max(1);
    let count = stats.trend.len();
    let label_stride = if count > 16 { (count / 6).max(1) } else if count > 8 { 2 } else { 1 };
    let mut bars = div().w_full().min_w_0().h(px(140.0)).pt(px(8.0)).flex().items_end().gap(if count > 14 { px(3.0) } else { px(8.0) });
    if stats.trend.is_empty() {
        bars = bars.child(div().text_size(px(12.5)).text_color(theme.text_muted).child("当前时间窗暂无趋势采样数据。"));
    } else {
        for (idx, point) in stats.trend.iter().enumerate() {
            let ratio = (point.chars as f32 / max_chars as f32).clamp(0.06, 1.0);
            let show_label = idx == 0 || idx + 1 == count || idx % label_stride == 0;
            bars = bars.child(
                div().flex_1().min_w_0().h_full().flex().flex_col().items_center().justify_end().gap(px(6.0))
                    .child(div().h(px(14.0)).font_family(theme.font_mono).text_size(px(10.5)).text_color(theme.text_muted).child(if count <= 10 { format!("{}", point.chars) } else { String::new() }))
                    .child(div().w_full().max_w(px(36.0)).h(px(96.0 * ratio)).rounded(theme.radius.xs).bg(theme.primary))
                    .child(div().h(px(14.0)).font_family(theme.font_mono).whitespace_nowrap().text_size(px(10.5)).text_color(theme.text_secondary).child(if show_label { point.label.clone() } else { String::new() })),
            );
        }
    }
    panel_surface(theme)
        .w_full().min_w_0().p(px(16.0)).flex().flex_col().gap(px(10.0))
        .child(div().flex().items_center().justify_between()
            .child(div().text_size(px(13.5)).font_weight(FontWeight::SEMIBOLD).text_color(theme.text).child("上屏字数趋势"))
            .child(status_badge("本地纯数值", BadgeTone::Neutral, false, theme)))
        .child(sunken_well(theme).w_full().min_w_0().overflow_hidden().child(bars))
}

fn kpi_card(label: &str, figure: &str, sub: &str, tone: BadgeTone, theme: &FluentTheme) -> Div {
    let dot_color = match tone {
        BadgeTone::Primary => theme.primary,
        BadgeTone::Signal => theme.signal,
        BadgeTone::Warning => theme.warning,
        BadgeTone::Error => theme.error,
        BadgeTone::Info => theme.info,
        BadgeTone::Neutral => theme.text_muted,
    };
    panel_surface(theme)
        .flex_1().min_w(px(180.0)).px(px(16.0)).py(px(14.0)).flex().flex_col().gap(px(6.0))
        .child(
            div().w_full().min_w_0().flex().items_center().justify_between().gap(px(8.0))
                .child(div().min_w_0().truncate().text_size(px(12.0)).font_weight(FontWeight::MEDIUM).text_color(theme.text_secondary).child(label.to_owned()))
                .child(div().flex_shrink_0().w(px(7.0)).h(px(7.0)).rounded(px(999.0)).bg(dot_color)),
        )
        .child(div().font_family(theme.font_mono).w_full().min_w_0().truncate().text_size(px(18.0)).font_weight(FontWeight::SEMIBOLD).text_color(theme.text).child(figure.to_owned()))
        .child(div().w_full().min_w_0().text_size(px(11.5)).text_color(theme.text_muted).child(sub.to_owned()))
}

fn render_distribution_card(title: &str, items: &[DistributionItem], theme: &FluentTheme) -> Div {
    let mut rows = sunken_well(theme).w_full().min_w_0().flex().flex_col().gap(px(10.0));
    if items.is_empty() {
        rows = rows.child(div().text_size(px(12.0)).text_color(theme.text_muted).child("暂无分布记录。"));
    } else {
        for item in items {
            rows = rows.child(
                div().w_full().min_w_0().flex().items_center().justify_between().gap(px(10.0))
                    .child(div().flex_1().min_w_0().truncate().text_size(px(12.5)).text_color(theme.text).child(item.label.clone()))
                    .child(div().flex_shrink_0().child(slider_track(item.ratio, theme)))
                    .child(div().flex_shrink_0().font_family(theme.font_mono).min_w(px(40.0)).text_size(px(11.5)).text_color(theme.text_muted).child(format!("{:.0}%", item.ratio * 100.0))),
            );
        }
    }
    panel_surface(theme)
        .flex_1().min_w(px(260.0)).p(px(16.0)).flex().flex_col().gap(px(10.0))
        .child(div().text_size(px(13.5)).font_weight(FontWeight::SEMIBOLD).text_color(theme.text).child(title.to_owned()))
        .child(rows)
}
