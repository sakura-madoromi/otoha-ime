//! 词库页「自学习短语」分页（DB 状态条、隐私模式空态、中文来源标签、精确遗忘与 `ClearLearningModal` 入口）。

use gpui::{
    AppContext, Context, Div, Entity, FontWeight, InteractiveElement, ParentElement,
    StatefulInteractiveElement, Styled, div, px,
};
use otoha_fluent_widgets::{
    BadgeTone, ButtonVariant, FluentTextInput, FluentTheme, IconName, TextInputEvent,
    button_with_icon, icon, mono_text, panel_surface, status_badge,
};

use super::{LexiconViewState, format_thousands, text_tooltip};
use crate::data::{
    LearnedPhraseEntry, StudioAction, StudioActionExt, StudioSnapshot, format_byte_size,
    learned_origin_label,
};
use crate::shell::StudioAppShell;

pub(super) fn render_learned_tab(
    snap: &StudioSnapshot,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let online = snap.runtime_online;
    let privacy_blocked = snap.config.privacy_mode
        || snap.learning_status.as_ref().is_some_and(|s| s.privacy_mode);
    let search_input = ensure_learned_search_input(*theme, cx);
    let query = search_input.read(cx).text().trim().to_lowercase();

    let status_text = if privacy_blocked {
        None
    } else if let Some(st) = snap.learning_status.as_ref() {
        Some(format!(
            "已生效 {} 条 · 待确认 {} 条 · {}",
            format_thousands(st.active_count),
            format_thousands(st.observing_count),
            format_byte_size(st.db_bytes),
        ))
    } else {
        Some(format!("{} 条词条", format_thousands(snap.learned_phrases.len() as u64)))
    };

    let mut refresh_btn = button_with_icon(
        "lex-learned-refresh",
        IconName::RefreshCw,
        "刷新",
        ButtonVariant::Secondary,
        theme,
    )
    .h(px(28.0));
    if !online {
        refresh_btn = refresh_btn.opacity(0.45);
    } else {
        refresh_btn = refresh_btn.on_click(cx.listener(|this, _ev, _w, cx| {
            this.run_action_async(StudioAction::Refresh, cx);
        }));
    }

    let mut clear_btn = button_with_icon(
        "lex-open-clear-modal",
        IconName::Trash,
        "清空学习记录",
        ButtonVariant::Danger,
        theme,
    )
    .h(px(28.0));
    if !online {
        clear_btn = clear_btn.opacity(0.45);
    } else {
        clear_btn = clear_btn.on_click(cx.listener(|_this, _ev, _w, cx| {
            let st = cx.default_global::<LexiconViewState>();
            st.clear_include_stats = false;
            st.clear_modal_open = true;
            cx.notify();
        }));
    }

    let mut header_left = div().flex().flex_wrap().items_center().gap(px(8.0))
        .child(div().text_size(px(13.0)).font_weight(FontWeight::SEMIBOLD).text_color(theme.text).child("自动学习词条"));
    if let Some(st_txt) = status_text {
        header_left = header_left.child(mono_text(theme).text_size(px(12.0)).text_color(theme.text_muted).child(st_txt));
    }

    let mut search_wrap = div().w(px(190.0)).child(search_input);
    if privacy_blocked {
        search_wrap = search_wrap.opacity(0.45);
    }

    let header = div()
        .w_full().min_w_0().border_b_1().border_color(theme.border_subtle)
        .bg(theme.bg_sunken.opacity(0.45)).px(px(16.0)).py(px(10.0))
        .flex().flex_wrap().items_center().justify_between().gap(px(10.0))
        .child(header_left)
        .child(
            div().flex().flex_wrap().items_center().gap(px(8.0))
                .child(search_wrap)
                .child(refresh_btn)
                .child(clear_btn),
        );

    let mut card = panel_surface(theme)
        .w_full().min_w_0().overflow_hidden().flex().flex_col()
        .child(header);

    if privacy_blocked {
        return card.child(
            div().w_full().px(px(24.0)).py(px(36.0))
                .flex().flex_col().items_center().justify_center().gap(px(8.0))
                .child(icon(IconName::EyeOff, px(22.0), theme.primary))
                .child(div().text_size(px(13.0)).font_weight(FontWeight::SEMIBOLD).text_color(theme.text).child("隐私模式（严格无痕 ZDR）已开启"))
                .child(
                    div().max_w(px(460.0)).text_size(px(12.0)).text_color(theme.text_muted)
                        .child("当前不读取也不展示本地学习库内容；关闭隐私模式后即可浏览、遗忘单条词条或继续学习。如需彻底删除历史学习记录，仍可直接点击右上角「清空学习记录」。"),
                ),
        );
    }

    let filtered: Vec<&LearnedPhraseEntry> = snap
        .learned_phrases
        .iter()
        .filter(|p| {
            query.is_empty()
                || p.text.to_lowercase().contains(&query)
                || p.pinyin.to_lowercase().contains(&query)
                || p.abbr_key.to_lowercase().contains(&query)
                || learned_origin_label(&p.origin).contains(&query)
        })
        .collect();

    if filtered.is_empty() {
        let msg = if !query.is_empty() {
            "未找到匹配的已学习词条"
        } else {
            "当前暂无自动学习词条。仅当输入词库外新词（2 次确认）或冷门专名（3 次确认）纠正模型时才会自动记录，不收录单字与常见词。"
        };
        return card.child(
            div().px(px(20.0)).py(px(30.0)).flex().justify_center()
                .text_size(px(12.0)).text_color(theme.text_muted).child(msg),
        );
    }

    for (idx, entry) in filtered.into_iter().enumerate() {
        card = card.child(render_learned_row(idx, online, entry, theme, cx));
    }

    card
}

fn render_learned_row(
    idx: usize,
    online: bool,
    entry: &LearnedPhraseEntry,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let is_active = entry.is_active();
    let req = if entry.required_count > 0 { entry.required_count } else { 2 };
    let origin = learned_origin_label(&entry.origin);
    let ts = if !entry.last_used_time.is_empty() {
        entry.last_used_time.as_str()
    } else if !entry.last_used.is_empty() {
        entry.last_used.as_str()
    } else {
        "—"
    };

    let status_pill = if is_active {
        div().child(status_badge("已生效", BadgeTone::Primary, false, theme))
    } else {
        div().child(
            div()
                .id(format!("lex-learned-obs-{idx}"))
                .tooltip(text_tooltip(
                    "观察态仅在精确输入该词拼音时显示在第 2 位，确认达标后自动融入整句；14 天未再用自动清理",
                    *theme,
                ))
                .child(status_badge(format!("待确认 {}/{req}", entry.freq), BadgeTone::Neutral, false, theme)),
        )
    };

    let mut top_line = div().flex().flex_wrap().items_center().gap(px(8.0))
        .child(div().text_size(px(13.0)).font_weight(FontWeight::SEMIBOLD).text_color(theme.text).child(entry.text.clone()))
        .child(mono_text(theme).text_size(px(12.0)).text_color(theme.primary).child(entry.pinyin.clone()));
    if !entry.abbr_key.is_empty() {
        top_line = top_line.child(status_badge(entry.abbr_key.clone(), BadgeTone::Neutral, false, theme));
    }
    top_line = top_line
        .child(status_pill)
        .child(status_badge(origin, BadgeTone::Neutral, false, theme));

    let mut meta = mono_text(theme)
        .flex().flex_wrap().items_center().gap(px(8.0))
        .text_size(px(11.5)).text_color(theme.text_muted)
        .child(format!("确认 {}/{req}", entry.freq));
    if entry.reject_count > 0 {
        meta = meta.child(div().text_color(theme.warning).child(format!("(回退 {})", entry.reject_count)));
    }
    meta = meta.child("·").child(ts.to_owned());

    let pkey = entry.pinyin.clone();
    let word = entry.text.clone();
    let mut forget_btn = button_with_icon(
        format!("lex-forget-{idx}"),
        IconName::Trash,
        "遗忘",
        ButtonVariant::Secondary,
        theme,
    )
    .h(px(26.0))
    .text_size(px(11.5))
    .tooltip(text_tooltip("遗忘该词条并阻止后续自动学回", *theme));
    if !online {
        forget_btn = forget_btn.opacity(0.45);
    } else {
        forget_btn = forget_btn.on_click(cx.listener(move |this, _ev, _w, cx| {
            this.controller().dispatch_ext(StudioActionExt::ForgetLearnedEntry {
                pinyin_key: pkey.clone(),
                word: word.clone(),
            });
            cx.notify();
        }));
    }

    let mut row = div()
        .w_full().min_w_0().px(px(16.0)).py(px(10.0))
        .flex().flex_wrap().items_center().justify_between().gap(px(10.0))
        .child(div().flex_1().min_w_0().flex().flex_col().gap(px(3.0)).child(top_line).child(meta))
        .child(div().flex_shrink_0().child(forget_btn));
    if idx > 0 {
        row = row.border_t_1().border_color(theme.border_subtle);
    }
    row
}

fn ensure_learned_search_input(
    theme: FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Entity<FluentTextInput> {
    if let Some(existing) = cx.default_global::<LexiconViewState>().learned_query_input.clone() {
        return existing;
    }
    let created = cx.new(|cx| FluentTextInput::new("按词条或拼音筛选…", theme, cx));
    cx.subscribe(&created, |this, _entity, ev: &TextInputEvent, cx| {
        if matches!(ev, TextInputEvent::Submitted(_)) {
            this.run_action_async(StudioAction::Refresh, cx);
        }
    })
    .detach();
    cx.default_global::<LexiconViewState>().learned_query_input = Some(created.clone());
    created
}
