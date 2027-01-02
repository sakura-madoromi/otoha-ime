//! 推理引擎 OMP 官方在线模型库列表渲染器。

use gpui::{
    Context, Div, FontWeight, IntoElement, ParentElement, StatefulInteractiveElement, Styled, div,
    px,
};
use otoha_fluent_widgets::{BadgeTone, ButtonVariant, FluentTheme, button, panel_surface, status_badge, sunken_well};

use crate::data::{ModelSummary, OnlineModelEntry, StudioAction, StudioActionExt};
use crate::shell::StudioAppShell;

pub(super) fn render_online_model_list(
    heading: &str,
    entries: &[&OnlineModelEntry],
    installed: &[ModelSummary],
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let mut box_div = panel_surface(theme)
        .w_full()
        .min_w_0()
        .p(px(14.0))
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(
            div()
                .text_size(px(13.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text)
                .child(heading.to_owned()),
        );
    for (idx, item) in entries.iter().enumerate() {
        let is_installed = installed.iter().any(|m| m.id == item.model_id);
        let dl_id = item.model_id.clone();
        let size_mib = item.size_bytes as f64 / (1024.0 * 1024.0);
        let action = if is_installed {
            status_badge("已安装", BadgeTone::Signal, true, theme).into_any_element()
        } else if !item.compatible {
            status_badge("不兼容", BadgeTone::Error, false, theme).into_any_element()
        } else {
            button(format!("online-model-dl-{heading}-{idx}"), "下载并切换", ButtonVariant::Primary, theme)
                .h(px(28.0))
                .on_click(cx.listener(move |this, _ev, _w, cx| {
                    this.controller().dispatch(StudioAction::Ext(Box::new(
                        StudioActionExt::DownloadOnlineModel(dl_id.clone()),
                    )));
                    cx.notify();
                }))
                .into_any_element()
        };
        box_div = box_div.child(
            sunken_well(theme)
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
                                .gap(px(6.0))
                                .child(div().text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).text_color(theme.text).child(item.display_name.clone()))
                                .child(status_badge(format!("v{}", item.version), BadgeTone::Neutral, false, theme))
                                .child(status_badge(format!("{size_mib:.0} MiB"), BadgeTone::Info, false, theme))
                                .child(if item.preferred {
                                    status_badge("推荐", BadgeTone::Primary, true, theme)
                                } else {
                                    status_badge(item.track.clone(), BadgeTone::Neutral, false, theme)
                                }),
                        )
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(theme.text_muted)
                                .child(if item.summary.is_empty() { item.model_id.clone() } else { item.summary.clone() }),
                        ),
                )
                .child(div().flex_shrink_0().child(action)),
        );
    }
    box_div
}
