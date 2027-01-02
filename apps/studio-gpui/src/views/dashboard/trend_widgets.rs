//! 每日输入字数与首选命中率/CPM 双轴趋势图模块（`daily_trend`）。
//!
//! 使用 `gpui::canvas` 原生绘制柱状图 + 折线 + 虚线辅助线 + 数据节点圆点，
//! 配合顶部 `segmented_control`（命中率 / CPM 叠层切换）与逐列悬停热区，
//! 在底栏静默呈现单日明细（日期、字数、首选率、CPM、推理延迟）。

use gpui::{
    Bounds, Context, Div, ElementId, FontWeight, InteractiveElement, ParentElement, PathBuilder,
    Pixels, SharedString, StatefulInteractiveElement, Styled, canvas, div, fill, point, px,
    relative, size,
};
use otoha_fluent_widgets::{FluentTheme, SegmentOption, apply_mono, segmented_control};

use crate::data::DailyPoint;
use crate::shell::StudioAppShell;
use crate::views::dashboard::overlay::format_u64;
use crate::views::dashboard::state::{DailyOverlay, update_ui_state};

/// 渲染「每日输入与命中趋势」卡片（含 `gpui::canvas` 双轴图与悬停明细）。
pub(super) fn render_daily_trend(
    daily: &[DailyPoint],
    overlay: DailyOverlay,
    hovered: Option<usize>,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let shell_entity = cx.entity().clone();
    let opts = [
        SegmentOption::new("top1", "命中率"),
        SegmentOption::new("cpm", "CPM"),
    ];
    let overlay_label = match overlay {
        DailyOverlay::Top1 => "首选命中率",
        DailyOverlay::Cpm => "速度 (字/分)",
    };

    let legend = div()
        .flex().items_center().gap(px(14.0)).text_size(px(11.5)).text_color(theme.text_muted)
        .child(div().flex().items_center().gap(px(6.0))
            .child(div().size(px(8.0)).rounded(px(999.0)).bg(theme.primary.opacity(0.65)))
            .child("上屏字数"))
        .child(div().flex().items_center().gap(px(6.0))
            .child(div().w(px(12.0)).h(px(2.0)).rounded(px(999.0)).bg(theme.signal))
            .child(overlay_label));

    let top_bar = div()
        .w_full().flex().flex_wrap().items_center().justify_between().gap(px(8.0))
        .child(legend)
        .child(segmented_control(
            "dash-daily-overlay",
            &opts,
            overlay.as_key(),
            theme,
            move |id: SharedString, _w, cx| {
                let next = DailyOverlay::from_key(id.as_ref());
                update_ui_state(cx, |st| st.daily_overlay = next);
                shell_entity.update(cx, |_s, cx| cx.notify());
            },
        ));

    if daily.is_empty() {
        return div().w_full().flex().flex_col().gap(px(12.0)).child(top_bar).child(
            div().w_full().h(px(168.0)).rounded(theme.radius.md)
                .border_1().border_dashed().border_color(theme.border)
                .flex().items_center().justify_center()
                .text_size(px(12.0)).text_color(theme.text_muted)
                .child("所选时间范围内暂无每日统计记录"),
        );
    }

    let max_chars = daily.iter().map(|d| d.chars).max().unwrap_or(10).max(10);
    let max_cpm = daily
        .iter()
        .map(|d| d.cpm)
        .fold(40.0_f64, f64::max)
        .max(40.0);

    let points: Vec<ChartPoint> = daily
        .iter()
        .map(|d| {
            let bar_ratio = (d.chars as f32 / max_chars as f32).clamp(0.015, 1.0);
            let line_ratio = match overlay {
                DailyOverlay::Top1 => (d.top1_hit_rate_pct as f32 / 100.0).clamp(0.0, 1.0),
                DailyOverlay::Cpm => (d.cpm as f32 / max_cpm as f32).clamp(0.0, 1.0),
            };
            ChartPoint { bar_ratio, line_ratio }
        })
        .collect();

    let count = points.len();
    let plot_canvas = build_daily_canvas(points, hovered, *theme);
    let mut hit_grid = div()
        .absolute()
        .inset_0()
        .grid()
        .grid_cols(count.min(u16::MAX as usize) as u16);

    for idx in 0..count {
        hit_grid = hit_grid.child(
            div()
                .id(ElementId::Name(format!("dash-daily-col-{idx}").into()))
                .h_full()
                .cursor_pointer()
                .on_hover(cx.listener(move |_shell, entered: &bool, _w, cx| {
                    update_ui_state(cx, |st| {
                        if *entered {
                            st.daily_hovered = Some(idx);
                        } else if st.daily_hovered == Some(idx) {
                            st.daily_hovered = None;
                        }
                    });
                    cx.notify();
                })),
        );
    }

    let left_y = apply_mono(div())
        .w(px(38.0))
        .flex_shrink_0()
        .flex()
        .flex_col()
        .justify_between()
        .items_end()
        .py(px(2.0))
        .text_size(px(10.0))
        .line_height(relative(1.0))
        .text_color(theme.text_muted)
        .child(format!("{max_chars}"))
        .child(format!("{}", max_chars / 2))
        .child("0");

    let right_y = apply_mono(div())
        .w(px(38.0))
        .flex_shrink_0()
        .flex()
        .flex_col()
        .justify_between()
        .items_start()
        .py(px(2.0))
        .text_size(px(10.0))
        .line_height(relative(1.0))
        .text_color(theme.text_muted)
        .child(match overlay {
            DailyOverlay::Top1 => "100%".to_owned(),
            DailyOverlay::Cpm => format!("{}", max_cpm.round() as u64),
        })
        .child(match overlay {
            DailyOverlay::Top1 => "50%".to_owned(),
            DailyOverlay::Cpm => format!("{}", (max_cpm / 2.0).round() as u64),
        })
        .child("0");

    let chart_row = div()
        .w_full()
        .h(px(160.0))
        .flex()
        .items_stretch()
        .gap(px(8.0))
        .child(left_y)
        .child(
            div()
                .relative()
                .flex_1()
                .min_w_0()
                .h_full()
                .border_b_1()
                .border_color(theme.border_subtle)
                .child(plot_canvas)
                .child(hit_grid),
        )
        .child(right_y);

    let step = count.div_ceil(7).max(1);
    let mut x_axis = apply_mono(div())
        .mx(px(46.0))
        .grid()
        .grid_cols(count.min(u16::MAX as usize) as u16)
        .text_size(px(10.5))
        .text_color(theme.text_muted);
    for (idx, pt) in daily.iter().enumerate() {
        let show = idx == 0 || idx + 1 == count || idx % step == 0;
        let short_day = if show {
            pt.day.get(5..).unwrap_or(pt.day.as_str()).to_owned()
        } else {
            String::new()
        };
        x_axis = x_axis.child(div().flex().justify_center().truncate().child(short_day));
    }

    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(top_bar)
        .child(chart_row)
        .child(x_axis)
        .child(render_daily_detail_footer(daily, hovered, theme))
}

#[derive(Clone, Copy)]
struct ChartPoint {
    bar_ratio: f32,
    line_ratio: f32,
}

fn build_daily_canvas(
    points: Vec<ChartPoint>,
    hovered: Option<usize>,
    theme: FluentTheme,
) -> impl gpui::IntoElement {
    canvas(
        move |_bounds, _window, _cx| (),
        move |bounds: Bounds<Pixels>, _state, window, _cx| {
            let w = f32::from(bounds.size.width);
            let h = f32::from(bounds.size.height);
            if w <= 2.0 || h <= 2.0 || points.is_empty() {
                return;
            }
            let ox = f32::from(bounds.origin.x);
            let oy = f32::from(bounds.origin.y);

            for frac in [0.333_f32, 0.666_f32] {
                let y = oy + h * frac;
                let mut guide = PathBuilder::stroke(px(1.0)).dash_array(&[px(3.0), px(3.0)]);
                guide.move_to(point(px(ox), px(y)));
                guide.line_to(point(px(ox + w), px(y)));
                if let Ok(path) = guide.build() {
                    window.paint_path(path, theme.border_subtle);
                }
            }

            let n = points.len() as f32;
            let step = w / n;
            let bar_w = (step * 0.48).min((w * 0.068).max(4.0)).max(2.0);
            let mut line_pts = Vec::with_capacity(points.len());

            for (idx, pt) in points.iter().enumerate() {
                let cx_pos = ox + step * (idx as f32 + 0.5);
                let bar_h = (h * pt.bar_ratio).max(2.0);
                let bar_bounds = Bounds {
                    origin: point(px(cx_pos - bar_w * 0.5), px(oy + h - bar_h)),
                    size: size(px(bar_w), px(bar_h)),
                };
                let bar_color = if hovered == Some(idx) {
                    theme.primary
                } else {
                    theme.primary.opacity(0.42)
                };
                window.paint_quad(fill(bar_bounds, bar_color));

                let ly = oy + h * (1.0 - pt.line_ratio);
                line_pts.push(point(px(cx_pos), px(ly)));
            }

            if line_pts.len() >= 2 {
                let mut line = PathBuilder::stroke(px(1.75));
                line.move_to(line_pts[0]);
                for p in &line_pts[1..] {
                    line.line_to(*p);
                }
                if let Ok(path) = line.build() {
                    window.paint_path(path, theme.signal);
                }
            }

            for (idx, p) in line_pts.iter().enumerate() {
                let r = if hovered == Some(idx) { 4.5 } else { 3.0 };
                let outer = Bounds {
                    origin: point(px(f32::from(p.x) - r - 1.0), px(f32::from(p.y) - r - 1.0)),
                    size: size(px((r + 1.0) * 2.0), px((r + 1.0) * 2.0)),
                };
                window.paint_quad(fill(outer, theme.bg_panel).corner_radii(px(99.0)));
                let dot = Bounds {
                    origin: point(px(f32::from(p.x) - r), px(f32::from(p.y) - r)),
                    size: size(px(r * 2.0), px(r * 2.0)),
                };
                window.paint_quad(fill(dot, theme.signal).corner_radii(px(99.0)));
            }
        },
    )
    .size_full()
}

fn render_daily_detail_footer(
    daily: &[DailyPoint],
    hovered: Option<usize>,
    theme: &FluentTheme,
) -> Div {
    let base = apply_mono(div())
        .h(px(18.0))
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(10.0))
        .text_size(px(11.0))
        .text_color(theme.text_muted);

    if let Some(pt) = hovered.and_then(|idx| daily.get(idx)) {
        base.child(
            div()
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.text)
                .child(pt.day.clone()),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(12.0))
                .child(format!("{} 字", format_u64(pt.chars)))
                .child(
                    div()
                        .text_color(theme.signal)
                        .child(format!("首选 {:.1}%", pt.top1_hit_rate_pct)),
                )
                .child(
                    div()
                        .text_color(theme.primary)
                        .child(format!("{:.1} 字/分", pt.cpm)),
                )
                .child(format!("{:.1} ms", pt.avg_latency_ms)),
        )
    } else {
        base.child(
            div()
                .text_color(theme.text_muted.opacity(0.75))
                .child("悬停柱体查看单日明细"),
        )
    }
}
