//! Magpie 风格词库与短语管理视图（`LexiconView`）。
//!
//! 对齐 `LexiconView.vue` 与 `ClearLearningModal.vue`：
//! - `PageHeader #actions` 承载 2 段切换（「自定义短语 / 自学习短语」），消除无效全局搜索框；
//! - 自定义短语页包含：关键词与全 9 方案筛选、短语校验、行内新建/编辑、多行 Rime/搜狗批量导入弹窗、
//!   正确列序转义 TSV 备份（1.8s 绿勾反馈）、9 项内置快捷工具与可折叠内置经典 OLEX 词库详情；
//! - 自学习短语页包含：SQLite 状态条、隐私空态、中文来源标签、精确 `(pinyin_key, word)` 遗忘与 `ClearLearningModal`。

mod clear_modal;
mod learned_tab;
mod phrase_editor;
mod phrases_tab;
mod tools_tab;

use gpui::{
    AnyElement, AnyView, App, AppContext, AvailableSpace, Bounds, Context, Div, Element, ElementId,
    Entity, Global, GlobalElementId, InspectorElementId, IntoElement, LayoutId, ParentElement,
    Pixels, Render, SharedString, Style, Styled, Window, div, point, px, size,
};
use otoha_fluent_widgets::{
    FluentTextInput, FluentTheme, SegmentOption, ThemeMode, page_header, segmented_control,
};

use crate::data::{FullUserPhraseEntry, LexiconTab};
use crate::shell::StudioAppShell;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum LexiconSection {
    #[default]
    Phrases,
    Learned,
}

impl LexiconSection {
    pub(super) fn as_key(self) -> &'static str {
        match self {
            Self::Phrases => "phrases",
            Self::Learned => "learned",
        }
    }
}

pub(super) struct LexiconViewState {
    pub(super) tab: Option<LexiconSection>,
    pub(super) scheme_filter: String,
    pub(super) editor_open: bool,
    pub(super) editing_idx: Option<usize>,
    pub(super) editor_scheme: String,
    pub(super) editor_weight_input: Option<Entity<FluentTextInput>>,
    pub(super) editor_error: Option<String>,
    pub(super) import_modal_open: bool,
    pub(super) import_raw_text: String,
    pub(super) import_merge: bool,
    pub(super) import_line_input: Option<Entity<FluentTextInput>>,
    pub(super) clear_modal_open: bool,
    pub(super) clear_include_stats: bool,
    pub(super) lexicon_info_open: bool,
    pub(super) learned_query_input: Option<Entity<FluentTextInput>>,
    pub(super) backup_copied: bool,
    pub(super) backup_copied_count: usize,
    pub(super) backup_copied_gen: u64,
    pub(super) last_theme: Option<(ThemeMode, bool)>,
}

impl Default for LexiconViewState {
    fn default() -> Self {
        Self {
            tab: None,
            scheme_filter: String::new(),
            editor_open: false,
            editing_idx: None,
            editor_scheme: "all".to_owned(),
            editor_weight_input: None,
            editor_error: None,
            import_modal_open: false,
            import_raw_text: String::new(),
            import_merge: true,
            import_line_input: None,
            clear_modal_open: false,
            clear_include_stats: false,
            lexicon_info_open: false,
            learned_query_input: None,
            backup_copied: false,
            backup_copied_count: 0,
            backup_copied_gen: 0,
            last_theme: None,
        }
    }
}

impl Global for LexiconViewState {}

/// 渲染自定义短语、9 项内置快捷工具与自学习词条管理页。
pub fn render(shell: &StudioAppShell, theme: &FluentTheme, cx: &mut Context<StudioAppShell>) -> Div {
    let (legacy_tab, snap) = shell.controller().with_state(|s| (s.lexicon_tab, s.snapshot.clone()));
    sync_lexicon_input_themes(*theme, cx);

    let effective_phrases: Vec<FullUserPhraseEntry> = if !snap.user_phrases_full.is_empty() {
        snap.user_phrases_full.clone()
    } else {
        snap.user_phrases
            .iter()
            .map(|p| FullUserPhraseEntry {
                id: String::new(),
                code: p.code.clone(),
                text: p.text.clone(),
                weight: p.weight as i32,
                scheme_filter: "all".to_owned(),
                enabled: true,
            })
            .collect()
    };

    let (cur_tab, clear_open, import_open) = {
        let st = cx.default_global::<LexiconViewState>();
        let t = st.tab.unwrap_or(match legacy_tab {
            LexiconTab::UserPhrases => LexiconSection::Phrases,
            LexiconTab::LearnedPhrases => LexiconSection::Learned,
        });
        (t, st.clear_modal_open, st.import_modal_open)
    };

    let tab_options = [
        SegmentOption::new("phrases", "自定义短语"),
        SegmentOption::new("learned", "自学习短语"),
    ];
    let shell_tab = cx.entity().clone();
    let header_actions = segmented_control(
        "lexicon-section-tab",
        &tab_options,
        cur_tab.as_key(),
        theme,
        move |id: SharedString, _w, cx| {
            let next = if id.as_ref() == "learned" {
                LexiconSection::Learned
            } else {
                LexiconSection::Phrases
            };
            cx.default_global::<LexiconViewState>().tab = Some(next);
            shell_tab.update(cx, |s, cx| {
                s.controller().set_lexicon_tab(match next {
                    LexiconSection::Phrases => LexiconTab::UserPhrases,
                    LexiconSection::Learned => LexiconTab::LearnedPhrases,
                });
                cx.notify();
            });
        },
    )
    .into_any_element();

    let mut page = div()
        .w_full().min_w_0().flex().flex_col().gap(px(18.0))
        .child(page_header(
            "词库与短语",
            Some("管理个人自定义短语、内置输入快捷工具与本地自学习短语".into()),
            None,
            Some(header_actions),
            theme,
        ));

    match cur_tab {
        LexiconSection::Phrases => {
            page = page
                .child(phrases_tab::render_phrases_section(shell, &snap, &effective_phrases, theme, cx))
                .child(tools_tab::render_tools_section(snap.runtime_online, &snap.config.extended.tools_enabled, theme, cx))
                .child(tools_tab::render_builtin_lexicon_section(snap.lexicon_info.as_ref(), theme, cx));
        }
        LexiconSection::Learned => {
            page = page.child(learned_tab::render_learned_tab(&snap, theme, cx));
        }
    }

    if clear_open {
        let modal = clear_modal::render_clear_learning_modal(snap.runtime_online, theme, cx);
        page = page.child(FullWindowOverlay::new(modal.into_any_element()));
    } else if import_open {
        let modal = phrase_editor::render_import_modal(
            snap.runtime_online,
            snap.last_imported_phrase_count,
            theme,
            cx,
        );
        page = page.child(FullWindowOverlay::new(modal.into_any_element()));
    }

    page
}

/// 将任意千分位数值格式化为带逗号的字符串（如 `123456` -> `"123,456"`）。
pub(super) fn format_thousands(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

fn sync_lexicon_input_themes(theme: FluentTheme, cx: &mut Context<StudioAppShell>) {
    let key = (theme.mode, theme.reduced_motion);
    if cx.default_global::<LexiconViewState>().last_theme == Some(key) {
        return;
    }
    let entities: Vec<Entity<FluentTextInput>> = {
        let st = cx.default_global::<LexiconViewState>();
        st.last_theme = Some(key);
        let mut v = Vec::new();
        if let Some(e) = &st.editor_weight_input { v.push(e.clone()); }
        if let Some(e) = &st.import_line_input { v.push(e.clone()); }
        if let Some(e) = &st.learned_query_input { v.push(e.clone()); }
        v
    };
    for entity in entities {
        entity.update(cx, |i, cx| i.set_theme(theme, cx));
    }
}

/// 在全窗口视口坐标系 `(0, 0)` 上延迟绘制模态弹窗，不受外层滚动容器裁切影响。
struct FullWindowOverlay {
    child: Option<AnyElement>,
}

impl FullWindowOverlay {
    fn new(child: AnyElement) -> Self {
        Self { child: Some(child) }
    }
}

impl Element for FullWindowOverlay {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> { None }
    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> { None }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let lid = window.request_layout(
            Style { size: size(px(0.0).into(), px(0.0).into()), ..Default::default() },
            [],
            cx,
        );
        (lid, ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(child) = self.child.take() {
            let vp = window.viewport_size();
            let mut root = div().w(vp.width).h(vp.height).relative().child(child).into_any_element();
            root.layout_as_root(
                size(AvailableSpace::Definite(vp.width), AvailableSpace::Definite(vp.height)),
                window,
                cx,
            );
            window.defer_draw(root, point(px(0.0), px(0.0)), 10, None);
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        _: &mut Window,
        _: &mut App,
    ) {}
}

struct LexTooltip {
    text: SharedString,
    theme: FluentTheme,
}

impl Render for LexTooltip {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .max_w(px(340.0)).px(px(10.0)).py(px(6.0))
            .rounded(self.theme.radius.sm).bg(self.theme.bg_elevated)
            .border_1().border_color(self.theme.border_strong)
            .shadow(self.theme.card_shadows_hover())
            .text_size(px(11.5)).text_color(self.theme.text)
            .child(self.text.clone())
    }
}

pub(super) fn text_tooltip(
    text: impl Into<SharedString>,
    theme: FluentTheme,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text = text.into();
    move |_w, cx| {
        let t = text.clone();
        cx.new(|_| LexTooltip { text: t, theme }).into()
    }
}
