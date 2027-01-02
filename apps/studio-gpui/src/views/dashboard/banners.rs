//! 统计仪表板双条件提示条与三类空态卡片（离线、加载中、全部隐藏）。

use gpui::{
    Context, Div, FontWeight, ParentElement, StatefulInteractiveElement, Styled, div, px,
};
use otoha_fluent_widgets::{
    ButtonVariant, FluentTheme, IconName, button, button_with_icon, icon, panel_surface,
};

use crate::data::{
    DashboardPresetId, ExtendedConfigPatch, StudioActionExt, build_dashboard_preset,
};
use crate::shell::StudioAppShell;
use crate::views::dashboard::state::update_ui_state;

/// 渲染 `online && !stats_enabled` 琥珀色恢复统计提示条。
pub(super) fn render_stats_paused_banner(
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    div()
        .w_full()
        .rounded(px(10.0))
        .border_1()
        .border_color(theme.warning.opacity(0.35))
        .bg(theme.warning_bg)
        .px(px(16.0))
        .py(px(10.0))
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(icon(IconName::AlertTriangle, px(14.0), theme.warning))
                .child(
                    div()
                        .text_size(px(12.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.warning)
                        .child("本地零明文统计已暂停"),
                ),
        )
        .child(
            button("dash-resume-stats", "恢复统计", ButtonVariant::Secondary, theme)
                .h(px(28.0))
                .px(px(10.0))
                .text_size(px(12.0))
                .text_color(theme.warning)
                .on_click(cx.listener(|this, _ev, _w, cx| {
                    this.controller().dispatch_ext(StudioActionExt::PatchConfig(
                        ExtendedConfigPatch::StatsEnabled(true),
                    ));
                    cx.notify();
                })),
        )
}

/// 渲染编辑态主色提示条与「恢复精简默认」按钮。
pub(super) fn render_edit_mode_banner(
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    div()
        .w_full()
        .rounded(px(10.0))
        .border_1()
        .border_color(theme.primary.opacity(0.30))
        .bg(theme.primary_bg)
        .px(px(16.0))
        .py(px(10.0))
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .child(
            div()
                .text_size(px(12.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.primary)
                .child("卡片右上角可上下调序、切换宽窄或隐藏模块"),
        )
        .child(
            button_with_icon(
                "dash-reset-minimal",
                IconName::RotateCcw,
                "恢复精简默认",
                ButtonVariant::Secondary,
                theme,
            )
            .h(px(28.0))
            .px(px(10.0))
            .text_size(px(12.0))
            .text_color(theme.primary)
            .on_click(cx.listener(|this, _ev, _w, cx| {
                this.controller().update_prefs(|p| {
                    p.dashboard_layout = build_dashboard_preset(DashboardPresetId::Minimal);
                });
                cx.notify();
            })),
        )
}

/// 渲染守护进程离线空态卡片。
pub(super) fn render_offline_state(theme: &FluentTheme) -> Div {
    panel_surface(theme)
        .w_full()
        .px(px(16.0))
        .py(px(48.0))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(6.0))
        .child(
            div()
                .text_size(px(14.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.error)
                .child("本地推理服务未运行"),
        )
        .child(
            div()
                .text_size(px(12.0))
                .text_color(theme.text_muted)
                .child("可点击右上角「拉起」按钮，或前往「系统诊断」排查"),
        )
}

/// 渲染统计报表加载中空态卡片。
pub(super) fn render_loading_state(theme: &FluentTheme) -> Div {
    panel_surface(theme)
        .w_full()
        .px(px(16.0))
        .py(px(48.0))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(12.0))
        .text_color(theme.text_muted)
        .child("正在加载本地统计数据…")
}

/// 渲染全部模块已隐藏时的引导空态卡片。
pub(super) fn render_all_hidden_state(
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    panel_surface(theme)
        .w_full()
        .px(px(16.0))
        .py(px(48.0))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(12.0))
        .child(
            div()
                .text_size(px(14.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.text_secondary)
                .child("当前未启用任何统计卡片"),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    button("dash-empty-pick", "选择模块", ButtonVariant::Primary, theme)
                        .h(px(30.0))
                        .text_size(px(12.0))
                        .on_click(cx.listener(|_s, _ev, _w, cx| {
                            update_ui_state(cx, |st| {
                                st.customizer_open = true;
                                st.customizer_seq = st.customizer_seq.wrapping_add(1);
                            });
                            cx.notify();
                        })),
                )
                .child(
                    button(
                        "dash-empty-minimal",
                        "恢复精简 5 模块",
                        ButtonVariant::Secondary,
                        theme,
                    )
                    .h(px(30.0))
                    .text_size(px(12.0))
                    .on_click(cx.listener(|this, _ev, _w, cx| {
                        this.controller().update_prefs(|p| {
                            p.dashboard_layout =
                                build_dashboard_preset(DashboardPresetId::Minimal);
                        });
                        cx.notify();
                    })),
                ),
        )
}
