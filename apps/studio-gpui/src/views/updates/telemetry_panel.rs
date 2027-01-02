//! 更新中心「匿名心跳透明度」面板（`client_id` 展示、重置 ID 与 6 字段 JSON 载荷预览）。

use gpui::{
    ClipboardItem, Context, Div, FontWeight, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, px,
};
use otoha_fluent_widgets::{
    BadgeTone, ButtonVariant, FluentTheme, button, disclosure_section, panel_surface,
    status_badge, sunken_well,
};

use super::UpdatesViewState;
use crate::data::{StudioAction, StudioActionExt, UpdaterExtendedSummary};
use crate::shell::StudioAppShell;

pub(super) fn render_telemetry_panel(
    telemetry_enabled: bool,
    ext: &UpdaterExtendedSummary,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let open = cx.default_global::<UpdatesViewState>().payload_preview_open;
    let client_id_text = ext
        .client_id
        .as_deref()
        .unwrap_or("<关闭态不分配 ID>");

    let json_text = if let Some(p) = &ext.telemetry_preview {
        format!(
            "{{\n  \"client_id\": \"{}\",\n  \"os\": \"{}\",\n  \"arch\": \"{}\",\n  \"app_version\": \"{}\",\n  \"model_id\": \"{}\",\n  \"channel\": \"{}\"\n}}",
            p.client_id, p.os, p.arch, p.app_version, p.model_id, p.channel
        )
    } else {
        "{}".to_owned()
    };
    let copy_payload = json_text.clone();

    let preview_body = sunken_well(theme)
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(
            div()
                .font_family(theme.font_mono)
                .w_full()
                .min_w_0()
                .text_size(px(11.5))
                .text_color(theme.text_secondary)
                .child(json_text),
        )
        .child(
            div()
                .w_full()
                .flex()
                .justify_end()
                .child(
                    button("upd-copy-telemetry-json", "复制载荷 JSON", ButtonVariant::Ghost, theme)
                        .h(px(26.0))
                        .on_click(cx.listener(move |_this, _ev, _w, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(copy_payload.clone()));
                        })),
                ),
        );

    panel_surface(theme)
        .w_full()
        .min_w_0()
        .p(px(14.0))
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
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .text_size(px(13.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.text)
                                        .child("匿名活跃心跳标识（严格 6 字段白名单）"),
                                )
                                .child(status_badge(
                                    if telemetry_enabled { "已启用" } else { "已关闭" },
                                    if telemetry_enabled { BadgeTone::Signal } else { BadgeTone::Neutral },
                                    telemetry_enabled,
                                    theme,
                                )),
                        )
                        .child(
                            div()
                                .font_family(theme.font_mono)
                                .text_size(px(11.5))
                                .text_color(theme.text_muted)
                                .child(format!(
                                    "client_id: {client_id_text}{}",
                                    ext.last_telemetry_utc_day
                                        .as_deref()
                                        .map(|d| format!(" · 上次上报 {d}"))
                                        .unwrap_or_default()
                                )),
                        ),
                )
                .child(
                    button("upd-reset-cid", "重置匿名 ID", ButtonVariant::Secondary, theme)
                        .h(px(28.0))
                        .on_click(cx.listener(move |this, _ev, _w, cx| {
                            if telemetry_enabled {
                                this.controller().dispatch(StudioAction::Ext(Box::new(
                                    StudioActionExt::ResetTelemetryId,
                                )));
                                cx.notify();
                            }
                        })),
                ),
        )
        .child(disclosure_section(
            "upd-telemetry-preview-fold",
            "预览上报 JSON 载荷（零网络副作用）",
            Some("仅包含以下 6 个字段，绝不含任何拼音、文本或设备硬件序列号".into()),
            None,
            open,
            theme,
            |_w, cx| {
                let st = cx.default_global::<UpdatesViewState>();
                st.payload_preview_open = !st.payload_preview_open;
            },
            preview_body.into_any_element(),
        ))
}
