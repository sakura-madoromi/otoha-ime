//! 词库页「自学习短语」分页（完整元信息、数据库状态、隐私空态与遗忘/清空确认）。

use gpui::{
    Context, Div, FontWeight, ParentElement, StatefulInteractiveElement, Styled, div, px,
};
use otoha_fluent_widgets::{
    BadgeTone, ButtonVariant, FluentTheme, IconName, button, icon, panel_surface, status_badge,
    sunken_well,
};

use crate::data::{LearnedPhraseEntry, LearningStatusSummary, StudioAction};
use crate::shell::StudioAppShell;

pub(super) struct LearnedTabCtx<'a> {
    pub(super) online: bool,
    pub(super) privacy_mode: bool,
    pub(super) query: &'a str,
    pub(super) confirm_clear: bool,
    pub(super) learning_status: Option<&'a LearningStatusSummary>,
    pub(super) phrases: &'a [LearnedPhraseEntry],
}

pub(super) fn render_learned_tab(
    ctx: LearnedTabCtx<'_>,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let LearnedTabCtx {
        online,
        privacy_mode,
        query,
        confirm_clear,
        learning_status,
        phrases,
    } = ctx;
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

    let status_strip = if let Some(st) = learning_status {
        let size_kb = st.db_bytes as f64 / 1024.0;
        div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_wrap()
            .gap(px(8.0))
            .child(status_badge(format!("总词条 {}", st.phrase_count), BadgeTone::Primary, false, theme))
            .child(status_badge(format!("已生效 {}", st.active_count), BadgeTone::Signal, true, theme))
            .child(status_badge(format!("观察中 {}", st.observing_count), BadgeTone::Warning, false, theme))
            .child(status_badge(format!("库体积 {size_kb:.1} KiB"), BadgeTone::Neutral, false, theme))
    } else {
        div()
    };

    let filtered: Vec<_> = phrases
        .iter()
        .filter(|p| {
            query.is_empty()
                || p.pinyin.to_lowercase().contains(query)
                || p.text.to_lowercase().contains(query)
                || p.origin.to_lowercase().contains(query)
        })
        .collect();

    let mut list = sunken_well(theme).w_full().min_w_0().flex().flex_col().gap(px(8.0));
    if privacy_mode {
        list = list.child(
            div()
                .w_full()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(icon(IconName::Shield, px(15.0), theme.warning))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(12.5))
                        .text_color(theme.text)
                        .child("当前处于隐私无痕模式（ZDR），自学习词条已屏蔽且不会写入新记录。"),
                ),
        );
    } else if filtered.is_empty() {
        list = list.child(
            div()
                .text_size(px(12.5))
                .text_color(theme.text_muted)
                .child("暂无自学习词条。"),
        );
    } else {
        for (idx, entry) in filtered.into_iter().enumerate() {
            let text_forget = entry.text.clone();
            let is_active = entry.stage == "active";
            let stage_label = if is_active { "已生效" } else if entry.stage.is_empty() { "已记录" } else { "观察中" };
            let stage_tone = if is_active { BadgeTone::Signal } else { BadgeTone::Warning };
            let origin_label = if entry.origin.is_empty() { "explicit" } else { entry.origin.as_str() };
            let meta = if entry.required_count > 0 {
                format!(
                    "采纳 {}/{} · 拒绝 {} · 来源 {} · {}",
                    entry.freq, entry.required_count, entry.reject_count, origin_label, entry.last_used
                )
            } else {
                format!("{} 次 · {}", entry.freq, entry.last_used)
            };

            list = list.child(
                div()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(10.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(div().text_size(px(13.0)).font_weight(FontWeight::MEDIUM).text_color(theme.text).child(entry.text.clone()))
                                    .child(status_badge(entry.pinyin.clone(), BadgeTone::Neutral, false, theme))
                                    .child(status_badge(stage_label, stage_tone, is_active, theme)),
                            )
                            .child(
                                div()
                                    .font_family(theme.font_mono)
                                    .text_size(px(11.0))
                                    .text_color(theme.text_muted)
                                    .child(meta),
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
        .min_w_0()
        .p(px(16.0))
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(
            div()
                .w_full()
                .min_w_0()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(10.0))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(
                            div()
                                .text_size(px(13.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text)
                                .child("本地自学习词条（仅存于本机 SQLite）"),
                        )
                        .child(status_strip),
                )
                .child(clear_controls.flex_shrink_0()),
        )
        .child(list)
}
