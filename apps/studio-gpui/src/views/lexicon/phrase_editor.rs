//! 词库页自定义短语新建/行内编辑表单（含校验与全 9 方案选择）及 Rime/搜狗多行批量导入弹窗。

use gpui::{
    AppContext, Context, Div, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, px,
};
use otoha_fluent_widgets::{
    ButtonVariant, FluentTextInput, FluentTheme, IconName, ModalOptions, button, button_with_icon,
    icon, modal_dialog_with_options, mono_text,
};

use super::LexiconViewState;
use crate::data::{FullUserPhraseEntry, StudioActionExt, validate_user_phrase};
use crate::shell::{StudioAppShell, lock_overlay_scroll};

/// 全部 10 项生效方案过滤选项（`all` + 9 套拼音方案）。
pub(super) const SCHEME_FILTER_OPTIONS: &[(&str, &str)] = &[
    ("all", "全部方案"),
    ("full_pinyin", "全拼"),
    ("flypy", "小鹤双拼"),
    ("zrm", "自然码"),
    ("mspy", "微软双拼"),
    ("sogou", "搜狗双拼"),
    ("abc", "智能 ABC"),
    ("ziguang", "紫光双拼"),
    ("jiajia", "拼音加加"),
    ("custom", "自定义双拼"),
];

pub(super) fn ensure_weight_input(
    theme: FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Entity<FluentTextInput> {
    if let Some(existing) = cx.default_global::<LexiconViewState>().editor_weight_input.clone() {
        return existing;
    }
    let created = cx.new(|cx| FluentTextInput::with_value("100", "权重 (0–9999)", theme, cx));
    cx.default_global::<LexiconViewState>().editor_weight_input = Some(created.clone());
    created
}

pub(super) fn render_phrase_form(
    shell: &StudioAppShell,
    online: bool,
    phrases: &[FullUserPhraseEntry],
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let weight_input = ensure_weight_input(*theme, cx);
    let (editing_idx, selected_scheme, err_msg) = {
        let st = cx.default_global::<LexiconViewState>();
        (st.editing_idx, st.editor_scheme.clone(), st.editor_error.clone())
    };

    let code_empty = shell.phrase_code_input().read(cx).text().trim().is_empty();
    let text_empty = shell.phrase_text_input().read(cx).text().trim().is_empty();
    let can_save = online && !code_empty && !text_empty;

    let phrases_base = phrases.to_vec();
    let weight_ref = weight_input.clone();
    let mut save_btn = button("lex-form-submit", if editing_idx.is_some() { "保存修改" } else { "添加" }, ButtonVariant::Primary, theme).h(px(28.0));
    if !can_save {
        save_btn = save_btn.opacity(0.45);
    } else {
        save_btn = save_btn.on_click(cx.listener(move |this, _ev, _w, cx| {
            let raw_code = this.phrase_code_input().read(cx).text().to_owned();
            let raw_text = this.phrase_text_input().read(cx).text().to_owned();
            let (norm_code, norm_text) = match validate_user_phrase(&raw_code, &raw_text) {
                Ok(pair) => pair,
                Err(err) => {
                    cx.default_global::<LexiconViewState>().editor_error = Some(err.to_string());
                    cx.notify();
                    return;
                }
            };
            let weight = weight_ref.read(cx).text().trim().parse::<i32>().unwrap_or(100).clamp(0, 9999);
            let scheme_val = {
                let s = cx.default_global::<LexiconViewState>().editor_scheme.clone();
                if s.is_empty() { "all".to_owned() } else { s }
            };
            let mut next = phrases_base.clone();
            if let Some(idx) = editing_idx && let Some(item) = next.get_mut(idx) {
                item.code = norm_code;
                item.text = norm_text;
                item.weight = weight;
                item.scheme_filter = scheme_val;
            } else {
                next.insert(0, FullUserPhraseEntry {
                    id: String::new(), code: norm_code, text: norm_text,
                    weight, scheme_filter: scheme_val, enabled: true,
                });
            }
            this.controller().dispatch_ext(StudioActionExt::SaveFullUserPhrases(next));
            this.phrase_code_input().update(cx, |i, cx| i.set_text("", cx));
            this.phrase_text_input().update(cx, |i, cx| i.set_text("", cx));
            let st = cx.default_global::<LexiconViewState>();
            st.editor_open = false;
            st.editing_idx = None;
            st.editor_error = None;
            cx.notify();
        }));
    }

    let mut scheme_picker = div().w_full().min_w_0().flex().flex_wrap().items_center().gap(px(5.0))
        .child(div().text_size(px(11.5)).text_color(theme.text_muted).mr(px(2.0)).child("生效方案："));
    for (id, label) in SCHEME_FILTER_OPTIONS {
        let active = selected_scheme == *id;
        let next_id = (*id).to_owned();
        let hover_bg = theme.hover_tint;
        let mut pill = div()
            .id(format!("lex-form-sf-{id}"))
            .px(px(8.0)).py(px(2.0)).rounded(px(999.0)).border_1()
            .text_size(px(11.0)).cursor_pointer()
            .on_click(cx.listener(move |_this, _ev, _w, cx| {
                cx.default_global::<LexiconViewState>().editor_scheme = next_id.clone();
                cx.notify();
            }))
            .child(*label);
        if active {
            pill = pill.bg(theme.primary_bg).border_color(theme.primary.opacity(0.5)).text_color(theme.primary).font_weight(FontWeight::MEDIUM);
        } else {
            pill = pill.bg(theme.bg_panel).border_color(theme.border_subtle).text_color(theme.text_secondary).hover(move |s| s.bg(hover_bg));
        }
        scheme_picker = scheme_picker.child(pill);
    }

    let fields = div()
        .w_full().min_w_0().flex().flex_wrap().items_center().gap(px(8.0))
        .child(
            div().w(px(140.0)).flex().flex_col().gap(px(3.0))
                .child(div().text_size(px(11.0)).text_color(theme.text_muted).child("触发编码"))
                .child(shell.phrase_code_input().clone()),
        )
        .child(
            div().flex_1().min_w(px(200.0)).flex().flex_col().gap(px(3.0))
                .child(div().text_size(px(11.0)).text_color(theme.text_muted).child("展开内容"))
                .child(shell.phrase_text_input().clone()),
        )
        .child(
            div().w(px(96.0)).flex().flex_col().gap(px(3.0))
                .child(div().text_size(px(11.0)).text_color(theme.text_muted).child("排序权重"))
                .child(weight_input),
        );

    let mut form = div()
        .w_full().min_w_0().border_b_1().border_color(theme.border_subtle)
        .bg(theme.bg_sunken.opacity(0.6)).px(px(16.0)).py(px(12.0))
        .flex().flex_col().gap(px(10.0))
        .child(fields)
        .child(scheme_picker);

    if let Some(msg) = err_msg {
        form = form.child(
            div().rounded(theme.radius.sm).border_1().border_color(theme.error.opacity(0.4))
                .bg(theme.error_bg).px(px(10.0)).py(px(6.0))
                .flex().items_center().gap(px(6.0)).text_size(px(11.5)).text_color(theme.error)
                .child(icon(IconName::AlertTriangle, px(13.0), theme.error))
                .child(msg),
        );
    }

    form.child(
        div().w_full().flex().items_center().justify_end().gap(px(8.0))
            .child(
                button("lex-form-cancel", "取消", ButtonVariant::Secondary, theme)
                    .h(px(28.0))
                    .on_click(cx.listener(|_this, _ev, _w, cx| {
                        let st = cx.default_global::<LexiconViewState>();
                        st.editor_open = false;
                        st.editing_idx = None;
                        st.editor_error = None;
                        cx.notify();
                    })),
            )
            .child(save_btn),
    )
}

pub(super) fn render_import_modal(
    online: bool,
    last_imported: Option<u64>,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let line_input = ensure_import_line_input(*theme, cx);
    let (raw_text, merge) = {
        let st = cx.default_global::<LexiconViewState>();
        (st.import_raw_text.clone(), st.import_merge)
    };
    let line_count = raw_text.lines().filter(|l| !l.trim().is_empty()).count();
    let preview: String = if raw_text.trim().is_empty() {
        "尚未粘贴词条。点击「从剪贴板粘贴多行词条」可直接无损导入 Rime（文本<Tab>编码<Tab>权重）或搜狗（addr,1=地址）多行格式。".to_owned()
    } else {
        let lines: Vec<&str> = raw_text.lines().take(6).collect();
        let mut s = lines.join("\n");
        if raw_text.lines().count() > 6 {
            s.push_str(&format!("\n… 共 {line_count} 行非空词条"));
        }
        s
    };

    let line_in_ref = line_input.clone();
    let checkbox = div()
        .id("lex-import-merge-cb")
        .cursor_pointer().flex().items_center().gap(px(7.0))
        .on_click(cx.listener(|_this, _ev, _w, cx| {
            let st = cx.default_global::<LexiconViewState>();
            st.import_merge = !st.import_merge;
            cx.notify();
        }))
        .child(
            div().size(px(14.0)).rounded(px(3.0)).border_1()
                .border_color(if merge { theme.primary } else { theme.border_strong })
                .bg(if merge { theme.primary } else { theme.bg_panel })
                .flex().items_center().justify_center()
                .child(icon(IconName::Check, px(10.0), if merge { theme.text_on_color } else { theme.bg_panel.opacity(0.0) })),
        )
        .child(div().text_size(px(12.0)).text_color(theme.text_secondary).child("合并到现有短语（取消勾选将覆盖现有短语）"));

    let mut body = div().w_full().min_w_0().flex().flex_col().gap(px(10.0))
        .child(
            div().w_full().flex().flex_wrap().items_center().justify_between().gap(px(8.0))
                .child(
                    button_with_icon("lex-imp-paste", IconName::Copy, "从剪贴板粘贴多行词条", ButtonVariant::Secondary, theme)
                        .h(px(28.0))
                        .on_click(cx.listener(|_this, _ev, _w, cx| {
                            if let Some(item) = cx.read_from_clipboard()
                                && let Some(text) = item.text()
                            {
                                cx.default_global::<LexiconViewState>().import_raw_text = text.to_string();
                                cx.notify();
                            }
                        })),
                )
                .child(
                    div().flex().items_center().gap(px(8.0))
                        .child(mono_text(theme).text_size(px(11.5)).text_color(theme.text_muted).child(format!("已载入 {line_count} 行")))
                        .child(
                            button("lex-imp-clear", "清空", ButtonVariant::Ghost, theme).h(px(26.0))
                                .on_click(cx.listener(|_this, _ev, _w, cx| {
                                    cx.default_global::<LexiconViewState>().import_raw_text.clear();
                                    cx.notify();
                                })),
                        ),
                ),
        )
        .child(
            mono_text(theme).w_full().min_h(px(96.0)).max_h(px(160.0))
                .rounded(theme.radius.sm).border_1().border_color(theme.border)
                .bg(theme.bg_sunken).p(px(10.0)).text_size(px(11.5))
                .text_color(if raw_text.trim().is_empty() { theme.text_muted } else { theme.text })
                .child(preview),
        )
        .child(
            div().w_full().flex().items_center().gap(px(8.0))
                .child(div().flex_1().min_w_0().child(line_input))
                .child(
                    button("lex-imp-append", "追加一行", ButtonVariant::Secondary, theme).h(px(28.0))
                        .on_click(cx.listener(move |_this, _ev, _w, cx| {
                            let line = line_in_ref.read(cx).text().trim().to_owned();
                            if !line.is_empty() {
                                let st = cx.default_global::<LexiconViewState>();
                                if !st.import_raw_text.is_empty() && !st.import_raw_text.ends_with('\n') {
                                    st.import_raw_text.push('\n');
                                }
                                st.import_raw_text.push_str(&line);
                                line_in_ref.update(cx, |i, cx| i.set_text("", cx));
                                cx.notify();
                            }
                        })),
                ),
        )
        .child(checkbox);

    if let Some(cnt) = last_imported {
        body = body.child(
            div().text_size(px(11.5)).text_color(theme.signal).child(format!("最近一次导入成功：{cnt} 条短语")),
        );
    }

    let can_submit = online && !raw_text.trim().is_empty();
    let mut submit_btn = button("lex-imp-submit", "开始导入", ButtonVariant::Primary, theme).h(px(30.0));
    if !can_submit {
        submit_btn = submit_btn.opacity(0.45);
    } else {
        submit_btn = submit_btn.on_click(cx.listener(move |this, _ev, _w, cx| {
            this.controller().dispatch_ext(StudioActionExt::ImportUserPhrasesText {
                raw_text: raw_text.clone(),
                merge,
            });
            let st = cx.default_global::<LexiconViewState>();
            st.import_raw_text.clear();
            st.import_modal_open = false;
            cx.notify();
        }));
    }

    let footer = div().flex().items_center().gap(px(8.0))
        .child(
            button("lex-imp-cancel", "取消", ButtonVariant::Secondary, theme).h(px(30.0))
                .on_click(cx.listener(|_this, _ev, _w, cx| {
                    cx.default_global::<LexiconViewState>().import_modal_open = false;
                    cx.notify();
                })),
        )
        .child(submit_btn)
        .into_any_element();

    let shell_close = cx.entity().clone();
    lock_overlay_scroll(modal_dialog_with_options(
        "lex-import-modal",
        "批量导入自定义短语（Rime / 搜狗格式）",
        Some("支持 Tab 分隔（短语<Tab>编码<Tab>权重）与搜狗格式（编码,序号=短语）".into()),
        body.into_any_element(),
        Some(footer),
        ModalOptions::default().with_max_w(px(540.0)).with_close_button(true),
        theme,
        move |_w, cx| {
            cx.default_global::<LexiconViewState>().import_modal_open = false;
            shell_close.update(cx, |_s, cx| cx.notify());
        },
    ))
}

fn ensure_import_line_input(
    theme: FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Entity<FluentTextInput> {
    if let Some(existing) = cx.default_global::<LexiconViewState>().import_line_input.clone() {
        return existing;
    }
    let created = cx.new(|cx| FluentTextInput::new("单行手动追加：如 addr,1=上海市浦东新区…", theme, cx));
    cx.default_global::<LexiconViewState>().import_line_input = Some(created.clone());
    created
}
