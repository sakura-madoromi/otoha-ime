//! Magpie 风格词库与短语管理视图（`LexiconView`）。
//!
//! 遵循 `DESIGN.md` 的 Magpie 设置轨道：
//! - 顶部 `segmented_control` 在「自定义短语」与「自学习短语」之间切换；
//! - 使用纯 `gpui` `FluentTextInput` 实现实时关键词过滤与行内新增自定义短语；
//! - 支持单条删除 / 遗忘以及「清空全部自学习短语」的就地二次确认。

use gpui::{
    Context, Div, FontWeight, ParentElement, SharedString, StatefulInteractiveElement, Styled, div,
    px,
};
use otoha_fluent::{
    BadgeTone, ButtonVariant, FluentTheme, SegmentOption, button, page_header, panel_surface,
    segmented_control, status_badge, sunken_well,
};

use crate::state::{LexiconTab, StudioAction};
use crate::ui::StudioAppShell;

/// 渲染自定义短语与本地自学习词条管理页。
pub fn render(shell: &StudioAppShell, theme: &FluentTheme, cx: &mut Context<StudioAppShell>) -> Div {
    let (online, tab, filter_raw, confirm_clear, user_phrases, learned_phrases) =
        shell.controller().with_state(|s| {
            (
                s.snapshot.runtime_online,
                s.lexicon_tab,
                s.lexicon_filter.clone(),
                s.confirm_clear_learned,
                s.snapshot.user_phrases.clone(),
                s.snapshot.learned_phrases.clone(),
            )
        });

    let live_query = shell.lexicon_filter_input().read(cx).text().trim().to_lowercase();
    let query = if live_query.is_empty() { filter_raw.trim().to_lowercase() } else { live_query };

    let tab_options = [
        SegmentOption::new("user", format!("自定义短语 ({})", user_phrases.len())),
        SegmentOption::new("learned", format!("自学习短语 ({})", learned_phrases.len())),
    ];
    let selected_tab = match tab {
        LexiconTab::UserPhrases => "user",
        LexiconTab::LearnedPhrases => "learned",
    };
    let shell_tab = cx.entity().clone();

    let toolbar = div()
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .child(segmented_control(
            "lexicon-tab",
            &tab_options,
            selected_tab,
            theme,
            move |id: SharedString, _w, cx| {
                let next = if id.as_ref() == "learned" {
                    LexiconTab::LearnedPhrases
                } else {
                    LexiconTab::UserPhrases
                };
                shell_tab.update(cx, |s, cx| {
                    s.controller().set_lexicon_tab(next);
                    cx.notify();
                });
            },
        ))
        .child(
            div()
                .w(px(280.0))
                .child(shell.lexicon_filter_input().clone()),
        );

    let body = match tab {
        LexiconTab::UserPhrases => {
            render_user_phrases_panel(shell, online, &query, &user_phrases, theme, cx)
        }
        LexiconTab::LearnedPhrases => render_learned_phrases_panel(
            online,
            &query,
            confirm_clear,
            &learned_phrases,
            theme,
            cx,
        ),
    };

    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(18.0))
        .child(page_header(
            "词库与短语",
            Some("管理自定义快捷展开短语与本地隐私可控的自学习词条".into()),
            None,
            None,
            theme,
        ))
        .child(toolbar)
        .child(body)
}

fn render_user_phrases_panel(
    shell: &StudioAppShell,
    online: bool,
    query: &str,
    phrases: &[crate::state::UserPhraseEntry],
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let add_bar = panel_surface(theme)
        .w_full()
        .p(px(14.0))
        .flex()
        .items_center()
        .gap(px(8.0))
        .child(div().w(px(150.0)).child(shell.phrase_code_input().clone()))
        .child(div().flex_1().child(shell.phrase_text_input().clone()))
        .child(
            button("lexicon-add-phrase", "新增短语", ButtonVariant::Primary, theme).on_click(
                cx.listener(move |this, _ev, _w, cx| {
                    if !online {
                        return;
                    }
                    let code = this.phrase_code_input().read(cx).text().trim().to_owned();
                    let text = this.phrase_text_input().read(cx).text().trim().to_owned();
                    if code.is_empty() || text.is_empty() {
                        return;
                    }
                    this.controller().dispatch(StudioAction::AddUserPhrase { code, text });
                    this.phrase_code_input().update(cx, |i, cx| i.set_text("", cx));
                    this.phrase_text_input().update(cx, |i, cx| i.set_text("", cx));
                    cx.notify();
                }),
            ),
        );

    let filtered: Vec<_> = phrases
        .iter()
        .filter(|p| {
            query.is_empty()
                || p.code.to_lowercase().contains(query)
                || p.text.to_lowercase().contains(query)
        })
        .collect();

    let mut list = sunken_well(theme).flex().flex_col().gap(px(8.0));
    if filtered.is_empty() {
        list = list.child(
            div()
                .text_size(px(12.5))
                .text_color(theme.text_muted)
                .child("未找到匹配的自定义短语。"),
        );
    } else {
        for (idx, entry) in filtered.into_iter().enumerate() {
            let code_del = entry.code.clone();
            let text_del = entry.text.clone();
            list = list.child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .child(status_badge(
                                entry.code.clone(),
                                BadgeTone::Primary,
                                false,
                                theme,
                            ))
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .text_color(theme.text)
                                    .child(entry.text.clone()),
                            ),
                    )
                    .child(
                        button(format!("lex-del-user-{idx}"), "删除", ButtonVariant::Ghost, theme)
                            .h(px(26.0))
                            .on_click(cx.listener(move |this, _ev, _w, cx| {
                                if online {
                                    this.controller().dispatch(StudioAction::RemoveUserPhrase {
                                        code: code_del.clone(),
                                        text: text_del.clone(),
                                    });
                                    cx.notify();
                                }
                            })),
                    ),
            );
        }
    }

    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(add_bar)
        .child(panel_surface(theme).w_full().p(px(14.0)).child(list))
}

fn render_learned_phrases_panel(
    online: bool,
    query: &str,
    confirm_clear: bool,
    phrases: &[crate::state::LearnedPhraseEntry],
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let has_phrases = !phrases.is_empty();
    let clear_controls = if confirm_clear {
        div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(
                button("lex-clear-cancel", "取消", ButtonVariant::Ghost, theme).on_click(
                    cx.listener(|this, _ev, _w, cx| {
                        this.controller().set_confirm_clear_learned(false);
                        cx.notify();
                    }),
                ),
            )
            .child(
                button("lex-clear-confirm", "确认清空全部自学习", ButtonVariant::Danger, theme)
                    .on_click(cx.listener(move |this, _ev, _w, cx| {
                        if online {
                            this.controller().dispatch(StudioAction::ClearLearnedPhrases);
                            cx.notify();
                        }
                    })),
            )
    } else {
        div().child(
            button("lex-clear-ask", "清空全部自学习", ButtonVariant::Danger, theme).on_click(
                cx.listener(move |this, _ev, _w, cx| {
                    if online && has_phrases {
                        this.controller().set_confirm_clear_learned(true);
                        cx.notify();
                    }
                }),
            ),
        )
    };

    let filtered: Vec<_> = phrases
        .iter()
        .filter(|p| {
            query.is_empty()
                || p.pinyin.to_lowercase().contains(query)
                || p.text.to_lowercase().contains(query)
        })
        .collect();

    let mut list = sunken_well(theme).flex().flex_col().gap(px(8.0));
    if filtered.is_empty() {
        list = list.child(
            div()
                .text_size(px(12.5))
                .text_color(theme.text_muted)
                .child("暂无自学习词条（开启隐私无痕 ZDR 时不会记录新词条）。"),
        );
    } else {
        for (idx, entry) in filtered.into_iter().enumerate() {
            let text_forget = entry.text.clone();
            list = list.child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(theme.text)
                                    .child(entry.text.clone()),
                            )
                            .child(status_badge(
                                entry.pinyin.clone(),
                                BadgeTone::Neutral,
                                false,
                                theme,
                            ))
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(theme.text_muted)
                                    .child(format!("{} 次 · {}", entry.freq, entry.last_used)),
                            ),
                    )
                    .child(
                        button(format!("lex-forget-{idx}"), "遗忘", ButtonVariant::Ghost, theme)
                            .h(px(26.0))
                            .on_click(cx.listener(move |this, _ev, _w, cx| {
                                if online {
                                    this.controller()
                                        .dispatch(StudioAction::ForgetLearnedPhrase(text_forget.clone()));
                                    cx.notify();
                                }
                            })),
                    ),
            );
        }
    }

    panel_surface(theme)
        .w_full()
        .p(px(16.0))
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(
            div()
                .w_full()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text)
                        .child("本地自学习词条（仅存于本机 SQLite）"),
                )
                .child(clear_controls),
        )
        .child(list)
}
