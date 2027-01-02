//! 活跃里程碑与脱敏导出操作条模块（`milestone_export`）。
//!
//! 展示连续活跃天数、累计活跃天数、总上屏句数与 SQLite 零明文聚合状态，
//! 提供分享卡片入口、JSON/CSV 复制（1.8 秒绿勾反馈）与 4 秒二次确认清空统计。

use std::time::Duration;

use gpui::{
    ClipboardItem, Context, Div, FontWeight, InteractiveElement, ParentElement, Stateful,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder, px,
};
use otoha_fluent_widgets::{
    ButtonVariant, FluentTheme, IconName, apply_mono, button_with_icon, icon,
};

use crate::data::{StatsOverview, StudioAction, StudioActionExt};
use crate::shell::StudioAppShell;
use crate::views::dashboard::overlay::format_u64;
use crate::views::dashboard::state::{
    ExportFormat, open_share_modal, update_ui_state, with_ui_state,
};

/// 渲染「活跃里程碑与脱敏导出」卡片。
pub(super) fn render_milestone_export(
    overview: &StatsOverview,
    online: bool,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let (copied_fmt, confirming_reset) =
        with_ui_state(cx, |st| (st.copied_format, st.confirming_reset));
    let theme_mode = theme.mode;

    let metrics = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(14.0))
        .text_size(px(12.0))
        .child(milestone_stat("连续活跃", &format!("{}", overview.streak_days), "天", false, theme))
        .child(milestone_stat("累计活跃", &format!("{}", overview.active_days), "天", true, theme))
        .child(milestone_stat("累计上屏", &format_u64(overview.commits_total), "句", true, theme))
        .child(
            div()
                .pl(px(14.0))
                .border_l_1()
                .border_color(theme.border)
                .flex()
                .items_center()
                .gap(px(6.0))
                .text_size(px(11.0))
                .text_color(theme.text_secondary)
                .child(div().size(px(6.0)).rounded(px(999.0)).bg(theme.signal))
                .child("SQLite 零明文聚合（无汉字/拼音原文）"),
        );

    let share_btn = button_with_icon(
        "dash-ms-share",
        IconName::Sparkles,
        "分享卡片",
        ButtonVariant::Secondary,
        theme,
    )
    .h(px(28.0))
    .px(px(10.0))
    .text_size(px(12.0))
    .border_color(theme.primary.opacity(0.35))
    .bg(theme.primary_bg)
    .text_color(theme.primary)
    .when(online, |b| {
        b.on_click(cx.listener(move |_shell, _ev, _w, cx| {
            open_share_modal(theme_mode, cx);
            cx.notify();
        }))
    })
    .when(!online, |b| b.opacity(0.45));

    let json_btn = export_copy_button(
        "dash-ms-json",
        ExportFormat::Json,
        copied_fmt == Some(ExportFormat::Json),
        online,
        theme,
        cx,
    );
    let csv_btn = export_copy_button(
        "dash-ms-csv",
        ExportFormat::Csv,
        copied_fmt == Some(ExportFormat::Csv),
        online,
        theme,
        cx,
    );
    let reset_btn = render_reset_button(confirming_reset, online, theme, cx);

    div()
        .w_full()
        .px(px(12.0))
        .py(px(10.0))
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .child(metrics)
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(8.0))
                .child(share_btn)
                .child(json_btn)
                .child(csv_btn)
                .child(reset_btn),
        )
}

fn render_reset_button(
    confirming_reset: bool,
    online: bool,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Stateful<Div> {
    let variant = if confirming_reset { ButtonVariant::Danger } else { ButtonVariant::Secondary };
    let label = if confirming_reset { "再次点击确认清空" } else { "清空统计" };

    button_with_icon("dash-ms-reset", IconName::Trash, label, variant, theme)
        .h(px(28.0))
        .px(px(10.0))
        .text_size(px(12.0))
        .when(online, |b| {
            b.on_click(cx.listener(move |this, _ev, _w, cx| {
                let already = with_ui_state(cx, |st| st.confirming_reset);
                if already {
                    update_ui_state(cx, |st| {
                        st.confirming_reset = false;
                        st.reset_seq = st.reset_seq.wrapping_add(1);
                    });
                    this.controller().dispatch(StudioAction::ResetStats);
                    cx.notify();
                    return;
                }
                let seq = update_ui_state(cx, |st| {
                    st.confirming_reset = true;
                    st.reset_seq = st.reset_seq.wrapping_add(1);
                    st.reset_seq
                });
                cx.spawn(async move |shell, cx| {
                    cx.background_executor().timer(Duration::from_secs(4)).await;
                    let _ = shell.update(cx, |_s, cx| {
                        let cleared = update_ui_state(cx, |st| {
                            if st.reset_seq == seq && st.confirming_reset {
                                st.confirming_reset = false;
                                true
                            } else {
                                false
                            }
                        });
                        if cleared {
                            cx.notify();
                        }
                    });
                })
                .detach();
                cx.notify();
            }))
        })
        .when(!online, |b| b.opacity(0.45))
}

fn export_copy_button(
    id: &'static str,
    fmt: ExportFormat,
    copied: bool,
    online: bool,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Stateful<Div> {
    let (fmt_key, label) = match (fmt, copied) {
        (ExportFormat::Json, true) => ("json", "已复制 JSON"),
        (ExportFormat::Json, false) => ("json", "复制 JSON"),
        (ExportFormat::Csv, true) => ("csv", "已复制 CSV"),
        (ExportFormat::Csv, false) => ("csv", "复制 CSV"),
    };
    let ico = if copied {
        icon(IconName::Check, px(13.0), theme.signal)
    } else {
        icon(IconName::Copy, px(13.0), theme.text_secondary)
    };
    let (bg, border, hover_bg, hover_border, fg) = (
        theme.bg_panel,
        if copied { theme.signal.opacity(0.45) } else { theme.border },
        theme.bg_elevated,
        theme.border_strong,
        if copied { theme.signal } else { theme.text_secondary },
    );

    div()
        .id(id)
        .h(px(28.0))
        .px(px(10.0))
        .rounded(theme.radius.sm)
        .border_1()
        .border_color(border)
        .bg(bg)
        .shadow(theme.card_shadows())
        .flex()
        .items_center()
        .gap(px(6.0))
        .text_size(px(12.0))
        .font_weight(FontWeight::MEDIUM)
        .text_color(fg)
        .when(online, |d| {
            d.cursor_pointer()
                .hover(move |s| s.bg(hover_bg).border_color(hover_border))
                .on_click(cx.listener(move |this, _ev, _w, cx| {
                    this.controller().dispatch_ext(StudioActionExt::ExportStats {
                        format: fmt_key.to_owned(),
                    });
                    if let Some(txt) =
                        this.controller().with_state(|s| s.snapshot.last_export_content.clone())
                    {
                        cx.write_to_clipboard(ClipboardItem::new_string(txt));
                    }
                    let seq = update_ui_state(cx, |st| {
                        st.copied_format = Some(fmt);
                        st.copied_seq = st.copied_seq.wrapping_add(1);
                        st.copied_seq
                    });
                    cx.spawn(async move |shell, cx| {
                        cx.background_executor().timer(Duration::from_millis(1800)).await;
                        let _ = shell.update(cx, |_s, cx| {
                            let cleared = update_ui_state(cx, |st| {
                                if st.copied_seq == seq && st.copied_format == Some(fmt) {
                                    st.copied_format = None;
                                    true
                                } else {
                                    false
                                }
                            });
                            if cleared {
                                cx.notify();
                            }
                        });
                    })
                    .detach();
                    cx.notify();
                }))
        })
        .when(!online, |d| d.opacity(0.45))
        .child(ico)
        .child(label)
}

fn milestone_stat(label: &str, value: &str, unit: &str, divider: bool, theme: &FluentTheme) -> Div {
    div()
        .flex()
        .items_baseline()
        .gap(px(4.0))
        .when(divider, |d| d.pl(px(14.0)).border_l_1().border_color(theme.border))
        .child(div().text_size(px(11.0)).text_color(theme.text_muted).child(label.to_owned()))
        .child(
            apply_mono(div())
                .ml(px(4.0))
                .font_weight(FontWeight::BOLD)
                .text_color(theme.text)
                .child(value.to_owned()),
        )
        .child(div().text_size(px(11.0)).text_color(theme.text_muted).child(unit.to_owned()))
}
