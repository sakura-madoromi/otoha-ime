//! 更新中心辅助卡片子模块（首次联网隐私同意卡与模型槽位卡）。
//!
//! 从 `updates_view` 拆出，使两个文件均严格控制在 300 行以内。

use gpui::{
    Context, Div, FontWeight, IntoElement, ParentElement, StatefulInteractiveElement, Styled, div,
    px,
};
use otoha_fluent_widgets::{
    BadgeTone, ButtonVariant, FluentTheme, IconName, button, panel_surface, settings_card,
    status_badge,
};

use crate::data::{StudioAction, UpdaterSnapshot};
use crate::shell::StudioAppShell;

pub(super) fn render_consent_card(theme: &FluentTheme, cx: &mut Context<StudioAppShell>) -> Div {
    panel_surface(theme)
        .w_full()
        .p(px(16.0))
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(
            div()
                .w_full()
                .min_w_0()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(8.0))
                .child(status_badge("隐私授权", BadgeTone::Warning, true, theme))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(13.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text)
                        .child("首次联网检查更新前，请确认你的网络隐私偏好"),
                ),
        )
        .child(
            div()
                .text_size(px(12.0))
                .text_color(theme.text_secondary)
                .child("在明确授权之前，Otoha Studio 不会发起任何网络请求；所有下载均强制校验 OpenPGP 签名与 SHA-256。"),
        )
        .child(
            div()
                .w_full()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(8.0))
                .child(
                    button("consent-offline", "保持纯离线", ButtonVariant::Ghost, theme).on_click(
                        cx.listener(|this, _ev, _w, cx| {
                            this.controller().dispatch(StudioAction::SubmitUpdateConsent {
                                allow_updates: false,
                                allow_telemetry: false,
                            });
                            cx.notify();
                        }),
                    ),
                )
                .child(
                    button("consent-updates-only", "仅允许检查更新", ButtonVariant::Primary, theme)
                        .on_click(cx.listener(|this, _ev, _w, cx| {
                            this.controller().dispatch(StudioAction::SubmitUpdateConsent {
                                allow_updates: true,
                                allow_telemetry: false,
                            });
                            cx.notify();
                        })),
                )
                .child(
                    button("consent-updates-tele", "允许更新 + 匿名心跳", ButtonVariant::Secondary, theme)
                        .on_click(cx.listener(|this, _ev, _w, cx| {
                            this.controller().dispatch(StudioAction::SubmitUpdateConsent {
                                allow_updates: true,
                                allow_telemetry: true,
                            });
                            cx.notify();
                        })),
                ),
        )
}

pub(super) fn render_model_slot_card(
    updater: &UpdaterSnapshot,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let mut actions = div()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_end()
        .gap(px(8.0));
    if updater.pinned_model_id.is_some() {
        actions = actions.child(
            button("upd-unpin-model", "取消钉选", ButtonVariant::Ghost, theme).on_click(
                cx.listener(|this, _ev, _w, cx| {
                    this.controller().dispatch(StudioAction::UnpinModel);
                    cx.notify();
                }),
            ),
        );
    }
    if updater.can_rollback_model {
        actions = actions.child(
            button("upd-rollback-model", "回滚上一模型", ButtonVariant::Secondary, theme).on_click(
                cx.listener(|this, _ev, _w, cx| {
                    this.controller().dispatch(StudioAction::RollbackModel);
                    cx.notify();
                }),
            ),
        );
    }
    if updater.latest_model_id.is_some() {
        actions = actions.child(
            button("upd-dl-model", "下载推荐模型", ButtonVariant::Primary, theme).on_click(
                cx.listener(|this, _ev, _w, cx| {
                    this.controller().dispatch(StudioAction::DownloadLatestModel);
                    cx.notify();
                }),
            ),
        );
    }

    let desc = match (&updater.latest_model_id, &updater.pinned_model_id) {
        (Some(latest), Some(pin)) => format!("目录推荐 {latest}；当前已钉选 {pin}"),
        (Some(latest), None) => format!("目录推荐更新至 {latest}"),
        (None, Some(pin)) => format!("当前已手动钉选模型 {pin}，自动追新已暂停"),
        (None, None) => "支持双槽位安全切换，升级异常时可一键回滚至上一模型".to_owned(),
    };

    settings_card(
        Some(IconName::Layers),
        "模型包更新与回滚槽位",
        Some(desc.into()),
        actions.into_any_element(),
        None,
        theme,
    )
}
