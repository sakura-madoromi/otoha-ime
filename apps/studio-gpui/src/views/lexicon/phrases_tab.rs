//! 词库页「自定义短语」分页（方案过滤、行内编辑/启停/权重、批量导入与 TSV 备份）。

use gpui::{
    ClipboardItem, Context, Div, ParentElement, SharedString, StatefulInteractiveElement, Styled,
    div, px,
};
use otoha_fluent_widgets::{
    BadgeTone, ButtonVariant, FluentTheme, SegmentOption, button, panel_surface,
    segmented_control, status_badge, sunken_well, toggle_switch,
};

use super::LexiconViewState;
use super::phrase_editor::{ensure_input, render_batch_import_panel, render_inline_editor};
use crate::data::{FullUserPhraseEntry, StudioAction, StudioActionExt};
use crate::shell::StudioAppShell;

pub(super) fn render_phrases_tab(
    shell: &StudioAppShell,
    online: bool,
    query: &str,
    phrases: &[FullUserPhraseEntry],
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let (scheme_filter, batch_open, editing_idx) = {
        let st = cx.default_global::<LexiconViewState>();
        (st.scheme_filter.clone(), st.batch_import_open, st.editing_idx)
    };
    let phrases_for_add = phrases.to_vec();
    let add_bar = panel_surface(theme)
        .w_full().min_w_0().p(px(14.0)).flex().flex_wrap().items_center().gap(px(8.0))
        .child(div().w(px(130.0)).flex_shrink_0().child(shell.phrase_code_input().clone()))
        .child(div().flex_1().min_w(px(180.0)).child(shell.phrase_text_input().clone()))
        .child(
            button("lexicon-add-phrase", "新增短语", ButtonVariant::Primary, theme).on_click(
                cx.listener(move |this, _ev, _w, cx| {
                    let code = this.phrase_code_input().read(cx).text().trim().to_owned();
                    let text = this.phrase_text_input().read(cx).text().trim().to_owned();
                    if online && !code.is_empty() && !text.is_empty() {
                        let mut next = phrases_for_add.clone();
                        next.push(FullUserPhraseEntry {
                            id: String::new(),
                            code,
                            text,
                            weight: 100,
                            scheme_filter: String::new(),
                            enabled: true,
                        });
                        this.controller().dispatch(StudioAction::Ext(Box::new(
                            StudioActionExt::SaveFullUserPhrases(next),
                        )));
                        this.phrase_code_input().update(cx, |i, cx| i.set_text("", cx));
                        this.phrase_text_input().update(cx, |i, cx| i.set_text("", cx));
                        cx.notify();
                    }
                }),
            ),
        );

    let scheme_opts = [
        SegmentOption::new("", "全部方案"),
        SegmentOption::new("full_pinyin", "全拼"),
        SegmentOption::new("flypy", "小鹤"),
        SegmentOption::new("zrm", "自然码"),
        SegmentOption::new("mspy", "微软"),
    ];
    let shell_sf = cx.entity().clone();
    let tsv_backup: String = phrases
        .iter()
        .map(|p| format!("{}\t{}\t{}", p.code, p.text, p.weight))
        .collect::<Vec<_>>()
        .join("\n");

    let tools_bar = div()
        .w_full().min_w_0().flex().flex_wrap().items_center().justify_between().gap(px(10.0))
        .child(segmented_control("lex-scheme-filter", &scheme_opts, &scheme_filter, theme, move |id: SharedString, _w, cx| {
            cx.default_global::<LexiconViewState>().scheme_filter = id.to_string();
            shell_sf.update(cx, |_s, cx| cx.notify());
        }))
        .child(
            div().flex().flex_wrap().items_center().gap(px(8.0))
                .child(button(
                    "lex-toggle-batch",
                    if batch_open { "收起批量导入" } else { "Rime/搜狗批量导入" },
                    ButtonVariant::Secondary,
                    theme,
                ).h(px(28.0)).on_click(cx.listener(|_this, _ev, _w, cx| {
                    let st = cx.default_global::<LexiconViewState>();
                    st.batch_import_open = !st.batch_import_open;
                    cx.notify();
                })))
                .child(button("lex-export-tsv", "复制 TSV 备份", ButtonVariant::Ghost, theme).h(px(28.0)).on_click(
                    cx.listener(move |_this, _ev, _w, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(tsv_backup.clone()));
                    }),
                )),
        );

    let mut out = div().w_full().min_w_0().flex().flex_col().gap(px(12.0)).child(add_bar).child(tools_bar);
    if batch_open {
        out = out.child(render_batch_import_panel(online, theme, cx));
    }

    let mut list = sunken_well(theme).w_full().min_w_0().flex().flex_col().gap(px(8.0));
    let filtered: Vec<(usize, &FullUserPhraseEntry)> = phrases
        .iter()
        .enumerate()
        .filter(|(_, p)| {
            let match_q = query.is_empty()
                || p.code.to_lowercase().contains(query)
                || p.text.to_lowercase().contains(query);
            let match_s = scheme_filter.is_empty()
                || p.scheme_filter.is_empty()
                || p.scheme_filter == "all"
                || p.scheme_filter == scheme_filter;
            match_q && match_s
        })
        .collect();

    if filtered.is_empty() {
        list = list.child(div().text_size(px(12.5)).text_color(theme.text_muted).child("未找到匹配的自定义短语。"));
    } else {
        for (orig_idx, entry) in filtered {
            if editing_idx == Some(orig_idx) {
                list = list.child(render_inline_editor(orig_idx, online, phrases, theme, cx));
                continue;
            }
            let (list_toggle, list_del) = (phrases.to_vec(), phrases.to_vec());
            let (e_code, e_text, e_weight, e_scheme, enabled, theme_copy) = (
                entry.code.clone(),
                entry.text.clone(),
                entry.weight,
                entry.scheme_filter.clone(),
                entry.enabled,
                *theme,
            );
            list = list.child(
                div().w_full().min_w_0().flex().flex_wrap().items_center().justify_between().gap(px(10.0))
                    .child(
                        div().flex_1().min_w_0().flex().flex_wrap().items_center().gap(px(8.0))
                            .child(status_badge(entry.code.clone(), BadgeTone::Primary, false, theme))
                            .child(div().min_w_0().text_size(px(13.0)).text_color(if enabled { theme.text } else { theme.text_muted }).child(entry.text.clone()))
                            .child(status_badge(format!("权重 {}", entry.weight), BadgeTone::Neutral, false, theme))
                            .when_some_scheme(entry.scheme_filter.as_str(), theme),
                    )
                    .child(
                        div().flex_shrink_0().flex().items_center().gap(px(6.0))
                            .child(toggle_switch(format!("lex-en-{orig_idx}"), enabled, !online, theme).on_click(
                                cx.listener(move |this, _ev, _w, cx| {
                                    if online {
                                        let mut next = list_toggle.clone();
                                        if let Some(item) = next.get_mut(orig_idx) {
                                            item.enabled = !enabled;
                                        }
                                        this.controller().dispatch(StudioAction::Ext(Box::new(
                                            StudioActionExt::SaveFullUserPhrases(next),
                                        )));
                                        cx.notify();
                                    }
                                }),
                            ))
                            .child(button(format!("lex-edit-{orig_idx}"), "编辑", ButtonVariant::Ghost, theme).h(px(26.0)).on_click(
                                cx.listener(move |_this, _ev, _w, cx| {
                                    let ci = ensure_input(cx, |s| &mut s.edit_code_input, "编码", theme_copy);
                                    let ti = ensure_input(cx, |s| &mut s.edit_text_input, "正文", theme_copy);
                                    let wi = ensure_input(cx, |s| &mut s.edit_weight_input, "权重", theme_copy);
                                    let si = ensure_input(cx, |s| &mut s.edit_scheme_input, "方案过滤（留空全局）", theme_copy);
                                    ci.update(cx, |i, cx| i.set_text(&e_code, cx));
                                    ti.update(cx, |i, cx| i.set_text(&e_text, cx));
                                    wi.update(cx, |i, cx| i.set_text(e_weight.to_string(), cx));
                                    si.update(cx, |i, cx| i.set_text(&e_scheme, cx));
                                    cx.default_global::<LexiconViewState>().editing_idx = Some(orig_idx);
                                    cx.notify();
                                }),
                            ))
                            .child(button(format!("lex-del-{orig_idx}"), "删除", ButtonVariant::Ghost, theme).h(px(26.0)).on_click(
                                cx.listener(move |this, _ev, _w, cx| {
                                    if online {
                                        let mut next = list_del.clone();
                                        if orig_idx < next.len() {
                                            next.remove(orig_idx);
                                        }
                                        this.controller().dispatch(StudioAction::Ext(Box::new(
                                            StudioActionExt::SaveFullUserPhrases(next),
                                        )));
                                        cx.notify();
                                    }
                                }),
                            )),
                    ),
            );
        }
    }

    out.child(panel_surface(theme).w_full().min_w_0().p(px(14.0)).child(list))
}

trait SchemeBadgeExt: Sized {
    fn when_some_scheme(self, filter: &str, theme: &FluentTheme) -> Self;
}

impl SchemeBadgeExt for Div {
    fn when_some_scheme(self, filter: &str, theme: &FluentTheme) -> Self {
        if filter.is_empty() || filter == "all" {
            self
        } else {
            self.child(status_badge(filter.to_owned(), BadgeTone::Info, false, theme))
        }
    }
}
