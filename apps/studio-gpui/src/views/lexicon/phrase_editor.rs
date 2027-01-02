//! 词库页自定义短语行内编辑器与批量导入面板。

use gpui::{
    AppContext, Context, Div, Entity, ParentElement, StatefulInteractiveElement, Styled, div, px,
};
use otoha_fluent_widgets::{ButtonVariant, FluentTextInput, FluentTheme, button, panel_surface};

use super::LexiconViewState;
use crate::data::{FullUserPhraseEntry, StudioAction, StudioActionExt};
use crate::shell::StudioAppShell;

pub(super) fn render_batch_import_panel(
    online: bool,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let batch_input = ensure_input(
        cx,
        |s| &mut s.batch_input,
        "粘贴编码<Tab>短语（支持 Rime/搜狗格式，多行分号或换行分隔）",
        *theme,
    );
    let input_merge = batch_input.clone();
    let input_replace = batch_input.clone();

    panel_surface(theme)
        .w_full().min_w_0().p(px(14.0)).flex().flex_col().gap(px(8.0))
        .child(batch_input)
        .child(
            div().flex().flex_wrap().items_center().justify_end().gap(px(8.0))
                .child(button("lex-batch-replace", "覆盖导入", ButtonVariant::Danger, theme).h(px(28.0)).on_click(
                    cx.listener(move |this, _ev, _w, cx| {
                        let raw = input_replace.read(cx).text().to_owned();
                        if online && !raw.trim().is_empty() {
                            this.controller().dispatch(StudioAction::Ext(Box::new(
                                StudioActionExt::ImportUserPhrasesText { raw_text: raw, merge: false },
                            )));
                            input_replace.update(cx, |i, cx| i.set_text("", cx));
                            cx.notify();
                        }
                    }),
                ))
                .child(button("lex-batch-merge", "合并导入", ButtonVariant::Primary, theme).h(px(28.0)).on_click(
                    cx.listener(move |this, _ev, _w, cx| {
                        let raw = input_merge.read(cx).text().to_owned();
                        if online && !raw.trim().is_empty() {
                            this.controller().dispatch(StudioAction::Ext(Box::new(
                                StudioActionExt::ImportUserPhrasesText { raw_text: raw, merge: true },
                            )));
                            input_merge.update(cx, |i, cx| i.set_text("", cx));
                            cx.notify();
                        }
                    }),
                )),
        )
}

pub(super) fn render_inline_editor(
    idx: usize,
    online: bool,
    phrases: &[FullUserPhraseEntry],
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let ci = ensure_input(cx, |s| &mut s.edit_code_input, "编码", *theme);
    let ti = ensure_input(cx, |s| &mut s.edit_text_input, "正文", *theme);
    let wi = ensure_input(cx, |s| &mut s.edit_weight_input, "权重", *theme);
    let si = ensure_input(cx, |s| &mut s.edit_scheme_input, "方案过滤", *theme);
    let (ci_s, ti_s, wi_s, si_s) = (ci.clone(), ti.clone(), wi.clone(), si.clone());
    let next_base = phrases.to_vec();

    div()
        .w_full().min_w_0().flex().flex_wrap().items_center().gap(px(6.0))
        .child(div().w(px(96.0)).child(ci))
        .child(div().flex_1().min_w(px(140.0)).child(ti))
        .child(div().w(px(72.0)).child(wi))
        .child(div().w(px(108.0)).child(si))
        .child(button(format!("lex-save-{idx}"), "保存", ButtonVariant::Primary, theme).h(px(26.0)).on_click(
            cx.listener(move |this, _ev, _w, cx| {
                if !online {
                    return;
                }
                let mut next = next_base.clone();
                if let Some(item) = next.get_mut(idx) {
                    item.code = ci_s.read(cx).text().trim().to_owned();
                    item.text = ti_s.read(cx).text().trim().to_owned();
                    item.weight = wi_s.read(cx).text().trim().parse::<i32>().unwrap_or(100);
                    item.scheme_filter = si_s.read(cx).text().trim().to_owned();
                }
                this.controller().dispatch(StudioAction::Ext(Box::new(
                    StudioActionExt::SaveFullUserPhrases(next),
                )));
                cx.default_global::<LexiconViewState>().editing_idx = None;
                cx.notify();
            }),
        ))
        .child(button(format!("lex-cancel-{idx}"), "取消", ButtonVariant::Ghost, theme).h(px(26.0)).on_click(
            cx.listener(|_this, _ev, _w, cx| {
                cx.default_global::<LexiconViewState>().editing_idx = None;
                cx.notify();
            }),
        ))
}

pub(super) fn ensure_input(
    cx: &mut Context<StudioAppShell>,
    slot: fn(&mut LexiconViewState) -> &mut Option<Entity<FluentTextInput>>,
    placeholder: &str,
    theme: FluentTheme,
) -> Entity<FluentTextInput> {
    if let Some(existing) = slot(cx.default_global::<LexiconViewState>()).clone() {
        existing.update(cx, |i, cx| i.set_theme(theme, cx));
        return existing;
    }
    let placeholder = placeholder.to_owned();
    let created = cx.new(|cx| FluentTextInput::new(placeholder, theme, cx));
    *slot(cx.default_global::<LexiconViewState>()) = Some(created.clone());
    created
}
