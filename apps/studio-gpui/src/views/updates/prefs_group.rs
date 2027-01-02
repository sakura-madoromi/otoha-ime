//! 更新中心「更新偏好与隐私控制」设置分组。

use gpui::{
    Context, Div, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled,
    div, px,
};
use otoha_fluent_widgets::{
    BadgeTone, ButtonVariant, FluentTheme, IconName, SegmentOption, button, segmented_control,
    settings_card, settings_group, status_badge, toggle_switch,
};

use crate::data::{
    StudioAction, StudioActionExt, UpdateChannel, UpdaterExtendedSummary, UpdaterSnapshot,
};
use crate::shell::StudioAppShell;

pub(super) fn render_update_prefs_group(
    shell: &StudioAppShell,
    updater: &UpdaterSnapshot,
    ext: &UpdaterExtendedSummary,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let channel = updater.channel;
    let auto_model = updater.auto_update_model;
    let auto_packs = ext.auto_update_packs;
    let online_check = updater.update_check_enabled;
    let telemetry = updater.telemetry_enabled;
    let endpoint_cur = updater.custom_endpoint.clone();
    let shell_chan = cx.entity().clone();
    let (ep_for_chan, ep_for_auto, ep_for_tele) =
        (endpoint_cur.clone(), endpoint_cur.clone(), endpoint_cur.clone());
    let channel_opts = [
        SegmentOption::new("stable", "稳定版"),
        SegmentOption::new("beta", "测试版"),
    ];

    let mirror_bar = div()
        .w_full().min_w_0().flex().flex_wrap().items_center().gap(px(8.0))
        .child(div().flex_1().min_w(px(180.0)).child(shell.mirror_endpoint_input().clone()))
        .child(button("upd-save-mirror", "保存镜像", ButtonVariant::Secondary, theme).on_click(
            cx.listener(move |this, _ev, _w, cx| {
                let raw = this.mirror_endpoint_input().read(cx).text().trim().to_owned();
                let custom_endpoint = (!raw.is_empty()).then_some(raw);
                this.controller().dispatch(StudioAction::UpdateUpdaterSettings {
                    channel,
                    auto_update_model: auto_model,
                    telemetry_enabled: telemetry,
                    custom_endpoint,
                });
                cx.notify();
            }),
        ));

    settings_group(
        "更新偏好与隐私控制",
        Some("随时可切回纯离线模式，控制扩展包追新、发布通道与自定义镜像".into()),
        None,
        vec![
            settings_card(
                Some(IconName::Shield),
                "纯离线模式总开关",
                Some("开启后立即停止一切联网检查与匿名心跳".into()),
                toggle_switch("upd-offline-mode", !online_check, false, theme)
                    .on_click(cx.listener(move |this, _ev, _w, cx| {
                        this.controller().dispatch(StudioAction::Ext(Box::new(
                            StudioActionExt::SetOfflineMode(online_check),
                        )));
                        cx.notify();
                    }))
                    .into_any_element(),
                None,
                theme,
            ).into_any_element(),
            settings_card(
                Some(IconName::ArrowLeftRight),
                "发布通道",
                Some("稳定版优先可靠性，测试版提前体验新特性".into()),
                segmented_control("upd-channel", &channel_opts, channel.as_key(), theme, move |id: SharedString, _w, cx| {
                    let next = if id.as_ref() == "beta" { UpdateChannel::Beta } else { UpdateChannel::Stable };
                    let ep = ep_for_chan.clone();
                    shell_chan.update(cx, |s, cx| {
                        s.controller().dispatch(StudioAction::UpdateUpdaterSettings {
                            channel: next,
                            auto_update_model: auto_model,
                            telemetry_enabled: telemetry,
                            custom_endpoint: ep,
                        });
                        cx.notify();
                    });
                }).into_any_element(),
                None,
                theme,
            ).into_any_element(),
            settings_card(
                Some(IconName::RefreshCw),
                "自动追新首选模型",
                Some("检测到签名校验通过的新模型时自动更新（已钉选时跳过）".into()),
                toggle_switch("upd-auto-model", auto_model, !online_check, theme)
                    .on_click(cx.listener(move |this, _ev, _w, cx| {
                        if online_check {
                            this.controller().dispatch(StudioAction::UpdateUpdaterSettings {
                                channel,
                                auto_update_model: !auto_model,
                                telemetry_enabled: telemetry,
                                custom_endpoint: ep_for_auto.clone(),
                            });
                            cx.notify();
                        }
                    }))
                    .into_any_element(),
                None,
                theme,
            ).into_any_element(),
            settings_card(
                Some(IconName::Package),
                "自动更新 OLP/ORP 扩展包",
                Some("后台检查周期内自动升级已安装的词库包与规则包".into()),
                toggle_switch("upd-auto-packs", auto_packs, !online_check, theme)
                    .on_click(cx.listener(move |this, _ev, _w, cx| {
                        if online_check {
                            this.controller().dispatch(StudioAction::Ext(Box::new(
                                StudioActionExt::SetAutoUpdatePacks(!auto_packs),
                            )));
                            cx.notify();
                        }
                    }))
                    .into_any_element(),
                None,
                theme,
            ).into_any_element(),
            settings_card(
                Some(IconName::Radio),
                "匿名版本心跳（可选）",
                Some("每日至多一次上报下方 6 字段载荷，关闭纯离线模式后生效".into()),
                toggle_switch("upd-telemetry", telemetry, !online_check, theme)
                    .on_click(cx.listener(move |this, _ev, _w, cx| {
                        if online_check {
                            this.controller().dispatch(StudioAction::UpdateUpdaterSettings {
                                channel,
                                auto_update_model: auto_model,
                                telemetry_enabled: !telemetry,
                                custom_endpoint: ep_for_tele.clone(),
                            });
                            cx.notify();
                        }
                    }))
                    .into_any_element(),
                None,
                theme,
            ).into_any_element(),
            settings_card(
                Some(IconName::Terminal),
                "自定义 HTTPS 更新镜像",
                Some(endpoint_cur.as_deref().map(|u| format!("当前镜像：{u}")).unwrap_or_else(|| "留空则使用官方默认签名更新源".to_owned()).into()),
                status_badge(if endpoint_cur.is_some() { "自定义" } else { "官方源" }, BadgeTone::Neutral, false, theme).into_any_element(),
                Some(mirror_bar.into_any_element()),
                theme,
            ).into_any_element(),
        ],
        theme,
    )
}
