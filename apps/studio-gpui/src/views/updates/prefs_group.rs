//! 高级更新设置平铺分割行（嵌入单一 `DisclosureSection` 内，零卡片嵌套）。
//!
//! 覆盖：
//! - 模型跟踪范围（`model_update_scope`: `preferred` / `current_track`）；
//! - 后台预下载程序升级包（`auto_download_app_update`，仅 `can_auto_update_app` 时展示）；
//! - 更新通道（`stable` / `beta`）；
//! - 自定义 HTTPS 更新服务地址（带 `!endpoint_configured` 提醒）。

use gpui::prelude::FluentBuilder;
use gpui::{
    Context, Div, FontWeight, ParentElement, SharedString, StatefulInteractiveElement, Styled, div,
    px,
};
use otoha_fluent_widgets::{
    ButtonVariant, FluentTheme, SegmentOption, button, segmented_control_disabled, toggle_switch,
};

use crate::data::{StudioActionExt, UpdateChannel, UpdaterExtendedSummary, UpdaterSnapshot};
use crate::shell::StudioAppShell;

/// 渲染高级更新策略 4 组分割行。
pub(super) fn render_advanced_rows(
    shell: &StudioAppShell,
    online: bool,
    updater: &UpdaterSnapshot,
    ext: &UpdaterExtendedSummary,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let online_check = updater.update_check_enabled;
    let auto_model = updater.auto_update_model;
    let scope_val = if ext.model_update_scope == "current_track" {
        "current_track"
    } else {
        "preferred"
    };
    let scope_disabled = !online || !online_check || !auto_model;
    let scope_opts = [
        SegmentOption::new("preferred", "跟随官方推荐"),
        SegmentOption::new("current_track", "保持当前轨道"),
    ];
    let shell_scope = cx.entity().clone();

    let channel_opts = [
        SegmentOption::new("stable", "稳定版"),
        SegmentOption::new("beta", "测试版"),
    ];
    let shell_chan = cx.entity().clone();
    let auto_dl_app = ext.auto_download_app_update;

    let mut rows = div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .child(
            div()
                .w_full()
                .min_w_0()
                .py(px(12.0))
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(200.0))
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(div().text_size(px(13.0)).font_weight(FontWeight::SEMIBOLD).text_color(theme.text).child("模型跟踪范围"))
                        .child(div().text_size(px(12.0)).text_color(theme.text_muted).child("决定自动更新跟随官方默认首选，还是保持在当前轨道内")),
                )
                .child(segmented_control_disabled(
                    "upd-model-scope",
                    &scope_opts,
                    scope_val,
                    scope_disabled,
                    theme,
                    move |id: SharedString, _w, cx| {
                        let next_scope = id.to_string();
                        shell_scope.update(cx, |s, cx| {
                            s.controller().dispatch_ext(StudioActionExt::PatchUpdaterSettings {
                                channel: None,
                                update_check_enabled: None,
                                auto_update_model: None,
                                auto_update_packs: None,
                                model_update_scope: Some(next_scope),
                                auto_download_app_update: None,
                                telemetry_enabled: None,
                                custom_endpoint: None,
                            });
                            cx.notify();
                        });
                    },
                )),
        );

    if ext.can_auto_update_app {
        rows = rows.child(
            div()
                .w_full()
                .min_w_0()
                .py(px(12.0))
                .border_t_1()
                .border_color(theme.border_subtle)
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
                        .child(div().text_size(px(13.0)).font_weight(FontWeight::SEMIBOLD).text_color(theme.text).child("后台预下载程序升级包"))
                        .child(div().text_size(px(12.0)).text_color(theme.text_muted).child("静默下载校验完成，仍需您点击确认后才执行安装")),
                )
                .child(
                    toggle_switch("upd-auto-dl-app", auto_dl_app, !online || !online_check, theme)
                        .on_click(cx.listener(move |this, _ev, _w, cx| {
                            if online && online_check {
                                this.controller().dispatch_ext(StudioActionExt::PatchUpdaterSettings {
                                    channel: None,
                                    update_check_enabled: None,
                                    auto_update_model: None,
                                    auto_update_packs: None,
                                    model_update_scope: None,
                                    auto_download_app_update: Some(!auto_dl_app),
                                    telemetry_enabled: None,
                                    custom_endpoint: None,
                                });
                                cx.notify();
                            }
                        })),
                ),
        );
    }

    rows = rows
        .child(
            div()
                .w_full()
                .min_w_0()
                .py(px(12.0))
                .border_t_1()
                .border_color(theme.border_subtle)
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(200.0))
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(div().text_size(px(13.0)).font_weight(FontWeight::SEMIBOLD).text_color(theme.text).child("更新通道"))
                        .child(div().text_size(px(12.0)).text_color(theme.text_muted).child("日常使用保持稳定版即可")),
                )
                .child(segmented_control_disabled(
                    "upd-channel",
                    &channel_opts,
                    updater.channel.as_key(),
                    !online,
                    theme,
                    move |id: SharedString, _w, cx| {
                        let next = if id.as_ref() == "beta" {
                            UpdateChannel::Beta
                        } else {
                            UpdateChannel::Stable
                        };
                        shell_chan.update(cx, |s, cx| {
                            s.controller().dispatch_ext(StudioActionExt::PatchUpdaterSettings {
                                channel: Some(next),
                                update_check_enabled: None,
                                auto_update_model: None,
                                auto_update_packs: None,
                                model_update_scope: None,
                                auto_download_app_update: None,
                                telemetry_enabled: None,
                                custom_endpoint: None,
                            });
                            cx.notify();
                        });
                    },
                )),
        )
        .child(
            div()
                .w_full()
                .min_w_0()
                .py(px(12.0))
                .border_t_1()
                .border_color(theme.border_subtle)
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(div().text_size(px(13.0)).font_weight(FontWeight::SEMIBOLD).text_color(theme.text).child("自定义更新服务地址（可选）"))
                .child(
                    div()
                        .w_full()
                        .min_w_0()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(8.0))
                        .child(div().flex_1().min_w(px(220.0)).child(shell.mirror_endpoint_input().clone()))
                        .child(
                            button("upd-save-mirror", "保存", ButtonVariant::Secondary, theme)
                                .when(!online, |b| b.opacity(0.45))
                                .on_click(cx.listener(move |this, _ev, _w, cx| {
                                    if !online {
                                        return;
                                    }
                                    let raw = this.mirror_endpoint_input().read(cx).text().trim().to_owned();
                                    this.controller().dispatch_ext(StudioActionExt::PatchUpdaterSettings {
                                        channel: None,
                                        update_check_enabled: None,
                                        auto_update_model: None,
                                        auto_update_packs: None,
                                        model_update_scope: None,
                                        auto_download_app_update: None,
                                        telemetry_enabled: None,
                                        custom_endpoint: Some(raw),
                                    });
                                    cx.notify();
                                })),
                        ),
                )
                .when(!ext.endpoint_configured, |d| {
                    d.child(div().text_size(px(12.0)).text_color(theme.warning).child(
                        "当前构建未内置官方更新服务地址，如需联网更新请在上方填写 HTTPS 服务地址。",
                    ))
                }),
        );

    rows
}
