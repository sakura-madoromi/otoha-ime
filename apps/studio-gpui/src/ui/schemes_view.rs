//! 控制面风格输入方案与双拼键帽图谱视图（`SchemesView`）。
//!
//! 完整对齐旧版输入方案能力：
//! - 方案选择卡片（全拼、小鹤、自然码、微软、自定义双拼）一键热切；
//! - 响应式交互式 ANSI 三行双拼键帽图谱与点击明细凹槽；
//! - 全拼简码/混拼、V2.1 1-edit 纠错、V2.1 11 组模糊音折叠区（`pinyin_options`）；
//! - 自定义双拼快捷入口 + 完整 27 键编辑器弹窗（`keymap_modal`）。

#[path = "schemes_view/keymap_modal.rs"]
pub(super) mod keymap_modal;
#[path = "schemes_view/pinyin_options.rs"]
mod pinyin_options;

use gpui::{
    Context, Div, FontWeight, InteractiveElement, ParentElement, StatefulInteractiveElement,
    Styled, div, px,
};
use otoha_fluent::{
    BadgeTone, ButtonVariant, FluentTheme, button, keycap_surface, mono_text, page_header,
    panel_interactive, panel_surface, status_badge, sunken_well,
};

use crate::state::{KeyCapMeta, SchemeSummary, StudioAction};
use crate::ui::StudioAppShell;

const ROW_1: [&str; 10] = ["q", "w", "e", "r", "t", "y", "u", "i", "o", "p"];
const ROW_2: [&str; 10] = ["a", "s", "d", "f", "g", "h", "j", "k", "l", ";"];
const ROW_3: [&str; 7] = ["z", "x", "c", "v", "b", "n", "m"];

/// 渲染输入方案选择、双拼键帽图谱、模糊音与自定义键位视图。
pub fn render(shell: &StudioAppShell, theme: &FluentTheme, cx: &mut Context<StudioAppShell>) -> Div {
    let (online, active_id, schemes, selected_key, ext) = shell.controller().with_state(|s| {
        (
            s.snapshot.runtime_online,
            s.snapshot.config.input_scheme.clone(),
            s.snapshot.schemes.clone(),
            s.selected_keycap.clone().unwrap_or_else(|| "u".to_owned()),
            s.snapshot.config.extended.clone(),
        )
    });
    let fuzzy_expanded = shell.schemes_fuzzy_expanded();

    let active_scheme = schemes
        .iter()
        .find(|s| s.id == active_id)
        .or_else(|| schemes.first())
        .cloned();

    let mut scheme_grid = div().w_full().min_w_0().flex().flex_wrap().gap(px(10.0));
    for (idx, scheme) in schemes.iter().enumerate() {
        let is_active = scheme.id == active_id;
        let sid = scheme.id.clone();
        let card = if is_active {
            panel_surface(theme).border_color(theme.primary)
        } else {
            panel_interactive(theme)
        };
        scheme_grid = scheme_grid.child(
            card.id(format!("scheme-card-{idx}"))
                .flex_1()
                .min_w(px(200.0))
                .p(px(14.0))
                .flex()
                .flex_col()
                .gap(px(6.0))
                .on_click(cx.listener(move |this, _ev, _w, cx| {
                    if online && !is_active {
                        this.controller().dispatch(StudioAction::SetInputScheme(sid.clone()));
                        cx.notify();
                    }
                }))
                .child(
                    div()
                        .w_full()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(6.0))
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_size(px(13.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text)
                                .child(scheme.name.clone()),
                        )
                        .child(status_badge(
                            if is_active {
                                "使用中"
                            } else if scheme.kind == "full_pinyin" {
                                "全拼"
                            } else {
                                "双拼"
                            },
                            if is_active { BadgeTone::Signal } else { BadgeTone::Neutral },
                            is_active,
                            theme,
                        )),
                )
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(theme.text_muted)
                        .child(scheme.description.clone()),
                ),
        );
    }

    let mut page = div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(20.0))
        .child(page_header(
            "输入方案",
            Some("热切全拼或双拼布局，配置简拼、纠错、11 组模糊音及完整自定义双拼".into()),
            None,
            None,
            theme,
        ))
        .child(scheme_grid);

    if let Some(scheme) = active_scheme {
        page = page.child(render_keyboard_panel(&scheme, &selected_key, theme, cx));
    }

    page.child(pinyin_options::render_pinyin_options(online, &ext, fuzzy_expanded, theme, cx))
        .child(render_custom_editor(shell, online, theme, cx))
}

fn render_keyboard_panel(
    scheme: &SchemeSummary,
    selected_key: &str,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let mut panel = panel_surface(theme)
        .w_full()
        .min_w_0()
        .p(px(18.0))
        .flex()
        .flex_col()
        .gap(px(14.0))
        .child(
            div()
                .w_full()
                .min_w_0()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(10.0))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(14.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text)
                        .child(format!("{} · 键位图谱", scheme.name)),
                )
                .child(status_badge(
                    if scheme.uses_semicolon { "含分号键 ;" } else { "26 键布局" },
                    BadgeTone::Info,
                    false,
                    theme,
                )),
        );

    if scheme.keymap.is_empty() {
        return panel.child(
            sunken_well(theme)
                .text_size(px(12.5))
                .text_color(theme.text_secondary)
                .child("当前处于全拼模式；切换任一双拼方案后将在此展示完整 ANSI 键帽映射图。"),
        );
    }

    let lookup = |k: &str| -> Option<&KeyCapMeta> { scheme.keymap.iter().find(|m| m.key == k) };
    let row2_keys: Vec<&str> = if scheme.uses_semicolon { ROW_2.to_vec() } else { ROW_2[..9].to_vec() };

    panel = panel
        .child(render_key_row(&ROW_1, 0.0, &lookup, selected_key, theme, cx))
        .child(render_key_row(&row2_keys, 14.0, &lookup, selected_key, theme, cx))
        .child(render_key_row(&ROW_3, 28.0, &lookup, selected_key, theme, cx));

    let detail = if let Some(cap) = lookup(selected_key) {
        let init_text = if cap.initial.is_empty() { "无独立声母" } else { &cap.initial };
        let fin_text = if cap.finals.is_empty() { "无韵母映射".to_owned() } else { cap.finals.join(" / ") };
        format!("按键 [{}]  ·  声母：{}  ·  韵母：{}", cap.key.to_ascii_uppercase(), init_text, fin_text)
    } else {
        "点击上方任意键帽查看其对应的声母与韵母编码。".to_owned()
    };

    panel.child(
        sunken_well(theme)
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(mono_text(theme).text_size(px(12.5)).font_weight(FontWeight::MEDIUM).text_color(theme.text).child(detail))
            .child(div().text_size(px(11.5)).text_color(theme.text_muted).child(scheme.zero_initial_hint.clone())),
    )
}

fn render_key_row<'a>(
    keys: &[&str],
    indent_px: f32,
    lookup: &impl Fn(&str) -> Option<&'a KeyCapMeta>,
    selected_key: &str,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let mut row = div().w_full().min_w_0().flex().items_center().gap(px(6.0)).pl(px(indent_px));
    for &k in keys {
        let active = k == selected_key;
        let meta = lookup(k);
        let init_label = meta.map(|m| m.initial.as_str()).filter(|s| !s.is_empty() && *s != k).unwrap_or("");
        let finals_label = meta.map(|m| m.finals.join(" ")).unwrap_or_default();
        let key_owned = k.to_owned();

        row = row.child(
            keycap_surface(theme, active)
                .id(format!("keycap-{k}"))
                .flex_1()
                .min_w_0()
                .max_w(px(74.0))
                .overflow_hidden()
                .h(px(52.0))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _ev, _w, cx| {
                    this.controller().select_keycap(key_owned.clone());
                    cx.notify();
                }))
                .child(
                    div()
                        .w_full()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(mono_text(theme).text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).child(k.to_ascii_uppercase()))
                        .child(mono_text(theme).text_size(px(10.5)).font_weight(FontWeight::MEDIUM).text_color(theme.primary).child(init_label.to_owned())),
                )
                .child(div().w_full().min_w_0().truncate().text_size(px(10.5)).text_color(theme.text_muted).child(finals_label)),
        );
    }
    row
}

fn render_custom_editor(
    shell: &StudioAppShell,
    online: bool,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    panel_surface(theme)
        .w_full()
        .min_w_0()
        .p(px(16.0))
        .flex()
        .flex_col()
        .gap(px(10.0))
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
                        .gap(px(2.0))
                        .child(div().text_size(px(13.0)).font_weight(FontWeight::SEMIBOLD).text_color(theme.text).child("自定义双拼方案"))
                        .child(div().text_size(px(11.5)).text_color(theme.text_muted).child("快速修改 sh / ch / zh 三声母键，或打开完整编辑器导入模板并编辑全部 27 键韵母映射。")),
                )
                .child(
                    button("scheme-open-full-modal", "打开完整双拼编辑器", ButtonVariant::Primary, theme)
                        .on_click(cx.listener(|this, _ev, _w, cx| {
                            this.open_custom_keymap_modal(cx);
                        })),
                ),
        )
        .child(
            div()
                .w_full()
                .min_w_0()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(8.0))
                .child(div().flex_1().min_w(px(180.0)).max_w(px(260.0)).child(shell.custom_scheme_input().clone()))
                .child(
                    button("scheme-save-custom", "快速应用 sh/ch/zh", ButtonVariant::Secondary, theme)
                        .on_click(cx.listener(move |this, _ev, _w, cx| {
                            if !online {
                                return;
                            }
                            let chars: Vec<char> = this.custom_scheme_input().read(cx).text().trim().to_ascii_lowercase().chars().collect();
                            if chars.len() == 3 {
                                this.controller().dispatch(StudioAction::SaveCustomKeymap {
                                    sh_key: chars[0].to_string(),
                                    ch_key: chars[1].to_string(),
                                    zh_key: chars[2].to_string(),
                                });
                                cx.notify();
                            }
                        })),
                ),
        )
}
