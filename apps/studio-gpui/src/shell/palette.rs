//! `Ctrl+K` 顶锚定快速命令面板视图渲染（`CommandPalette`）。
//!
//! 搭配 `command_palette_overlay`（`pt(84px)` 顶锚定、`max_w(560px)`）与 `OverlayTransition`，
//! 支持键盘高亮追踪、鼠标悬停同步与选中行左侧 `3px × 16px` 主色竖条。

use gpui::{
    Context, Div, ElementId, FontWeight, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder, px, relative,
};
use otoha_fluent_widgets::{FluentTheme, IconName, command_palette_overlay, icon, mono_text};

use super::palette_commands::{execute_entry, filtered_entries};
use crate::shell::{StudioAppShell, lock_overlay_scroll};

/// 渲染 `Ctrl+K` 顶锚定快速命令面板。
pub(super) fn render(
    shell: &StudioAppShell,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let entries = filtered_entries(shell, cx);
    let active_idx =
        if entries.is_empty() { 0 } else { shell.palette_active_idx().min(entries.len() - 1) };
    let closing = shell.palette_transition().is_closing();
    let generation = shell.palette_transition().generation();

    let search_header = div()
        .w_full()
        .px(px(14.0))
        .py(px(10.0))
        .border_b_1()
        .border_color(theme.border_subtle)
        .flex()
        .items_center()
        .gap(px(10.0))
        .child(icon(IconName::Search, px(15.0), theme.primary))
        .child(div().flex_1().min_w_0().child(shell.command_palette_input().clone()))
        .child(
            mono_text(theme)
                .px(px(6.0))
                .py(px(2.0))
                .rounded(theme.radius.xs)
                .bg(theme.bg_sunken)
                .border_1()
                .border_color(theme.border)
                .text_size(px(10.0))
                .line_height(relative(1.0))
                .text_color(theme.text_muted)
                .child("ESC"),
        );

    let mut list = div()
        .id(ElementId::Name("cmd-palette-list".into()))
        .w_full()
        .max_h(px(340.0))
        .overflow_y_scroll()
        .p(px(6.0))
        .flex()
        .flex_col()
        .gap(px(2.0));

    if entries.is_empty() {
        list = list.child(
            div()
                .py(px(24.0))
                .flex()
                .justify_center()
                .text_size(px(12.5))
                .text_color(theme.text_muted)
                .child("未匹配到命令"),
        );
    } else {
        let hover_bg = theme.hover_tint;
        for (idx, entry) in entries.into_iter().enumerate() {
            let is_sel = idx == active_idx;
            let act = entry.action;
            list = list.child(
                div()
                    .id(ElementId::Name(format!("cmd-item-{}", entry.id).into()))
                    .relative()
                    .w_full()
                    .min_w_0()
                    .px(px(12.0))
                    .py(px(8.0))
                    .rounded(theme.radius.md)
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(10.0))
                    .cursor_pointer()
                    .when(is_sel, |d| d.bg(theme.primary_bg).text_color(theme.text))
                    .when(!is_sel, |d| d.text_color(theme.text_secondary).hover(move |s| s.bg(hover_bg)))
                    .on_hover(cx.listener(move |this, hovered: &bool, _w, cx| {
                        if *hovered {
                            this.set_palette_active_idx(idx, cx);
                        }
                    }))
                    .on_click(cx.listener(move |this, _ev, _w, cx| {
                        execute_entry(act.clone(), this, cx);
                    }))
                    .when(is_sel, |d| {
                        d.child(
                            div()
                                .absolute()
                                .left(px(2.0))
                                .top(px(9.0))
                                .w(px(3.0))
                                .h(px(16.0))
                                .rounded(px(2.0))
                                .bg(theme.primary),
                        )
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .w(px(44.0))
                                    .flex_shrink_0()
                                    .px(px(5.0))
                                    .py(px(2.0))
                                    .rounded(theme.radius.xs)
                                    .bg(theme.bg_sunken)
                                    .flex()
                                    .justify_center()
                                    .text_size(px(10.0))
                                    .line_height(relative(1.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(theme.text_muted)
                                    .child(entry.group),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(entry.label),
                            )
                            .when(entry.active, |d| {
                                d.child(
                                    div()
                                        .flex_shrink_0()
                                        .w(px(6.0))
                                        .h(px(6.0))
                                        .rounded(px(999.0))
                                        .bg(theme.signal),
                                )
                            }),
                    )
                    .child(
                        mono_text(theme)
                            .flex_shrink_0()
                            .text_size(px(11.0))
                            .text_color(theme.text_muted)
                            .child(entry.hint),
                    ),
            );
        }
    }

    let footer = div()
        .w_full()
        .px(px(14.0))
        .py(px(8.0))
        .border_t_1()
        .border_color(theme.border_subtle)
        .bg(theme.bg_sunken)
        .flex()
        .items_center()
        .justify_between()
        .text_size(px(11.0))
        .text_color(theme.text_muted)
        .child("↑ ↓ 选择 · Enter 执行 · Esc 关闭")
        .child(mono_text(theme).child("Ctrl+K"));

    let body = div()
        .w_full()
        .flex()
        .flex_col()
        .child(search_header)
        .child(list)
        .child(footer)
        .into_any_element();

    let entity = cx.entity().clone();
    lock_overlay_scroll(command_palette_overlay(
        "otoha-command-palette",
        px(560.0),
        body,
        closing,
        generation,
        theme,
        move |_w, cx| {
            entity.update(cx, |s, cx| s.close_command_palette(cx));
        },
    ))
}
