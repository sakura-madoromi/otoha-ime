//! 高级更新区内的「匿名活跃统计透明度」分割段落（嵌入式凹槽，零卡片嵌套）。

use gpui::prelude::FluentBuilder;
use gpui::{
    Context, Div, FontWeight, ParentElement, StatefulInteractiveElement, Styled, div, px,
};
use otoha_fluent_widgets::{
    ButtonVariant, FluentTheme, IconName, button_with_icon, mono_text, sunken_well, toggle_switch,
};

use super::copy_with_feedback;
use crate::data::{StudioActionExt, UpdaterExtendedSummary};
use crate::shell::StudioAppShell;

/// 渲染匿名统计开关、匿名 ID 凹槽（仅开启时显示「重置 ID」）与 6 字段 JSON 载荷预览。
pub(super) fn render_telemetry_section(
    online: bool,
    update_check_enabled: bool,
    telemetry_enabled: bool,
    ext: &UpdaterExtendedSummary,
    copied_key: Option<&str>,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let client_id_text = ext.client_id.as_deref().unwrap_or("未启用");
    let json_text = if let Some(p) = &ext.telemetry_preview {
        format!(
            "{{\n  \"client_id\": \"{}\",\n  \"os\": \"{}\",\n  \"arch\": \"{}\",\n  \"app_version\": \"{}\",\n  \"model_id\": \"{}\",\n  \"channel\": \"{}\"\n}}",
            p.client_id, p.os, p.arch, p.app_version, p.model_id, p.channel
        )
    } else {
        "{}".to_owned()
    };
    let copy_payload = json_text.clone();
    let is_copied = copied_key == Some("telemetry_json");

    let mut id_bar = sunken_well(theme)
        .w_full()
        .min_w_0()
        .py(px(8.0))
        .px(px(12.0))
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .child(
            mono_text(theme)
                .text_size(px(11.5))
                .text_color(theme.text_secondary)
                .child(format!(
                    "匿名 ID：{client_id_text}{}",
                    ext.last_telemetry_utc_day
                        .as_deref()
                        .map(|d| format!(" · 最近上报：{d}"))
                        .unwrap_or_default()
                )),
        );

    if telemetry_enabled {
        id_bar = id_bar.child(
            button_with_icon(
                "upd-reset-cid",
                IconName::RotateCcw,
                "重置 ID",
                ButtonVariant::Secondary,
                theme,
            )
            .h(px(26.0))
            .when(!online, |b| b.opacity(0.45))
            .on_click(cx.listener(move |this, _ev, _w, cx| {
                if online {
                    this.controller().dispatch_ext(StudioActionExt::ResetTelemetryId);
                    cx.notify();
                }
            })),
        );
    }

    let preview_well = sunken_well(theme)
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(
            div()
                .w_full()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    div()
                        .text_size(px(11.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.text_muted)
                        .child("严格 6 字段上报载荷预览（零网络副作用）"),
                )
                .child(
                    button_with_icon(
                        "upd-copy-telemetry-json",
                        if is_copied { IconName::Check } else { IconName::Copy },
                        if is_copied { "已复制" } else { "复制 JSON" },
                        ButtonVariant::Ghost,
                        theme,
                    )
                    .h(px(24.0))
                    .on_click(cx.listener(move |_this, _ev, _w, cx| {
                        copy_with_feedback("telemetry_json", copy_payload.clone(), cx);
                    })),
                ),
        )
        .child(
            mono_text(theme)
                .w_full()
                .min_w_0()
                .text_size(px(11.5))
                .text_color(theme.text_secondary)
                .child(json_text),
        );

    div()
        .w_full()
        .min_w_0()
        .py(px(12.0))
        .border_t_1()
        .border_color(theme.border_subtle)
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(
            div()
                .w_full()
                .min_w_0()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            div()
                                .text_size(px(13.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text)
                                .child("匿名活跃用户统计（可选）"),
                        )
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(theme.text_muted)
                                .child("每天最多发送 1 次，仅含可重置随机 ID、系统、版本与模型名，不记录 IP 或任何输入内容"),
                        ),
                )
                .child(
                    toggle_switch(
                        "upd-telemetry",
                        telemetry_enabled,
                        !online || !update_check_enabled,
                        theme,
                    )
                    .on_click(cx.listener(move |this, _ev, _w, cx| {
                        if online && update_check_enabled {
                            this.controller().dispatch_ext(StudioActionExt::PatchUpdaterSettings {
                                channel: None,
                                update_check_enabled: None,
                                auto_update_model: None,
                                auto_update_packs: None,
                                model_update_scope: None,
                                auto_download_app_update: None,
                                telemetry_enabled: Some(!telemetry_enabled),
                                custom_endpoint: None,
                            });
                            cx.notify();
                        }
                    })),
                ),
        )
        .child(id_bar)
        .child(preview_well)
}
