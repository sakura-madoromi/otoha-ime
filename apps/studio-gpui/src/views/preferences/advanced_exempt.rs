//! 高级隐私选项的「隐私直通应用」与「仅排除统计应用」芯片列表行渲染器。

use gpui::{
    Context, Div, FontWeight, ParentElement, StatefulInteractiveElement, Styled, div,
    prelude::FluentBuilder, px,
};
use otoha_fluent_widgets::{
    ButtonVariant, FluentTextInput, FluentTheme, IconName, button_with_icon, icon_button, mono_text,
};

use crate::data::{ExtendedConfigPatch, StudioActionExt};
use crate::shell::StudioAppShell;

use super::state::submit_excluded_app;

/// 渲染平铺式应用豁免芯片列表与新增输入行。
#[allow(clippy::too_many_arguments)]
pub(super) fn render_app_list_row(
    id_prefix: &'static str,
    title: &'static str,
    subtitle: &'static str,
    input: gpui::Entity<FluentTextInput>,
    items: Vec<String>,
    online: bool,
    is_stats_only: bool,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let raw_val = input.read(cx).text().trim().to_owned();
    let can_add = online
        && !raw_val.is_empty()
        && raw_val.len() <= 128
        && !raw_val.chars().any(char::is_control);

    let mut chips = div().w_full().min_w_0().flex().flex_wrap().gap(px(6.0));
    for (idx, app) in items.iter().enumerate() {
        let mut next_items = items.clone();
        next_items.remove(idx);
        chips = chips.child(
            div()
                .h(px(26.0))
                .pl(px(10.0))
                .pr(px(4.0))
                .rounded(px(999.0))
                .bg(theme.bg_panel)
                .border_1()
                .border_color(theme.border)
                .flex()
                .items_center()
                .gap(px(4.0))
                .child(mono_text(theme).text_size(px(11.5)).text_color(theme.text).child(app.clone()))
                .child(
                    icon_button(
                        format!("{id_prefix}-rm-{idx}"),
                        IconName::X,
                        ButtonVariant::Ghost,
                        theme,
                    )
                    .size(px(20.0))
                    .when(!online, |b| b.opacity(0.45))
                    .when(online, |b| {
                        b.on_click(cx.listener(move |this, _ev, _w, cx| {
                            let patch = if is_stats_only {
                                ExtendedConfigPatch::StatsExcludedApps(next_items.clone())
                            } else {
                                ExtendedConfigPatch::ExcludedApps(next_items.clone())
                            };
                            this.controller().dispatch_ext(StudioActionExt::PatchConfig(patch));
                            cx.notify();
                        }))
                    }),
                ),
        );
    }

    let input_for_add = input.clone();
    div()
        .w_full()
        .min_w_0()
        .py(px(11.0))
        .border_t_1()
        .border_color(theme.border_subtle)
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.text)
                        .child(title),
                )
                .child(div().text_size(px(11.5)).text_color(theme.text_muted).child(subtitle)),
        )
        .when(!items.is_empty(), |d| d.child(chips))
        .child(
            div()
                .w_full()
                .max_w(px(420.0))
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(div().flex_1().min_w(px(180.0)).child(input))
                .child(
                    button_with_icon(
                        format!("{id_prefix}-add"),
                        IconName::Plus,
                        "添加",
                        ButtonVariant::Secondary,
                        theme,
                    )
                    .h(px(30.0))
                    .when(!can_add, |b| b.opacity(0.45))
                    .when(can_add, |b| {
                        b.on_click(cx.listener(move |this, _ev, _w, cx| {
                            let val = input_for_add.read(cx).text().to_owned();
                            submit_excluded_app(this, input_for_add.clone(), &val, is_stats_only, cx);
                        }))
                    }),
                ),
        )
}
