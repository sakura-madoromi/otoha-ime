//! 仪表板模块统一外壳容器（`WidgetShell`）。
//!
//! 对齐 `WidgetShell.vue`：
//! - 区分 9 项 `FLUSH_WIDGETS` 紧凑内边距（`px(8) pb(8)`）与 3 项标准内边距（`px(20) pb(16) pt(4)`）；
//! - 展示标题与动态副标题；
//! - 编辑态呈现虚线强调边框，提供上移/下移排序按钮、`{span}/12` 栏宽循环按钮与 `EyeOff` 隐藏按钮，
//!   并将变更即时持久化至 `studio_ui.json`。

use std::f32::consts::PI;

use gpui::{
    AnyElement, Context, Div, ElementId, FontWeight, InteractiveElement, ParentElement,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder, px, relative,
};
use otoha_fluent_widgets::{
    FluentTheme, IconName, apply_mono, icon, icon_rotated, panel_surface,
};

use crate::data::{
    cycle_widget_span, move_widget, normalize_layout, set_widget_enabled, widget_meta,
};
use crate::shell::StudioAppShell;

/// 采用紧凑内边距（`px(8) pb(8)`）的 9 个统计模块 ID。
pub(super) const FLUSH_WIDGETS: &[&str] = &[
    "speed_kpi",
    "efficiency_kpi",
    "neural_kpi",
    "source_breakdown",
    "margin_confidence",
    "latency_histogram",
    "model_compare",
    "scheme_compare",
    "milestone_export",
];

/// `WidgetShell` 渲染参数。
pub(super) struct WidgetShellProps<'a> {
    /// 模块唯一标识。
    pub(super) widget_id: &'a str,
    /// 模块中文标题。
    pub(super) title: &'a str,
    /// 可选动态副标题（编辑态自动隐藏以给工具按钮让位）。
    pub(super) subtitle: Option<String>,
    /// 当前占用 12 列网格列宽（`4` / `6` / `8` / `12`）。
    pub(super) span: u8,
    /// 是否支持切换栏宽（`allowed_spans.len() > 1`）。
    pub(super) can_resize: bool,
    /// 当前是否处于排序与宽窄编辑态。
    pub(super) edit_mode: bool,
    /// 在可见模块列表中的前一项 ID（用于上移调序）。
    pub(super) prev_visible_id: Option<String>,
    /// 在可见模块列表中的后一项 ID（用于下移调序）。
    pub(super) next_visible_id: Option<String>,
}

/// 渲染单个统计模块的 `WidgetShell` 卡片外壳。
pub(super) fn render_widget_shell(
    props: WidgetShellProps<'_>,
    content: AnyElement,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let flush = FLUSH_WIDGETS.contains(&props.widget_id);
    let mut header_left = div().min_w_0().flex_1().flex().items_center().gap(px(8.0));
    if props.edit_mode {
        header_left = header_left.child(icon(IconName::ArrowLeftRight, px(13.0), theme.primary));
    }
    header_left = header_left.child(
        div()
            .min_w_0()
            .truncate()
            .text_size(px(12.5))
            .font_weight(FontWeight::MEDIUM)
            .text_color(theme.text_secondary)
            .child(props.title.to_owned()),
    );

    let mut header_right = div().flex_shrink_0().flex().items_center().gap(px(6.0));
    if !props.edit_mode {
        if let Some(sub) = props.subtitle {
            header_right = header_right.child(
                apply_mono(div())
                    .text_size(px(11.5))
                    .text_color(theme.text_muted)
                    .whitespace_nowrap()
                    .child(sub),
            );
        }
    } else {
        header_right = attach_edit_controls(header_right, &props, theme, cx);
    }

    let header = div()
        .w_full()
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .px(px(20.0))
        .pt(px(14.0))
        .pb(px(8.0))
        .child(header_left)
        .child(header_right);

    let body = if flush {
        div().flex_1().min_w_0().px(px(8.0)).pb(px(8.0)).child(content)
    } else {
        div()
            .flex_1()
            .min_w_0()
            .px(px(20.0))
            .pt(px(4.0))
            .pb(px(16.0))
            .child(content)
    };

    let card = panel_surface(theme)
        .col_span(u16::from(props.span.clamp(1, 12)))
        .min_w_0()
        .flex()
        .flex_col()
        .overflow_hidden()
        .when(props.edit_mode, |d| {
            d.border_dashed().border_color(theme.primary.opacity(0.65))
        });

    card.child(header).child(body)
}

fn attach_edit_controls(
    mut row: Div,
    props: &WidgetShellProps<'_>,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let widget_id = props.widget_id.to_owned();
    let (bg, border, fg, hover_primary) =
        (theme.bg_sunken, theme.border_strong, theme.text_secondary, theme.primary);

    // 上移按钮（旋转 ChevronDown 180°）
    let can_up = props.prev_visible_id.is_some();
    let prev_id = props.prev_visible_id.clone();
    let id_up = widget_id.clone();
    row = row.child(
        div()
            .id(ElementId::Name(format!("dash-up-{widget_id}").into()))
            .size(px(22.0))
            .rounded(theme.radius.sm)
            .border_1()
            .border_color(border)
            .bg(bg)
            .flex()
            .items_center()
            .justify_center()
            .when(can_up, |d| {
                d.cursor_pointer()
                    .hover(move |s| s.border_color(hover_primary))
                    .on_click(cx.listener(move |this, _ev, _w, cx| {
                        if let Some(ref target) = prev_id {
                            let from = id_up.clone();
                            let to = target.clone();
                            this.controller().update_prefs(|p| {
                                p.dashboard_layout = normalize_layout(&p.dashboard_layout);
                                move_widget(&mut p.dashboard_layout, &from, &to);
                            });
                            cx.notify();
                        }
                    }))
            })
            .when(!can_up, |d| d.opacity(0.35))
            .child(icon_rotated(IconName::ChevronDown, px(12.0), fg, PI)),
    );

    // 下移按钮
    let can_down = props.next_visible_id.is_some();
    let next_id = props.next_visible_id.clone();
    let id_down = widget_id.clone();
    row = row.child(
        div()
            .id(ElementId::Name(format!("dash-down-{widget_id}").into()))
            .size(px(22.0))
            .rounded(theme.radius.sm)
            .border_1()
            .border_color(border)
            .bg(bg)
            .flex()
            .items_center()
            .justify_center()
            .when(can_down, |d| {
                d.cursor_pointer()
                    .hover(move |s| s.border_color(hover_primary))
                    .on_click(cx.listener(move |this, _ev, _w, cx| {
                        if let Some(ref target) = next_id {
                            let from = id_down.clone();
                            let to = target.clone();
                            this.controller().update_prefs(|p| {
                                p.dashboard_layout = normalize_layout(&p.dashboard_layout);
                                move_widget(&mut p.dashboard_layout, &from, &to);
                            });
                            cx.notify();
                        }
                    }))
            })
            .when(!can_down, |d| d.opacity(0.35))
            .child(icon(IconName::ChevronDown, px(12.0), fg)),
    );

    // `{span}/12` 栏宽循环按钮
    if props.can_resize {
        let id_span = widget_id.clone();
        row = row.child(
            apply_mono(div())
                .id(ElementId::Name(format!("dash-span-{widget_id}").into()))
                .h(px(22.0))
                .px(px(7.0))
                .rounded(theme.radius.sm)
                .border_1()
                .border_color(border)
                .bg(bg)
                .flex()
                .items_center()
                .gap(px(4.0))
                .cursor_pointer()
                .text_size(px(10.5))
                .line_height(relative(1.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(fg)
                .hover(move |s| s.border_color(hover_primary).text_color(hover_primary))
                .on_click(cx.listener(move |this, _ev, _w, cx| {
                    let target_id = id_span.clone();
                    this.controller().update_prefs(|p| {
                        p.dashboard_layout = normalize_layout(&p.dashboard_layout);
                        cycle_widget_span(&mut p.dashboard_layout, &target_id);
                    });
                    cx.notify();
                }))
                .child(icon(IconName::ArrowLeftRight, px(10.0), fg))
                .child(format!("{}/12", props.span)),
        );
    }

    // `EyeOff` 隐藏按钮
    let id_hide = widget_id.clone();
    let (err_color, muted) = (theme.error, theme.text_muted);
    row.child(
        div()
            .id(ElementId::Name(format!("dash-hide-{widget_id}").into()))
            .size(px(22.0))
            .rounded(theme.radius.sm)
            .border_1()
            .border_color(border)
            .bg(bg)
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(move |s| s.border_color(err_color))
            .on_click(cx.listener(move |this, _ev, _w, cx| {
                let target_id = id_hide.clone();
                if widget_meta(&target_id).is_some() {
                    this.controller().update_prefs(|p| {
                        p.dashboard_layout = normalize_layout(&p.dashboard_layout);
                        set_widget_enabled(&mut p.dashboard_layout, &target_id, false);
                    });
                    cx.notify();
                }
            }))
            .child(icon(IconName::EyeOff, px(12.0), muted)),
    )
}
