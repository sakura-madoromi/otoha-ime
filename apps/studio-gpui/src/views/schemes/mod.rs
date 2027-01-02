//! 控制面风格输入方案与双拼键帽图谱视图（`SchemesView`）。
//!
//! 1:1 对齐旧版 `InputSchemesView.vue`：
//! - 顶栏 `#actions` 放置「自定义双拼键位」入口；
//! - 3 列独立方案卡片网格（含 `;` 警示徽标、选中绿勾圆点、自定义方案内联「编辑键位映射」）；
//! - 交互式 ANSI 双拼键帽图谱与全拼三列指南（`keyboard`）；
//! - 按 `is_full_pinyin` 与 `snapshot.supports_dag` 精准门控简拼、1-edit 纠错与 11 组模糊音（`pinyin_options`）；
//! - 完整 27 键自定义双拼编辑器弹窗（`keymap_modal`）。

mod keyboard;
pub(crate) mod keymap_modal;
mod keymap_sibilants;
mod pinyin_options;

use gpui::prelude::FluentBuilder;
use gpui::{
    Context, Div, FontWeight, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, px,
};
use otoha_fluent_widgets::{
    BadgeTone, ButtonVariant, FluentTheme, IconName, button_with_icon, icon, page_header,
    panel_interactive_card, panel_surface, status_badge,
};

use crate::data::StudioAction;
use crate::shell::StudioAppShell;

/// 渲染输入方案选择、双拼键帽图谱、模糊音与自定义键位视图。
pub fn render(shell: &StudioAppShell, theme: &FluentTheme, cx: &mut Context<StudioAppShell>) -> Div {
    let (online, supports_dag, active_id, schemes, selected_key, ext) =
        shell.controller().with_state(|s| {
            (
                s.snapshot.runtime_online,
                s.snapshot.supports_dag,
                s.snapshot.config.input_scheme.clone(),
                s.snapshot.schemes.clone(),
                s.selected_keycap.clone().unwrap_or_else(|| "u".to_owned()),
                s.snapshot.config.extended.clone(),
            )
        });
    let fuzzy_expanded = shell.schemes_fuzzy_expanded();
    let is_full_pinyin = active_id == "full_pinyin";

    let active_scheme = schemes
        .iter()
        .find(|s| s.id == active_id)
        .or_else(|| schemes.first())
        .cloned();

    let header_action = button_with_icon(
        "scheme-open-full-modal",
        IconName::Sliders,
        "自定义双拼键位",
        ButtonVariant::Secondary,
        theme,
    )
    .when(!online, |b| b.opacity(0.45))
    .on_click(cx.listener(move |this, _ev, _w, cx| {
        if online {
            this.open_custom_keymap_modal(cx);
        }
    }))
    .into_any_element();

    let mut page = div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(20.0))
        .child(page_header(
            "输入方案",
            Some("单击方案卡片即可即时生效，支持全拼、7 套主流双拼与自定义键位".into()),
            None,
            Some(header_action),
            theme,
        ));

    if schemes.is_empty() {
        page = page.child(
            panel_surface(theme)
                .w_full()
                .px(px(24.0))
                .py(px(40.0))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(12.5))
                .text_color(theme.text_muted)
                .child(if online {
                    "正在读取可用输入方案..."
                } else {
                    "本地推理服务离线，启动服务后可切换全拼与双拼方案"
                }),
        );
    } else {
        let mut scheme_grid = div().w_full().min_w_0().grid().grid_cols(3).gap(px(10.0));
        for (idx, scheme) in schemes.iter().enumerate() {
            let is_active = scheme.id == active_id;
            let is_custom = scheme.id == "custom";
            let sid = scheme.id.clone();
            let clean_desc = scheme.description.replace('`', "");

            let mut badges = div().flex_shrink_0().flex().items_center().gap(px(6.0));
            if scheme.uses_semicolon {
                badges = badges.child(status_badge("含 ; 键", BadgeTone::Warning, false, theme));
            }
            if is_active {
                badges = badges.child(
                    div()
                        .size(px(20.0))
                        .rounded_full()
                        .bg(theme.primary)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon(IconName::Check, px(12.0), theme.text_on_color)),
                );
            }

            let mut card = panel_interactive_card(format!("scheme-card-{idx}"), theme)
                .min_w_0()
                .p(px(15.0))
                .flex()
                .flex_col()
                .justify_between()
                .gap(px(8.0))
                .when(is_active, |c| {
                    c.border_color(theme.primary.opacity(0.55))
                        .bg(theme.primary_bg.opacity(0.55))
                })
                .when(!online, |c| c.opacity(0.55))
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
                        .flex_col()
                        .gap(px(6.0))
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
                                        .text_color(if is_active { theme.primary } else { theme.text })
                                        .child(scheme.name.clone()),
                                )
                                .child(badges),
                        )
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(theme.text_muted)
                                .child(clean_desc),
                        ),
                );

            if is_custom {
                card = card.child(
                    div().flex().items_center().child(
                        div()
                            .id("scheme-custom-edit-link")
                            .text_size(px(12.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.primary)
                            .cursor_pointer()
                            .when(!online, |d| d.opacity(0.45))
                            .on_click(cx.listener(move |this, _ev, _w, cx| {
                                cx.stop_propagation();
                                if online {
                                    this.open_custom_keymap_modal(cx);
                                }
                            }))
                            .child("编辑键位映射"),
                    ),
                );
            }
            scheme_grid = scheme_grid.child(card);
        }
        page = page.child(scheme_grid);
    }

    if let Some(scheme) = active_scheme {
        page = page.child(keyboard::render_keyboard_panel(&scheme, &selected_key, theme, cx));
    }

    page.child(pinyin_options::render_pinyin_options(
        online,
        is_full_pinyin,
        supports_dag,
        &ext,
        fuzzy_expanded,
        theme,
        cx,
    ))
}
