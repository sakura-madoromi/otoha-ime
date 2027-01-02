//! 仪表板模块自定义弹窗（`DashboardCustomizer`）。
//!
//! 使用 `modal_dialog_with_options`（`max_w(px(640.0))`），提供：
//! - 3 套一键预设布局（`精简 5 模块`、`效率 8 模块`、`神经全览 12 模块`）；
//! - 3 个功能分组下全部 12 项模块的独立启用开关（`toggle_switch`）与栏宽选择胶囊；
//! - 所有变更即时持久化至 `studio_ui.json`。

use gpui::{
    Context, Div, ElementId, FontWeight, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder, px, relative,
};
use otoha_fluent_widgets::{
    ButtonVariant, FluentTheme, IconName, ModalOptions, button, button_with_icon,
    modal_dialog_with_options, panel_interactive_card, toggle_switch,
};

use crate::data::{
    DashboardPresetId, WIDGET_CATALOG, WidgetLayoutItem, build_dashboard_preset,
    detect_dashboard_preset, normalize_layout, set_widget_enabled, set_widget_span,
};
use crate::shell::{StudioAppShell, lock_overlay_scroll};
use crate::views::dashboard::state::{update_ui_state, with_ui_state};

const CATEGORIES: [(&str, &str); 3] = [
    ("speed", "速度与手感效率"),
    ("neural", "神经网络引擎遥测"),
    ("compare", "横向对比与里程碑"),
];

const PRESETS: [(DashboardPresetId, &str, &str); 3] = [
    (DashboardPresetId::Minimal, "精简 5 模块", "核心速度、效率与趋势"),
    (DashboardPresetId::Efficiency, "效率 8 模块", "速度、句长、节律与双拼"),
    (DashboardPresetId::NeuralFull, "神经全览 12 模块", "全量引擎遥测与横评"),
];

/// 渲染统计模块自定义模态弹窗。
pub(super) fn render(
    layout: &[WidgetLayoutItem],
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let modal_seq = with_ui_state(cx, |st| st.customizer_seq);
    let active_preset = detect_dashboard_preset(layout);
    let shell_close = cx.entity().clone();

    let mut presets_grid = div().w_full().grid().grid_cols(3).gap(px(8.0));
    for (preset_id, title, subtitle) in PRESETS {
        let is_active = active_preset == Some(preset_id);
        presets_grid = presets_grid.child(
            panel_interactive_card(
                ElementId::Name(format!("dash-preset-{}", preset_id.as_key()).into()),
                theme,
            )
            .px(px(12.0))
            .py(px(9.0))
            .flex()
            .flex_col()
            .gap(px(2.0))
            .when(is_active, |d| {
                d.border_color(theme.primary).bg(theme.primary_bg)
            })
            .on_click(cx.listener(move |this, _ev, _w, cx| {
                this.controller().update_prefs(|p| {
                    p.dashboard_layout = build_dashboard_preset(preset_id);
                });
                cx.notify();
            }))
            .child(
                div()
                    .text_size(px(12.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(if is_active { theme.primary } else { theme.text })
                    .child(title),
            )
            .child(
                div()
                    .text_size(px(11.0))
                    .text_color(theme.text_muted)
                    .child(subtitle),
            ),
        );
    }

    let preset_section = div()
        .w_full()
        .pb(px(12.0))
        .border_b_1()
        .border_color(theme.border_subtle)
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(12.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text_secondary)
                        .child("快速预设布局"),
                )
                .child(
                    button_with_icon(
                        "dash-customizer-enable-all",
                        IconName::RotateCcw,
                        "全部开启",
                        ButtonVariant::Ghost,
                        theme,
                    )
                    .h(px(24.0))
                    .px(px(8.0))
                    .text_size(px(11.5))
                    .on_click(cx.listener(|this, _ev, _w, cx| {
                        this.controller().update_prefs(|p| {
                            p.dashboard_layout =
                                build_dashboard_preset(DashboardPresetId::NeuralFull);
                        });
                        cx.notify();
                    })),
                ),
        )
        .child(presets_grid);

    let mut groups_col = div()
        .id(ElementId::Name("dash-customizer-scroll".into()))
        .w_full()
        .max_h(px(400.0))
        .overflow_y_scroll()
        .pr(px(4.0))
        .flex()
        .flex_col()
        .gap(px(16.0));

    for (cat_key, cat_title) in CATEGORIES {
        let mut items_col = div().w_full().flex().flex_col().gap(px(6.0));
        for meta in WIDGET_CATALOG.iter().filter(|m| m.category == cat_key) {
            let item = layout.iter().find(|x| x.id == meta.id);
            let enabled = item.map(|x| x.enabled).unwrap_or(false);
            let cur_span = item.map(|x| x.span).unwrap_or(meta.default_span);

            let mut info_col = div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(3.0))
                .child(
                    div()
                        .text_size(px(12.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.text)
                        .child(meta.title),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(theme.text_muted)
                        .child(meta.description),
                );

            if enabled && meta.allowed_spans.len() > 1 {
                let mut span_row = div()
                    .mt(px(4.0))
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(div().text_size(px(11.0)).text_color(theme.text_muted).child("栏宽："));
                for &sp in meta.allowed_spans {
                    let selected = cur_span == sp;
                    let target_id = meta.id.to_owned();
                    let hover_fg = theme.text;
                    span_row = span_row.child(
                        div()
                            .id(ElementId::Name(format!("dash-cust-sp-{}-{sp}", meta.id).into()))
                            .px(px(8.0))
                            .py(px(2.0))
                            .rounded(theme.radius.sm)
                            .border_1()
                            .text_size(px(10.5))
                            .line_height(relative(1.1))
                            .font_weight(FontWeight::MEDIUM)
                            .cursor_pointer()
                            .when(selected, |d| {
                                d.border_color(theme.primary.opacity(0.45))
                                    .bg(theme.primary_bg)
                                    .text_color(theme.primary)
                            })
                            .when(!selected, |d| {
                                d.border_color(theme.border)
                                    .bg(theme.bg_panel)
                                    .text_color(theme.text_muted)
                                    .hover(move |s| s.text_color(hover_fg))
                            })
                            .on_click(cx.listener(move |this, _ev, _w, cx| {
                                let id = target_id.clone();
                                this.controller().update_prefs(|p| {
                                    p.dashboard_layout = normalize_layout(&p.dashboard_layout);
                                    set_widget_span(&mut p.dashboard_layout, &id, sp);
                                });
                                cx.notify();
                            }))
                            .child(span_label(sp)),
                    );
                }
                info_col = info_col.child(span_row);
            }

            let toggle_id = meta.id.to_owned();
            let sw = toggle_switch(
                ElementId::Name(format!("dash-cust-tog-{}", meta.id).into()),
                enabled,
                false,
                theme,
            )
            .on_click(cx.listener(move |this, _ev, _w, cx| {
                let id = toggle_id.clone();
                this.controller().update_prefs(|p| {
                    p.dashboard_layout = normalize_layout(&p.dashboard_layout);
                    set_widget_enabled(&mut p.dashboard_layout, &id, !enabled);
                });
                cx.notify();
            }));

            items_col = items_col.child(
                div()
                    .w_full()
                    .px(px(12.0))
                    .py(px(10.0))
                    .rounded(theme.radius.md)
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.bg_sunken.opacity(0.55))
                    .flex()
                    .items_start()
                    .justify_between()
                    .gap(px(12.0))
                    .child(info_col)
                    .child(sw),
            );
        }

        groups_col = groups_col.child(
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .text_size(px(12.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text_secondary)
                        .child(cat_title),
                )
                .child(items_col),
        );
    }

    let body = div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(14.0))
        .child(preset_section)
        .child(groups_col)
        .into_any_element();

    let footer = button("dash-customizer-done", "完成", ButtonVariant::Primary, theme)
        .on_click(cx.listener(|_shell, _ev, _w, cx| {
            update_ui_state(cx, |st| st.customizer_open = false);
            cx.notify();
        }))
        .into_any_element();

    lock_overlay_scroll(modal_dialog_with_options(
        "dash-customizer-modal",
        "自定义统计模块（共 12 项）",
        Some("按分组独立开关卡片、调节 12 列网格栏宽或一键应用预设布局".into()),
        body,
        Some(footer),
        ModalOptions::default()
            .with_max_w(px(640.0))
            .with_close_button(true)
            .with_transition(false, modal_seq),
        theme,
        move |_w, cx| {
            update_ui_state(cx, |st| st.customizer_open = false);
            shell_close.update(cx, |_s, cx| cx.notify());
        },
    ))
}

fn span_label(span: u8) -> &'static str {
    match span {
        4 => "1/3",
        6 => "1/2",
        8 => "2/3",
        _ => "全宽",
    }
}
