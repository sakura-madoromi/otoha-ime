//! Magpie 风格词库与短语管理视图（`LexiconView`）。
//!
//! 三段分栏：「自定义短语 / 内置工具 / 自学习短语」。

mod learned_tab;
mod phrase_editor;
mod phrases_tab;
mod tools_tab;

use gpui::{
    Context, Div, Entity, Global, ParentElement, SharedString, Styled, div, px,
};
use otoha_fluent_widgets::{
    FluentTextInput, FluentTheme, SegmentOption, page_header, segmented_control,
};

use crate::data::LexiconTab;
use crate::shell::StudioAppShell;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum LocalLexiconTab {
    #[default]
    Phrases,
    Tools,
    Learned,
}

impl LocalLexiconTab {
    fn as_key(self) -> &'static str {
        match self {
            Self::Phrases => "phrases",
            Self::Tools => "tools",
            Self::Learned => "learned",
        }
    }
}

#[derive(Default)]
struct LexiconViewState {
    tab: Option<LocalLexiconTab>,
    scheme_filter: String,
    batch_import_open: bool,
    lexicon_info_open: bool,
    editing_idx: Option<usize>,
    batch_input: Option<Entity<FluentTextInput>>,
    edit_code_input: Option<Entity<FluentTextInput>>,
    edit_text_input: Option<Entity<FluentTextInput>>,
    edit_weight_input: Option<Entity<FluentTextInput>>,
    edit_scheme_input: Option<Entity<FluentTextInput>>,
}

impl Global for LexiconViewState {}

/// 渲染自定义短语、9 项内置快捷工具与自学习词条管理页。
pub fn render(shell: &StudioAppShell, theme: &FluentTheme, cx: &mut Context<StudioAppShell>) -> Div {
    let (
        online,
        legacy_tab,
        filter_raw,
        confirm_clear,
        phrases_full,
        legacy_phrases,
        learned_phrases,
        tools,
        lex_info,
        learning_status,
        privacy_mode,
    ) = shell.controller().with_state(|s| {
        (
            s.snapshot.runtime_online,
            s.lexicon_tab,
            s.lexicon_filter.clone(),
            s.confirm_clear_learned,
            s.snapshot.user_phrases_full.clone(),
            s.snapshot.user_phrases.clone(),
            s.snapshot.learned_phrases.clone(),
            s.snapshot.config.extended.tools_enabled.clone(),
            s.snapshot.lexicon_info.clone(),
            s.snapshot.learning_status.clone(),
            s.snapshot.config.privacy_mode,
        )
    });

    // 若后端仅填充旧版 `user_phrases`，自动升格展示。
    let effective_phrases: Vec<crate::data::FullUserPhraseEntry> = if !phrases_full.is_empty() {
        phrases_full
    } else {
        legacy_phrases
            .into_iter()
            .map(|p| crate::data::FullUserPhraseEntry {
                id: String::new(),
                code: p.code,
                text: p.text,
                weight: p.weight as i32,
                scheme_filter: String::new(),
                enabled: true,
            })
            .collect()
    };

    let live_query = shell.lexicon_filter_input().read(cx).text().trim().to_lowercase();
    let query = if live_query.is_empty() {
        filter_raw.trim().to_lowercase()
    } else {
        live_query
    };

    let cur_tab = cx
        .default_global::<LexiconViewState>()
        .tab
        .unwrap_or(match legacy_tab {
            LexiconTab::UserPhrases => LocalLexiconTab::Phrases,
            LexiconTab::LearnedPhrases => LocalLexiconTab::Learned,
        });

    let tab_options = [
        SegmentOption::new("phrases", format!("自定义短语 ({})", effective_phrases.len())),
        SegmentOption::new("tools", "内置工具 (9)"),
        SegmentOption::new("learned", format!("自学习短语 ({})", learned_phrases.len())),
    ];
    let shell_tab = cx.entity().clone();

    let toolbar = div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .child(segmented_control(
            "lexicon-tab-v3",
            &tab_options,
            cur_tab.as_key(),
            theme,
            move |id: SharedString, _w, cx| {
                let next = match id.as_ref() {
                    "tools" => LocalLexiconTab::Tools,
                    "learned" => LocalLexiconTab::Learned,
                    _ => LocalLexiconTab::Phrases,
                };
                cx.default_global::<LexiconViewState>().tab = Some(next);
                shell_tab.update(cx, |s, cx| {
                    if next == LocalLexiconTab::Phrases {
                        s.controller().set_lexicon_tab(LexiconTab::UserPhrases);
                    } else if next == LocalLexiconTab::Learned {
                        s.controller().set_lexicon_tab(LexiconTab::LearnedPhrases);
                    }
                    cx.notify();
                });
            },
        ))
        .child(
            div()
                .flex_1()
                .min_w(px(200.0))
                .max_w(px(300.0))
                .child(shell.lexicon_filter_input().clone()),
        );

    let body = match cur_tab {
        LocalLexiconTab::Phrases => {
            phrases_tab::render_phrases_tab(shell, online, &query, &effective_phrases, theme, cx)
        }
        LocalLexiconTab::Tools => {
            tools_tab::render_tools_tab(online, &tools, lex_info.as_ref(), theme, cx)
        }
        LocalLexiconTab::Learned => learned_tab::render_learned_tab(
            learned_tab::LearnedTabCtx {
                online,
                privacy_mode,
                query: &query,
                confirm_clear,
                learning_status: learning_status.as_ref(),
                phrases: &learned_phrases,
            },
            theme,
            cx,
        ),
    };

    div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(18.0))
        .child(page_header(
            "词库与短语",
            Some("管理自定义快捷短语、9 项内置实用工具与隐私可控的本地自学习词库".into()),
            None,
            None,
            theme,
        ))
        .child(toolbar)
        .child(body)
}
