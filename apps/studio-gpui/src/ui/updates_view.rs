//! Magpie 风格更新中心视图（`UpdatesView`）。
//!
//! 严格落实「先授权后联网、OpenPGP 签名校验、模型钉选/回滚」控制面原则：
//! - 首次联网同意卡片（`!consent_decided` 时显式三选一，未同意前不发起网络请求）；
//! - 版本状态主卡（当前版本、最新目录版本、检查/下载/应用按钮与进度条）；
//! - 模型更新、回滚与解除钉选控制区；
//! - Magpie 设置分组：发布通道、自动追新、匿名心跳与自定义 HTTPS 镜像基址。

use gpui::{
    Context, Div, FontWeight, IntoElement, ParentElement, SharedString, StatefulInteractiveElement,
    Styled, div, px,
};
use otoha_fluent::{
    BadgeTone, ButtonVariant, FluentTheme, IconName, SegmentOption, button, page_header,
    panel_surface, segmented_control, settings_card, settings_group, slider_track, status_badge,
    sunken_well, toggle_switch,
};

use crate::state::{StudioAction, UpdateChannel};
use crate::ui::StudioAppShell;
use crate::ui::updates_cards::{render_consent_card, render_model_slot_card};

/// 渲染 Magpie 风格软件与模型更新中心页。
pub fn render(shell: &StudioAppShell, theme: &FluentTheme, cx: &mut Context<StudioAppShell>) -> Div {
    let updater = shell.controller().with_state(|s| s.snapshot.updater.clone());
    let mut page = div().w_full().flex().flex_col().gap(px(20.0)).child(page_header(
        "检查更新",
        Some("通过 OpenPGP 分离签名校验获取应用、OMP 模型与扩展包更新；离线守护进程绝不联网".into()),
        None,
        None,
        theme,
    ));

    if !updater.consent_decided {
        page = page.child(render_consent_card(theme, cx));
    }

    // 版本状态主卡
    let has_new_app = updater
        .latest_app_version
        .as_deref()
        .is_some_and(|v| v != updater.current_version);
    let mut hero_actions = div().flex_shrink_0().flex().flex_wrap().items_center().gap(px(8.0)).child(
        button("upd-check-now", "检查更新", ButtonVariant::Secondary, theme).on_click(
            cx.listener(|this, _ev, _w, cx| {
                this.controller().dispatch(StudioAction::CheckUpdatesNow);
                cx.notify();
            }),
        ),
    );
    if updater.staged_app_version.is_some() {
        hero_actions = hero_actions.child(
            button("upd-apply-app", "应用已就绪更新", ButtonVariant::Primary, theme).on_click(
                cx.listener(|this, _ev, _w, cx| {
                    this.controller().dispatch(StudioAction::ApplyStagedAppUpdate);
                    cx.notify();
                }),
            ),
        );
    } else if has_new_app {
        hero_actions = hero_actions.child(
            button("upd-download-app", "下载应用更新", ButtonVariant::Primary, theme).on_click(
                cx.listener(|this, _ev, _w, cx| {
                    this.controller().dispatch(StudioAction::DownloadAppUpdate);
                    cx.notify();
                }),
            ),
        );
    }

    let status_text = if let Some(ver) = &updater.staged_app_version {
        format!("新版本 v{ver} 已校验暂存，点击右侧按钮应用")
    } else if let Some(ver) = &updater.latest_app_version {
        format!("检测到可用版本 v{ver}（上次检查：{}）", updater.last_checked_at.as_deref().unwrap_or("刚刚"))
    } else if updater.update_check_enabled {
        format!("当前已是最新检查状态（上次检查：{}）", updater.last_checked_at.as_deref().unwrap_or("尚未检查"))
    } else {
        "离线模式：已禁用联网检查，仅通过本地资源包维护".to_owned()
    };

    let mut hero = panel_surface(theme)
        .w_full()
        .min_w_0()
        .p(px(18.0))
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
                .justify_between()
                .gap(px(12.0))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .font_family(theme.font_mono)
                                        .text_size(px(16.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.text)
                                        .child(format!("Otoha Studio v{}", updater.current_version)),
                                )
                                .child(status_badge(
                                    if updater.staged_app_version.is_some() {
                                        "更新就绪"
                                    } else if has_new_app {
                                        "发现新版本"
                                    } else {
                                        "当前稳定"
                                    },
                                    if updater.staged_app_version.is_some() || has_new_app {
                                        BadgeTone::Primary
                                    } else {
                                        BadgeTone::Signal
                                    },
                                    true,
                                    theme,
                                )),
                        )
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(theme.text_muted)
                                .child(status_text),
                        ),
                )
                .child(hero_actions),
        );

    if let Some(progress) = &updater.progress {
        hero = hero.child(
            sunken_well(theme)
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
                                .text_size(px(12.5))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.text)
                                .child(progress.stage.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(theme.text_muted)
                                .child(progress.detail.clone()),
                        ),
                )
                .child(div().flex_shrink_0().child(slider_track(progress.ratio, theme))),
        );
    }

    let model_slot_card = render_model_slot_card(&updater, theme, cx);

    // 更新偏好设置分组
    let channel = updater.channel;
    let auto_model = updater.auto_update_model;
    let telemetry = updater.telemetry_enabled;
    let endpoint_cur = updater.custom_endpoint.clone();
    let shell_chan = cx.entity().clone();
    let ep_for_chan = endpoint_cur.clone();
    let ep_for_auto = endpoint_cur.clone();
    let ep_for_tele = endpoint_cur.clone();

    let channel_opts = [
        SegmentOption::new("stable", "稳定版"),
        SegmentOption::new("beta", "测试版"),
    ];

    let mirror_bar = div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(8.0))
        .child(div().flex_1().min_w(px(180.0)).child(shell.mirror_endpoint_input().clone()))
        .child(
            button("upd-save-mirror", "保存镜像", ButtonVariant::Secondary, theme).on_click(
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
            ),
        );

    let prefs_group = settings_group(
        "更新偏好与镜像",
        Some("控制发布通道、模型追新策略与自定义 HTTPS 镜像地址".into()),
        None,
        vec![
            settings_card(
                Some(IconName::ArrowLeftRight),
                "发布通道",
                Some("稳定版优先可靠性，测试版提前体验新特性".into()),
                segmented_control(
                    "upd-channel",
                    &channel_opts,
                    channel.as_key(),
                    theme,
                    move |id: SharedString, _w, cx| {
                        let next = if id.as_ref() == "beta" {
                            UpdateChannel::Beta
                        } else {
                            UpdateChannel::Stable
                        };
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
                    },
                )
                .into_any_element(),
                None,
                theme,
            )
            .into_any_element(),
            settings_card(
                Some(IconName::RefreshCw),
                "自动追新首选模型",
                Some("检测到签名校验通过的新模型时自动更新（已钉选时跳过）".into()),
                toggle_switch("upd-auto-model", auto_model, false, theme)
                    .on_click(cx.listener(move |this, _ev, _w, cx| {
                        this.controller().dispatch(StudioAction::UpdateUpdaterSettings {
                            channel,
                            auto_update_model: !auto_model,
                            telemetry_enabled: telemetry,
                            custom_endpoint: ep_for_auto.clone(),
                        });
                        cx.notify();
                    }))
                    .into_any_element(),
                None,
                theme,
            )
            .into_any_element(),
            settings_card(
                Some(IconName::Radio),
                "匿名版本心跳（可选）",
                Some("每日至多一次上报可重置随机 UUID 与版本号，不含任何输入内容".into()),
                toggle_switch("upd-telemetry", telemetry, !updater.update_check_enabled, theme)
                    .on_click(cx.listener(move |this, _ev, _w, cx| {
                        if updater.update_check_enabled {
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
            )
            .into_any_element(),
            settings_card(
                Some(IconName::Terminal),
                "自定义 HTTPS 更新镜像",
                Some(
                    endpoint_cur
                        .as_deref()
                        .map(|u| format!("当前镜像：{u}"))
                        .unwrap_or_else(|| "留空则使用官方默认签名更新源".to_owned())
                        .into(),
                ),
                status_badge(
                    if endpoint_cur.is_some() { "自定义" } else { "官方源" },
                    BadgeTone::Neutral,
                    false,
                    theme,
                )
                .into_any_element(),
                Some(mirror_bar.into_any_element()),
                theme,
            )
            .into_any_element(),
        ],
        theme,
    );

    page.child(hero).child(model_slot_card).child(prefs_group)
}
