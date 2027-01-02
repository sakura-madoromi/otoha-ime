//! 词库页「自定义短语」主面板（关键词 + 全 9 方案筛选、短语校验、行内编辑/启停/权重、TSV 备份与批量导入）。

use std::time::Duration;

use gpui::{
    ClipboardItem, Context, Div, FontWeight, InteractiveElement, ParentElement,
    StatefulInteractiveElement, Styled, div, px,
};
use otoha_fluent_widgets::{
    BadgeTone, ButtonVariant, FluentTheme, IconName, button_with_icon, icon_button, mono_text,
    panel_surface, status_badge, toggle_switch,
};

use super::phrase_editor::{
    SCHEME_FILTER_OPTIONS, ensure_weight_input, render_phrase_form,
};
use super::{LexiconViewState, text_tooltip};
use crate::data::{
    FullUserPhraseEntry, StudioActionExt, StudioSnapshot, format_user_phrases_tsv,
    scheme_display_name,
};
use crate::shell::StudioAppShell;

pub(super) fn render_phrases_section(
    shell: &StudioAppShell,
    snap: &StudioSnapshot,
    phrases: &[FullUserPhraseEntry],
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let online = snap.runtime_online;
    let query = shell.lexicon_filter_input().read(cx).text().trim().to_lowercase();
    let (scheme_filter, editor_open, backup_copied, copied_count) = {
        let st = cx.default_global::<LexiconViewState>();
        (st.scheme_filter.clone(), st.editor_open, st.backup_copied, st.backup_copied_count)
    };

    let tsv_backup = format_user_phrases_tsv(phrases);
    let phrase_count = phrases.len();
    let can_export = online && !phrases.is_empty();

    let mut export_btn = if backup_copied {
        button_with_icon(
            "lex-export-tsv",
            IconName::Check,
            format!("已复制 {copied_count} 条"),
            ButtonVariant::Secondary,
            theme,
        )
        .h(px(28.0))
        .text_color(theme.signal)
        .border_color(theme.signal.opacity(0.45))
    } else {
        button_with_icon("lex-export-tsv", IconName::Copy, "导出备份", ButtonVariant::Secondary, theme)
            .h(px(28.0))
    };
    if !can_export {
        export_btn = export_btn.opacity(0.45);
    } else {
        export_btn = export_btn.on_click(cx.listener(move |_this, _ev, _w, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(tsv_backup.clone()));
            let next_gen = {
                let st = cx.default_global::<LexiconViewState>();
                st.backup_copied = true;
                st.backup_copied_count = phrase_count;
                st.backup_copied_gen = st.backup_copied_gen.wrapping_add(1);
                st.backup_copied_gen
            };
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(Duration::from_millis(1800)).await;
                let _ = this.update(cx, |_shell, cx| {
                    let st = cx.default_global::<LexiconViewState>();
                    if st.backup_copied_gen == next_gen {
                        st.backup_copied = false;
                        cx.notify();
                    }
                });
            })
            .detach();
            cx.notify();
        }));
    }

    let mut batch_btn = button_with_icon(
        "lex-open-import",
        IconName::Tray,
        "批量导入",
        ButtonVariant::Secondary,
        theme,
    )
    .h(px(28.0));
    if !online {
        batch_btn = batch_btn.opacity(0.45);
    } else {
        batch_btn = batch_btn.on_click(cx.listener(|_this, _ev, _w, cx| {
            let st = cx.default_global::<LexiconViewState>();
            st.import_modal_open = true;
            cx.notify();
        }));
    }

    let theme_copy = *theme;
    let mut add_btn = button_with_icon(
        "lex-open-create",
        IconName::Plus,
        "新增短语",
        ButtonVariant::Primary,
        theme,
    )
    .h(px(28.0));
    if !online {
        add_btn = add_btn.opacity(0.45);
    } else {
        add_btn = add_btn.on_click(cx.listener(move |this, _ev, _w, cx| {
            this.phrase_code_input().update(cx, |i, cx| i.set_text("", cx));
            this.phrase_text_input().update(cx, |i, cx| i.set_text("", cx));
            let w_input = ensure_weight_input(theme_copy, cx);
            w_input.update(cx, |i, cx| i.set_text("100", cx));
            let st = cx.default_global::<LexiconViewState>();
            st.editing_idx = None;
            st.editor_scheme = "all".to_owned();
            st.editor_error = None;
            st.editor_open = true;
            cx.notify();
        }));
    }

    let header = div()
        .w_full().min_w_0().border_b_1().border_color(theme.border_subtle)
        .bg(theme.bg_sunken.opacity(0.45)).px(px(16.0)).py(px(10.0))
        .flex().flex_wrap().items_center().justify_between().gap(px(10.0))
        .child(
            div().flex().items_center().gap(px(8.0))
                .child(div().text_size(px(13.0)).font_weight(FontWeight::SEMIBOLD).text_color(theme.text).child("自定义短语"))
                .child(mono_text(theme).text_size(px(12.0)).text_color(theme.text_muted).child(format!("{} 条", phrases.len()))),
        )
        .child(
            div().flex().flex_wrap().items_center().gap(px(8.0))
                .child(div().w(px(190.0)).child(shell.lexicon_filter_input().clone()))
                .child(export_btn)
                .child(batch_btn)
                .child(add_btn),
        );

    let scheme_bar = render_scheme_filter_bar(&scheme_filter, theme, cx);

    let mut card = panel_surface(theme)
        .w_full().min_w_0().overflow_hidden().flex().flex_col()
        .child(header)
        .child(scheme_bar);

    if editor_open {
        card = card.child(render_phrase_form(shell, online, phrases, theme, cx));
    }

    let filtered: Vec<(usize, &FullUserPhraseEntry)> = phrases
        .iter()
        .enumerate()
        .filter(|(_, p)| {
            let eff_scheme = if p.scheme_filter.is_empty() { "all" } else { p.scheme_filter.as_str() };
            let match_q = query.is_empty()
                || p.code.to_lowercase().contains(&query)
                || p.text.to_lowercase().contains(&query)
                || eff_scheme.to_lowercase().contains(&query)
                || scheme_display_name(eff_scheme).to_lowercase().contains(&query);
            let match_s = scheme_filter.is_empty()
                || eff_scheme == "all"
                || eff_scheme == scheme_filter;
            match_q && match_s
        })
        .collect();

    if filtered.is_empty() {
        let msg = if phrases.is_empty() {
            "还没有自定义短语，点击右上角「新增短语」或导入 Rime / 搜狗词条"
        } else {
            "未找到匹配的短语"
        };
        card = card.child(
            div().px(px(16.0)).py(px(30.0)).flex().justify_center()
                .text_size(px(12.0)).text_color(theme.text_muted).child(msg),
        );
    } else {
        for (row_idx, (orig_idx, entry)) in filtered.into_iter().enumerate() {
            card = card.child(render_phrase_row(row_idx, orig_idx, online, phrases, entry, theme, cx));
        }
    }

    card
}

fn render_scheme_filter_bar(
    selected: &str,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let mut bar = div()
        .w_full().min_w_0().border_b_1().border_color(theme.border_subtle)
        .px(px(16.0)).py(px(8.0)).flex().flex_wrap().items_center().gap(px(6.0))
        .child(div().text_size(px(11.5)).text_color(theme.text_muted).mr(px(2.0)).child("生效方案："));

    for (id, label) in SCHEME_FILTER_OPTIONS {
        let filter_key = if *id == "all" { "" } else { *id };
        let active = selected == filter_key;
        let next_key = filter_key.to_owned();
        let hover_bg = theme.hover_tint;
        let mut pill = div()
            .id(format!("lex-sf-{id}"))
            .px(px(9.0)).py(px(3.0)).rounded(px(999.0)).border_1()
            .text_size(px(11.5)).cursor_pointer()
            .on_click(cx.listener(move |_this, _ev, _w, cx| {
                cx.default_global::<LexiconViewState>().scheme_filter = next_key.clone();
                cx.notify();
            }))
            .child(*label);
        if active {
            pill = pill.bg(theme.primary_bg).border_color(theme.primary.opacity(0.5)).text_color(theme.primary).font_weight(FontWeight::MEDIUM);
        } else {
            pill = pill.bg(theme.bg_sunken.opacity(0.6)).border_color(theme.border_subtle).text_color(theme.text_secondary).hover(move |s| s.bg(hover_bg));
        }
        bar = bar.child(pill);
    }
    bar
}

fn render_phrase_row(
    row_idx: usize,
    orig_idx: usize,
    online: bool,
    phrases: &[FullUserPhraseEntry],
    entry: &FullUserPhraseEntry,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let list_toggle = phrases.to_vec();
    let list_del = phrases.to_vec();
    let (e_code, e_text, e_weight, e_scheme, enabled, theme_copy) = (
        entry.code.clone(),
        entry.text.clone(),
        entry.weight,
        if entry.scheme_filter.is_empty() { "all".to_owned() } else { entry.scheme_filter.clone() },
        entry.enabled,
        *theme,
    );

    let mut left = div().flex_1().min_w_0().flex().flex_wrap().items_center().gap(px(8.0))
        .child(
            mono_text(theme).px(px(7.0)).py(px(2.0)).rounded(theme.radius.xs)
                .bg(theme.primary_bg).text_size(px(12.0)).font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.primary).child(entry.code.clone()),
        )
        .child(
            div().min_w_0().truncate().text_size(px(12.5))
                .text_color(if enabled { theme.text } else { theme.text_muted })
                .child(entry.text.clone()),
        );
    if e_scheme != "all" {
        left = left.child(status_badge(scheme_display_name(&e_scheme).to_owned(), BadgeTone::Info, false, theme));
    }

    let right = div().flex_shrink_0().flex().items_center().gap(px(8.0))
        .child(mono_text(theme).text_size(px(11.5)).text_color(theme.text_muted).child(format!("权重 {}", entry.weight)))
        .child(
            toggle_switch(format!("lex-en-{orig_idx}"), enabled, !online, theme).on_click(
                cx.listener(move |this, _ev, _w, cx| {
                    if online {
                        let mut next = list_toggle.clone();
                        if let Some(item) = next.get_mut(orig_idx) {
                            item.enabled = !enabled;
                        }
                        this.controller().dispatch_ext(StudioActionExt::SaveFullUserPhrases(next));
                        cx.notify();
                    }
                }),
            ),
        )
        .child(
            icon_button(format!("lex-edit-{orig_idx}"), IconName::Sliders, ButtonVariant::Ghost, theme)
                .size(px(26.0))
                .tooltip(text_tooltip("编辑短语", *theme))
                .on_click(cx.listener(move |this, _ev, _w, cx| {
                    if online {
                        this.phrase_code_input().update(cx, |i, cx| i.set_text(&e_code, cx));
                        this.phrase_text_input().update(cx, |i, cx| i.set_text(&e_text, cx));
                        let w_in = ensure_weight_input(theme_copy, cx);
                        w_in.update(cx, |i, cx| i.set_text(e_weight.to_string(), cx));
                        let st = cx.default_global::<LexiconViewState>();
                        st.editing_idx = Some(orig_idx);
                        st.editor_scheme = e_scheme.clone();
                        st.editor_error = None;
                        st.editor_open = true;
                        cx.notify();
                    }
                })),
        )
        .child(
            icon_button(format!("lex-del-{orig_idx}"), IconName::Trash, ButtonVariant::CloseGhost, theme)
                .size(px(26.0))
                .tooltip(text_tooltip("删除短语", *theme))
                .on_click(cx.listener(move |this, _ev, _w, cx| {
                    if online {
                        let mut next = list_del.clone();
                        if orig_idx < next.len() {
                            next.remove(orig_idx);
                        }
                        this.controller().dispatch_ext(StudioActionExt::SaveFullUserPhrases(next));
                        cx.notify();
                    }
                })),
        );

    let mut row = div()
        .w_full().min_w_0().px(px(16.0)).py(px(10.0))
        .flex().flex_wrap().items_center().justify_between().gap(px(10.0))
        .child(left)
        .child(right);
    if row_idx > 0 {
        row = row.border_t_1().border_color(theme.border_subtle);
    }
    row
}
