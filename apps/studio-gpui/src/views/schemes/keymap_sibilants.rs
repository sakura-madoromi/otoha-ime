//! 自定义双拼编辑器的 26 字母翘舌声母选择器与 32 标准韵母 / 27 键位矩阵。

use gpui::{
    Context, Div, ElementId, FontWeight, InteractiveElement, ParentElement,
    StatefulInteractiveElement, Styled, div, px,
};
use otoha_fluent_widgets::{BadgeTone, FluentTheme, mono_text, status_badge, sunken_well};

use super::keymap_modal::{ALL_KEYS, KeymapModalState, LETTER_KEYS, STANDARD_FINALS};
use crate::data::CustomKeymapSummary;
use crate::shell::StudioAppShell;

/// 渲染 `zh / ch / sh` 三声母选项卡与全部 26 字母 `A–Z` 选键网格。
pub(super) fn render_sibilant_picker(
    draft: &CustomKeymapSummary,
    active_sib: u8,
    sibilant_collision: bool,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let sib_tabs = div()
        .w_full()
        .min_w_0()
        .grid()
        .grid_cols(3)
        .gap(px(8.0))
        .children(
            [
                (0u8, "zh", draft.zh_key.as_str()),
                (1u8, "ch", draft.ch_key.as_str()),
                (2u8, "sh", draft.sh_key.as_str()),
            ]
            .into_iter()
            .map(|(idx, lbl, key)| {
                let is_sel = active_sib == idx;
                div()
                    .id(ElementId::Name(format!("km-sib-tab-{lbl}").into()))
                    .px(px(10.0))
                    .py(px(7.0))
                    .rounded(theme.radius.sm)
                    .border_1()
                    .border_color(if sibilant_collision {
                        theme.error
                    } else if is_sel {
                        theme.primary
                    } else {
                        theme.border
                    })
                    .bg(if is_sel { theme.primary_bg } else { theme.bg_panel })
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .justify_between()
                    .on_click(cx.listener(move |_this, _ev, _w, cx| {
                        cx.default_global::<KeymapModalState>().active_sibilant = idx;
                        cx.notify();
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .text_size(px(12.0))
                            .child(div().text_color(theme.text_muted).child("声母"))
                            .child(
                                mono_text(theme)
                                    .text_size(px(12.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.signal)
                                    .child(lbl),
                            ),
                    )
                    .child(status_badge(
                        key.to_ascii_uppercase(),
                        if sibilant_collision { BadgeTone::Error } else { BadgeTone::Primary },
                        false,
                        theme,
                    ))
            }),
        );

    let current_sib_key = match active_sib {
        0 => draft.zh_key.as_str(),
        1 => draft.ch_key.as_str(),
        _ => draft.sh_key.as_str(),
    };
    let sib_alpha_grid = div().w_full().min_w_0().flex().flex_wrap().gap(px(4.0)).children(
        LETTER_KEYS.iter().map(|&ch| {
            let active = current_sib_key.eq_ignore_ascii_case(ch);
            let used_by_other = !active
                && ((active_sib != 0 && draft.zh_key.eq_ignore_ascii_case(ch))
                    || (active_sib != 1 && draft.ch_key.eq_ignore_ascii_case(ch))
                    || (active_sib != 2 && draft.sh_key.eq_ignore_ascii_case(ch)));
            mono_text(theme)
                .id(ElementId::Name(format!("km-sib-alpha-{ch}").into()))
                .w(px(25.0))
                .h(px(24.0))
                .rounded(theme.radius.xs)
                .border_1()
                .border_color(if active {
                    theme.primary
                } else if used_by_other {
                    theme.signal.opacity(0.5)
                } else {
                    theme.border
                })
                .bg(if active {
                    theme.primary
                } else if used_by_other {
                    theme.signal_bg
                } else {
                    theme.bg_panel
                })
                .text_size(px(11.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(if active {
                    theme.text_on_color
                } else if used_by_other {
                    theme.signal
                } else {
                    theme.text_secondary
                })
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .on_click(cx.listener(move |this, _ev, _w, cx| {
                    this.mutate_custom_keymap_draft(
                        |d| match active_sib {
                            0 => d.zh_key = ch.to_owned(),
                            1 => d.ch_key = ch.to_owned(),
                            _ => d.sh_key = ch.to_owned(),
                        },
                        cx,
                    );
                }))
                .child(ch.to_ascii_uppercase())
        }),
    );

    sunken_well(theme)
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(
            div()
                .text_size(px(11.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.text_secondary)
                .child("zh / ch / sh 翘舌声母键（点选上方声母后从 A–Z 任意键指定）"),
        )
        .child(sib_tabs)
        .child(sib_alpha_grid)
}

/// 渲染 32 标准韵母与 27 物理键位可视化分配凹槽。
pub(super) fn render_finals_matrix(
    draft: &CustomKeymapSummary,
    selected_final: &str,
    configured_count: usize,
    missing_empty: bool,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let mut final_chips = div().w_full().min_w_0().flex().flex_wrap().gap(px(5.0));
    for &fin in STANDARD_FINALS {
        let keys_text = draft
            .finals
            .get(fin)
            .map(|v| v.join("/").to_ascii_uppercase())
            .unwrap_or_default();
        let is_missing = keys_text.is_empty();
        let is_sel = fin == selected_final;
        let fin_owned = fin.to_owned();
        final_chips = final_chips.child(
            div()
                .id(ElementId::Name(format!("km-fin-{fin}").into()))
                .h(px(26.0))
                .px(px(7.0))
                .rounded(theme.radius.xs)
                .border_1()
                .border_color(if is_sel {
                    theme.primary
                } else if is_missing {
                    theme.warning
                } else {
                    theme.border
                })
                .bg(if is_sel {
                    theme.primary_bg
                } else if is_missing {
                    theme.warning_bg
                } else {
                    theme.bg_panel
                })
                .flex()
                .items_center()
                .gap(px(4.0))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _ev, _w, cx| {
                    this.set_selected_keymap_final(fin_owned.clone(), cx);
                }))
                .child(mono_text(theme).text_size(px(11.0)).font_weight(FontWeight::MEDIUM).text_color(theme.text).child(fin))
                .child(mono_text(theme).text_size(px(10.0)).text_color(if is_missing { theme.warning } else { theme.primary }).child(if is_missing { "?".to_owned() } else { keys_text })),
        );
    }

    let active_keys = draft.finals.get(selected_final).cloned().unwrap_or_default();
    let mut key_picker = div().w_full().min_w_0().flex().flex_wrap().gap(px(4.0));
    for &k in ALL_KEYS {
        let mapped = active_keys.iter().any(|x| x == k);
        let fin_target = selected_final.to_owned();
        let key_str = k.to_owned();
        key_picker = key_picker.child(
            mono_text(theme)
                .id(ElementId::Name(format!("km-key-{k}").into()))
                .w(px(26.0))
                .h(px(26.0))
                .rounded(theme.radius.xs)
                .border_1()
                .border_color(if mapped { theme.primary } else { theme.border })
                .bg(if mapped { theme.primary } else { theme.bg_panel })
                .text_size(px(11.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(if mapped { theme.text_on_color } else { theme.text })
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .on_click(cx.listener(move |this, _ev, _w, cx| {
                    this.mutate_custom_keymap_draft(
                        |d| {
                            let list = d.finals.entry(fin_target.clone()).or_default();
                            if let Some(pos) = list.iter().position(|x| x == &key_str) {
                                list.remove(pos);
                            } else {
                                list.push(key_str.clone());
                            }
                        },
                        cx,
                    );
                }))
                .child(k.to_ascii_uppercase()),
        );
    }

    sunken_well(theme)
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(
            div()
                .w_full()
                .min_w_0()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(6.0))
                .child(
                    div()
                        .text_size(px(11.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.text_secondary)
                        .child(format!("点选韵母分配按键（当前：{selected_final} · 已配置 {configured_count} 项）")),
                )
                .child(status_badge(
                    if missing_empty {
                        "32 标准韵母已完整映射".to_owned()
                    } else {
                        format!("已配置 {configured_count} 项")
                    },
                    if missing_empty { BadgeTone::Signal } else { BadgeTone::Info },
                    true,
                    theme,
                )),
        )
        .child(final_chips)
        .child(key_picker)
}
