//! 可自定义模块化统计仪表板视图（`DashboardView`）。
//!
//! 1:1 对齐旧版 `DashboardView.vue`：
//! - 顶栏：4 档时间窗分段（`today`/`7d`/`30d`/`all`，离线禁用）+「分享」+「自定义」+ 排序编辑切换 + 刷新；
//! - 双条件提示条：`online && !stats_enabled` 琥珀恢复条 + `edit_mode` 主色恢复精简默认条；
//! - 4 类视图状态：离线空态、加载态、全部卡片隐藏空态、12 列可定制网格（全部 12 统计模块）；
//! - 全视口模态弹窗：`DashboardCustomizer` 与纯 Rust 2× PNG `ShareCardModal`。

mod banners;
mod compare_widgets;
mod customizer_modal;
mod distribution_widgets;
mod histogram_widgets;
mod kpi_widgets;
mod milestone_widget;
mod overlay;
mod share_card_actions;
mod share_card_controls;
mod share_card_modal;
mod state;
mod trend_widgets;
mod widget_shell;

use gpui::{
    Context, Div, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled,
    div, prelude::FluentBuilder, px,
};
use otoha_fluent_widgets::{
    ButtonVariant, FluentTheme, IconName, SegmentOption, button_with_icon, icon_button,
    page_header, segmented_control_disabled,
};

use crate::data::{
    StatsRange, StatsReport, StudioAction, WidgetLayoutItem, normalize_layout, widget_meta,
};
use crate::shell::StudioAppShell;
use banners::{
    render_all_hidden_state, render_edit_mode_banner, render_loading_state, render_offline_state,
    render_stats_paused_banner,
};
use overlay::{subtitle_for, viewport_overlay};
use state::{open_share_modal, update_ui_state, with_ui_state};
use widget_shell::{WidgetShellProps, render_widget_shell};

/// 渲染完整 12 模块可自定义统计仪表板视图。
pub fn render(shell: &StudioAppShell, theme: &FluentTheme, cx: &mut Context<StudioAppShell>) -> Div {
    let (online, stats_enabled, runtime_version, stats, layout) =
        shell.controller().with_state(|s| {
            (
                s.snapshot.runtime_online,
                s.snapshot.config.extended.stats_enabled,
                s.snapshot.runtime_version.clone(),
                s.snapshot.stats.clone(),
                normalize_layout(&s.prefs.dashboard_layout),
            )
        });

    let (edit_mode, customizer_open, share_open, daily_overlay, daily_hovered) =
        with_ui_state(cx, |st| {
            (
                st.edit_mode,
                st.customizer_open,
                st.share_open,
                st.daily_overlay,
                st.daily_hovered,
            )
        });

    let report_loaded = !stats.report.range.trim().is_empty();
    let header_actions = render_header_actions(
        online,
        report_loaded,
        edit_mode,
        stats.range,
        theme,
        cx,
    );

    let mut page = div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(18.0))
        .child(page_header(
            "统计概览",
            Some("纯本地脱敏统计，绝不记录输入的汉字或拼音内容".into()),
            None,
            Some(header_actions.into_any_element()),
            theme,
        ));

    if online && !stats_enabled {
        page = page.child(render_stats_paused_banner(theme, cx));
    }
    if edit_mode {
        page = page.child(render_edit_mode_banner(theme, cx));
    }

    let visible: Vec<WidgetLayoutItem> = layout.iter().filter(|w| w.enabled).cloned().collect();

    if !online {
        page = page.child(render_offline_state(theme));
    } else if !report_loaded {
        page = page.child(render_loading_state(theme));
    } else if visible.is_empty() {
        page = page.child(render_all_hidden_state(theme, cx));
    } else {
        page = page.child(render_widgets_grid(
            &visible,
            &stats.report,
            online,
            edit_mode,
            daily_overlay,
            daily_hovered,
            theme,
            cx,
        ));
    }

    if customizer_open {
        page = page.child(viewport_overlay(customizer_modal::render(&layout, theme, cx)));
    } else if share_open && report_loaded {
        page = page.child(viewport_overlay(share_card_modal::render(
            &stats.report,
            stats.range,
            &runtime_version,
            theme,
            cx,
        )));
    }

    page
}

fn render_header_actions(
    online: bool,
    report_loaded: bool,
    edit_mode: bool,
    range: StatsRange,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let range_opts = [
        SegmentOption::new("today", "今日"),
        SegmentOption::new("7d", "7 天"),
        SegmentOption::new("30d", "30 天"),
        SegmentOption::new("all", "全部"),
    ];
    let shell_range = cx.entity().clone();
    let theme_mode = theme.mode;
    let can_share = online && report_loaded;

    let share_btn = button_with_icon(
        "dash-share-btn",
        IconName::Sparkles,
        "分享",
        ButtonVariant::Secondary,
        theme,
    )
    .h(px(30.0))
    .px(px(10.0))
    .text_size(px(12.0))
    .when(can_share, |b| {
        b.on_click(cx.listener(move |_shell, _ev, _w, cx| {
            open_share_modal(theme_mode, cx);
            cx.notify();
        }))
    })
    .when(!can_share, |b| b.opacity(0.45));

    let customizer_btn = button_with_icon(
        "dash-customizer-btn",
        IconName::Sliders,
        "自定义",
        ButtonVariant::Secondary,
        theme,
    )
    .h(px(30.0))
    .px(px(10.0))
    .text_size(px(12.0))
    .on_click(cx.listener(|_shell, _ev, _w, cx| {
        update_ui_state(cx, |st| {
            st.customizer_open = true;
            st.customizer_seq = st.customizer_seq.wrapping_add(1);
        });
        cx.notify();
    }));

    let edit_btn = icon_button(
        "dash-edit-toggle",
        if edit_mode { IconName::Check } else { IconName::ArrowLeftRight },
        if edit_mode { ButtonVariant::Primary } else { ButtonVariant::Secondary },
        theme,
    )
    .size(px(30.0))
    .on_click(cx.listener(|_shell, _ev, _w, cx| {
        update_ui_state(cx, |st| st.edit_mode = !st.edit_mode);
        cx.notify();
    }));

    let refresh_btn = icon_button(
        "dash-refresh-btn",
        IconName::RefreshCw,
        ButtonVariant::Secondary,
        theme,
    )
    .size(px(30.0))
    .when(online, |b| {
        b.on_click(cx.listener(|this, _ev, _w, cx| {
            this.controller().dispatch(StudioAction::Refresh);
            cx.notify();
        }))
    })
    .when(!online, |b| b.opacity(0.45));

    div()
        .min_w_0()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_end()
        .gap(px(8.0))
        .child(segmented_control_disabled(
            "dash-range",
            &range_opts,
            range.as_key(),
            !online,
            theme,
            move |id: SharedString, _w, cx| {
                if let Some(next) = StatsRange::from_key(id.as_ref()) {
                    shell_range.update(cx, |shell, cx| {
                        shell.controller().dispatch(StudioAction::SetStatsRange(next));
                        cx.notify();
                    });
                }
            },
        ))
        .child(share_btn)
        .child(customizer_btn)
        .child(edit_btn)
        .child(refresh_btn)
}

#[allow(clippy::too_many_arguments)]
fn render_widgets_grid(
    visible: &[WidgetLayoutItem],
    report: &StatsReport,
    online: bool,
    edit_mode: bool,
    daily_overlay: state::DailyOverlay,
    daily_hovered: Option<usize>,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let mut grid = div().w_full().min_w_0().grid().grid_cols(12).gap(px(14.0));

    for (idx, item) in visible.iter().enumerate() {
        let Some(meta) = widget_meta(&item.id) else {
            continue;
        };
        let prev_visible_id = idx.checked_sub(1).and_then(|i| visible.get(i)).map(|w| w.id.clone());
        let next_visible_id = visible.get(idx + 1).map(|w| w.id.clone());

        let body = match item.id.as_str() {
            "speed_kpi" => kpi_widgets::render_speed_kpi(&report.overview, theme),
            "efficiency_kpi" => kpi_widgets::render_efficiency_kpi(&report.overview, theme),
            "neural_kpi" => kpi_widgets::render_neural_kpi(&report.overview, theme),
            "daily_trend" => trend_widgets::render_daily_trend(
                &report.daily,
                daily_overlay,
                daily_hovered,
                theme,
                cx,
            ),
            "source_breakdown" => {
                distribution_widgets::render_source_breakdown(&report.sources, theme)
            }
            "margin_confidence" => histogram_widgets::render_margin_confidence(
                &report.overview,
                &report.margin_histogram,
                theme,
            ),
            "latency_histogram" => histogram_widgets::render_latency_histogram(
                &report.overview,
                &report.latency_histogram,
                theme,
            ),
            "sentence_length" => {
                distribution_widgets::render_sentence_length(&report.length_histogram, theme)
            }
            "hourly_heatmap" => {
                distribution_widgets::render_hourly_heatmap(&report.hourly, theme)
            }
            "model_compare" => compare_widgets::render_model_compare(&report.models, theme),
            "scheme_compare" => compare_widgets::render_scheme_compare(&report.schemes, theme),
            "milestone_export" => {
                milestone_widget::render_milestone_export(&report.overview, online, theme, cx)
            }
            _ => continue,
        };

        grid = grid.child(render_widget_shell(
            WidgetShellProps {
                widget_id: &item.id,
                title: meta.title,
                subtitle: subtitle_for(&item.id, report),
                span: item.span,
                can_resize: meta.allowed_spans.len() > 1,
                edit_mode,
                prev_visible_id,
                next_visible_id,
            },
            body.into_any_element(),
            theme,
            cx,
        ));
    }

    grid
}
