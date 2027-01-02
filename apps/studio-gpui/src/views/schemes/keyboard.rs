//! 交互式 ANSI 双拼键位图谱与全拼三列指南（1:1 对齐 `DoublePinyinKeyboard.vue`）。

use gpui::prelude::FluentBuilder;
use gpui::{
    Context, Div, FontWeight, ParentElement, StatefulInteractiveElement, Styled, div, px,
};
use otoha_fluent_widgets::{
    BadgeTone, FluentTheme, keycap_button, mono_text, panel_surface, status_badge,
};

use crate::data::{KeyCapMeta, SchemeSummary};
use crate::shell::StudioAppShell;

const ROW_1: [&str; 10] = ["q", "w", "e", "r", "t", "y", "u", "i", "o", "p"];
const ROW_2_BASE: [&str; 9] = ["a", "s", "d", "f", "g", "h", "j", "k", "l"];
const ROW_2_SEMI: [&str; 10] = ["a", "s", "d", "f", "g", "h", "j", "k", "l", ";"];
const ROW_3: [&str; 7] = ["z", "x", "c", "v", "b", "n", "m"];

fn is_special_initial(initial: &str) -> bool {
    matches!(initial, "zh" | "ch" | "sh")
}

/// 渲染输入方案对应的双拼键位图谱或全拼三列指南。
pub(super) fn render_keyboard_panel(
    scheme: &SchemeSummary,
    selected_key: &str,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let lookup = |k: &str| -> Option<&KeyCapMeta> {
        scheme.keymap.iter().find(|m| m.key.eq_ignore_ascii_case(k))
    };

    let mut header_left = div().min_w_0().flex().flex_wrap().items_center().gap(px(10.0)).child(
        div()
            .text_size(px(13.5))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(theme.text)
            .child(format!("{} · 键位图谱", scheme.name)),
    );
    if scheme.uses_semicolon {
        let semi_finals = lookup(";")
            .filter(|m| !m.finals.is_empty())
            .map(|m| m.finals.join(" / "))
            .unwrap_or_else(|| "韵母".to_owned());
        header_left = header_left.child(status_badge(
            format!("; = {semi_finals}"),
            BadgeTone::Warning,
            false,
            theme,
        ));
    }

    let legend = div()
        .flex()
        .items_center()
        .gap(px(14.0))
        .text_size(px(11.5))
        .text_color(theme.text_muted)
        .child(
            div().flex().items_center().gap(px(6.0))
                .child(div().size(px(8.0)).rounded_full().bg(theme.signal))
                .child("zh / ch / sh"),
        )
        .child(
            div().flex().items_center().gap(px(6.0))
                .child(div().size(px(8.0)).rounded_full().bg(theme.primary))
                .child("韵母"),
        );

    let panel = panel_surface(theme)
        .w_full()
        .min_w_0()
        .overflow_hidden()
        .flex()
        .flex_col()
        .child(
            div()
                .w_full()
                .min_w_0()
                .px(px(16.0))
                .py(px(12.0))
                .border_b_1()
                .border_color(theme.border_subtle)
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(header_left)
                .when(scheme.kind != "full_pinyin", |d| d.child(legend)),
        );

    if scheme.kind == "full_pinyin" || scheme.keymap.is_empty() {
        return panel.child(render_full_pinyin_guide(scheme, theme));
    }

    let row2_keys: &[&str] = if scheme.uses_semicolon { &ROW_2_SEMI } else { &ROW_2_BASE };
    let rows = div()
        .w_full()
        .min_w_0()
        .p(px(16.0))
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(render_key_row(&ROW_1, 10, 0.0, 0.0, &lookup, selected_key, theme, cx))
        .child(render_key_row(
            row2_keys,
            if scheme.uses_semicolon { 10 } else { 9 },
            16.0,
            if scheme.uses_semicolon { 0.0 } else { 20.0 },
            &lookup,
            selected_key,
            theme,
            cx,
        ))
        .child(render_key_row(&ROW_3, 7, 40.0, 56.0, &lookup, selected_key, theme, cx));

    let zero_hint = if scheme.zero_initial_hint.trim().is_empty() {
        "标准双拼零声母".to_owned()
    } else {
        scheme.zero_initial_hint.clone()
    };

    let mut footer = div()
        .w_full()
        .min_w_0()
        .px(px(16.0))
        .py(px(10.0))
        .border_t_1()
        .border_color(theme.border_subtle)
        .bg(theme.bg_sunken.opacity(0.45))
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .text_size(px(11.5))
        .child(
            div().flex().flex_wrap().items_center().gap(px(4.0))
                .child(div().font_weight(FontWeight::MEDIUM).text_color(theme.text_muted).child("零声母规则："))
                .child(div().text_color(theme.text_secondary).child(zero_hint)),
        );

    if let Some(cap) = lookup(selected_key) {
        let init = if cap.initial.is_empty() { "-" } else { cap.initial.as_str() };
        let fins = if cap.finals.is_empty() { "-".to_owned() } else { cap.finals.join("/") };
        footer = footer.child(
            div().flex().items_center().gap(px(4.0))
                .child(mono_text(theme).text_size(px(11.5)).text_color(theme.text_muted).child("键位 ["))
                .child(mono_text(theme).text_size(px(11.5)).font_weight(FontWeight::BOLD).text_color(theme.primary).child(cap.key.to_ascii_uppercase()))
                .child(mono_text(theme).text_size(px(11.5)).text_color(theme.text).child(format!("] · 声母={init} · 韵母=")))
                .child(mono_text(theme).text_size(px(11.5)).text_color(theme.primary).child(fins)),
        );
    }

    panel.child(rows).child(footer)
}

fn render_full_pinyin_guide(scheme: &SchemeSummary, theme: &FluentTheme) -> Div {
    let desc = scheme.description.replace('`', "");
    let guide_cell = |title: &str, body: Div| {
        div()
            .min_w_0()
            .px(px(16.0))
            .py(px(12.0))
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(div().text_size(px(11.0)).font_weight(FontWeight::MEDIUM).text_color(theme.text_muted).child(title.to_owned()))
            .child(body)
    };

    div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .child(
            div()
                .px(px(16.0))
                .py(px(12.0))
                .border_b_1()
                .border_color(theme.border_subtle)
                .text_size(px(12.0))
                .text_color(theme.text_secondary)
                .child(desc),
        )
        .child(
            div()
                .w_full()
                .min_w_0()
                .grid()
                .grid_cols(3)
                .child(
                    guide_cell(
                        "切分策略",
                        div().text_size(px(12.0)).text_color(theme.text).child("多路径动态规划切分 + 简拼前缀补全"),
                    )
                    .border_r_1()
                    .border_color(theme.border_subtle),
                )
                .child(
                    guide_cell(
                        "ü 键映射",
                        div().flex().flex_wrap().items_center().gap(px(4.0)).text_size(px(12.0)).text_color(theme.text)
                            .child("支持")
                            .child(mono_text(theme).text_size(px(12.0)).text_color(theme.primary).child("v"))
                            .child("替代 ü（如 nv / lv）"),
                    )
                    .border_r_1()
                    .border_color(theme.border_subtle),
                )
                .child(guide_cell(
                    "手动分隔符",
                    div().flex().flex_wrap().items_center().gap(px(4.0)).text_size(px(12.0)).text_color(theme.text)
                        .child("单引号")
                        .child(mono_text(theme).text_size(px(12.0)).text_color(theme.primary).child("'"))
                        .child("手动分隔歧义音节（xi'an）"),
                )),
        )
}

#[allow(clippy::too_many_arguments)]
fn render_key_row<'a>(
    keys: &[&str],
    cols: u16,
    pl_px: f32,
    pr_px: f32,
    lookup: &impl Fn(&str) -> Option<&'a KeyCapMeta>,
    selected_key: &str,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let mut row = div().w_full().min_w_0().grid().grid_cols(cols).gap(px(6.0)).pl(px(pl_px)).pr(px(pr_px));

    for &k in keys {
        let is_semi = k == ";";
        let active = selected_key.eq_ignore_ascii_case(k);
        let meta = lookup(k);
        let initial = meta.map(|m| m.initial.as_str()).unwrap_or("");
        let finals = meta.map(|m| m.finals.as_slice()).unwrap_or(&[]);
        let (key_hover, key_click) = (k.to_owned(), k.to_owned());

        let init_color = if is_special_initial(initial) { theme.signal } else { theme.text_muted };
        let final_color = if is_semi { theme.warning } else { theme.primary };

        let mut finals_box = div().w_full().min_w_0().mt(px(4.0)).flex().flex_wrap().gap_x(px(4.0)).gap_y(px(2.0));
        for fin in finals {
            finals_box = finals_box.child(
                div().text_size(px(11.0)).font_weight(FontWeight::MEDIUM).text_color(final_color).child(fin.clone()),
            );
        }

        let mut top_row = div().w_full().min_w_0().flex().items_baseline().justify_between().gap(px(4.0)).child(
            mono_text(theme).text_size(px(12.0)).font_weight(FontWeight::BOLD).text_color(theme.text).child(k.to_ascii_uppercase()),
        );
        if !initial.is_empty() {
            top_row = top_row.child(
                div().text_size(px(11.0)).font_weight(FontWeight::SEMIBOLD).text_color(init_color).child(initial.to_owned()),
            );
        }

        row = row.child(
            keycap_button(format!("keycap-{k}"), active, is_semi, theme)
                .min_h(px(58.0))
                .on_hover(cx.listener(move |this, hovered: &bool, _w, cx| {
                    if *hovered {
                        this.controller().select_keycap(key_hover.clone());
                        cx.notify();
                    }
                }))
                .on_click(cx.listener(move |this, _ev, _w, cx| {
                    this.controller().select_keycap(key_click.clone());
                    cx.notify();
                }))
                .child(top_row)
                .child(finals_box),
        );
    }
    row
}
