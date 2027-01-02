//! 更新与公告视图（`UpdatesView`，1:1 对齐 `UpdatesView.vue`）。
//!
//! - 页头 `#actions` 放置「检查更新」主按钮；
//! - 首屏聚焦当前版本状态卡（`hero_card`）、错误/离线条、官方公告（含安全外链）与 3 项核心开关；
//! - 高级策略（通道、`model_update_scope`、`auto_download_app_update`、自定义镜像）、
//!   匿名 6 字段遥测透明度与全部历史版本表收进单一渐进披露折叠区，彻底消除卡片嵌套卡片。

mod cards;
mod hero_card;
mod prefs_group;
mod releases_panel;
mod telemetry_panel;

use std::time::Duration;

use gpui::prelude::FluentBuilder;
use gpui::{
    ClipboardItem, Context, Div, Global, IntoElement, ParentElement, StatefulInteractiveElement,
    Styled, div, px,
};
use otoha_fluent_widgets::{
    ButtonVariant, FluentTheme, IconName, button_with_icon, disclosure_section, icon, page_header,
    panel_surface, settings_card, settings_group, toggle_switch,
};

use crate::data::{StudioAction, StudioActionExt};
use crate::shell::StudioAppShell;
use cards::render_announcements_group;
use hero_card::render_hero_card;

#[derive(Default)]
pub(super) struct UpdatesViewState {
    pub(super) advanced_expanded: bool,
    pub(super) copied_key: Option<String>,
    pub(super) copy_seq: u64,
    pub(super) hydrated_endpoint: Option<Option<String>>,
}

impl Global for UpdatesViewState {}

pub(super) fn copy_with_feedback(
    key: &'static str,
    text: String,
    cx: &mut Context<StudioAppShell>,
) {
    cx.write_to_clipboard(ClipboardItem::new_string(text));
    let seq = {
        let st = cx.default_global::<UpdatesViewState>();
        st.copy_seq = st.copy_seq.wrapping_add(1);
        st.copied_key = Some(key.to_owned());
        st.copy_seq
    };
    cx.notify();
    cx.spawn(async move |this, cx| {
        cx.background_executor()
            .timer(Duration::from_millis(1800))
            .await;
        let _ = this.update(cx, |_shell, cx| {
            let st = cx.default_global::<UpdatesViewState>();
            if st.copy_seq == seq {
                st.copied_key = None;
                cx.notify();
            }
        });
    })
    .detach();
}

/// 渲染更新与公告控制面视图。
pub fn render(shell: &StudioAppShell, theme: &FluentTheme, cx: &mut Context<StudioAppShell>) -> Div {
    let (online, updater, ext) = shell.controller().with_state(|s| {
        (
            s.snapshot.runtime_online,
            s.snapshot.updater.clone(),
            s.snapshot.updater_ext.clone(),
        )
    });

    let remote_ep = updater.custom_endpoint.clone();
    if cx.default_global::<UpdatesViewState>().hydrated_endpoint.as_ref() != Some(&remote_ep) {
        let text = remote_ep.clone().unwrap_or_default();
        shell
            .mirror_endpoint_input()
            .update(cx, |i, cx| i.set_text(text, cx));
        cx.default_global::<UpdatesViewState>().hydrated_endpoint = Some(remote_ep);
    }

    let (advanced_expanded, copied_key) = {
        let st = cx.default_global::<UpdatesViewState>();
        (st.advanced_expanded, st.copied_key.clone())
    };
    let is_checking = ext.checking;
    let can_check = online && updater.update_check_enabled && !is_checking;

    let header_action = button_with_icon(
        "upd-check-now",
        IconName::RefreshCw,
        if is_checking { "检查中..." } else { "检查更新" },
        ButtonVariant::Primary,
        theme,
    )
    .when(!can_check, |b| b.opacity(0.45))
    .on_click(cx.listener(move |this, _ev, _w, cx| {
        if can_check {
            this.controller().dispatch(StudioAction::CheckUpdatesNow);
            cx.notify();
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
            "更新与公告",
            Some("所有更新目录与公告均经离线签名校验，核心打字推理库编译期零网络依赖".into()),
            None,
            Some(header_action),
            theme,
        ));

    if let Some(err) = ext.last_error.as_deref().filter(|s| !s.trim().is_empty()) {
        page = page.child(
            div()
                .w_full()
                .min_w_0()
                .px(px(14.0))
                .py(px(11.0))
                .rounded(theme.radius.md)
                .border_1()
                .border_color(theme.error.opacity(0.35))
                .bg(theme.error_bg)
                .flex()
                .items_start()
                .gap(px(8.0))
                .child(icon(IconName::AlertTriangle, px(15.0), theme.error))
                .child(div().flex_1().min_w_0().text_size(px(12.0)).text_color(theme.error).child(err.to_owned())),
        );
    } else if !updater.update_check_enabled {
        page = page.child(
            panel_surface(theme)
                .w_full()
                .min_w_0()
                .px(px(16.0))
                .py(px(12.0))
                .text_size(px(12.0))
                .text_color(theme.text_secondary)
                .child("当前处于完全离线模式，不会发起任何网络请求。需要在线检测版本或模型时可在下方开启。"),
        );
    }

    page = page.child(render_hero_card(
        online,
        &updater,
        &ext,
        copied_key.as_deref(),
        theme,
        cx,
    ));

    if !ext.all_matching_announcements.is_empty() {
        page = page.child(render_announcements_group(&ext.all_matching_announcements, theme, cx));
    }

    let online_check = updater.update_check_enabled;
    let auto_model = updater.auto_update_model;
    let auto_packs = ext.auto_update_packs;
    let core_prefs = settings_group(
        "更新偏好",
        None,
        None,
        vec![
            settings_card(
                Some(IconName::Globe),
                "联网检查更新与公告",
                Some("关闭后进入完全离线模式，不发出任何网络请求".into()),
                toggle_switch("upd-online-check", online_check, false, theme)
                    .on_click(cx.listener(move |this, _ev, _w, cx| {
                        this.controller().dispatch_ext(StudioActionExt::SetOfflineMode(online_check));
                        cx.notify();
                    }))
                    .into_any_element(),
                None,
                theme,
            )
            .into_any_element(),
            settings_card(
                Some(IconName::Cpu),
                "自动更新推荐模型",
                Some("发现兼容新版模型后后台下载校验并自动切换，旧版保留可随时回滚".into()),
                toggle_switch("upd-auto-model", auto_model, !online_check, theme)
                    .on_click(cx.listener(move |this, _ev, _w, cx| {
                        if online_check {
                            this.controller().dispatch_ext(StudioActionExt::PatchUpdaterSettings {
                                channel: None,
                                update_check_enabled: None,
                                auto_update_model: Some(!auto_model),
                                auto_update_packs: None,
                                model_update_scope: None,
                                auto_download_app_update: None,
                                telemetry_enabled: None,
                                custom_endpoint: None,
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
                Some(IconName::Package),
                "自动更新已安装的官方词库与规则包（OLP / ORP）",
                Some("发现已安装官方扩展包的新版本后自动校验并原位热升级，保持原有启停状态".into()),
                toggle_switch("upd-auto-packs", auto_packs, !online_check, theme)
                    .on_click(cx.listener(move |this, _ev, _w, cx| {
                        if online_check {
                            this.controller().dispatch_ext(StudioActionExt::SetAutoUpdatePacks(!auto_packs));
                            cx.notify();
                        }
                    }))
                    .into_any_element(),
                None,
                theme,
            )
            .into_any_element(),
        ],
        theme,
    );

    let advanced_body = div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .child(prefs_group::render_advanced_rows(shell, online, &updater, &ext, theme, cx))
        .child(telemetry_panel::render_telemetry_section(
            online,
            updater.update_check_enabled,
            updater.telemetry_enabled,
            &ext,
            copied_key.as_deref(),
            theme,
            cx,
        ))
        .child(releases_panel::render_releases_section(online, &ext, theme, cx));

    let shell_adv = cx.entity().clone();
    let advanced_disclosure = disclosure_section(
        "upd-advanced-disclosure",
        "高级更新设置、匿名统计与历史版本",
        Some("通道与轨道 · 6 字段遥测透明度 · 自定义源 · 全部历史版本".into()),
        None,
        advanced_expanded,
        theme,
        move |_w, cx| {
            let st = cx.default_global::<UpdatesViewState>();
            st.advanced_expanded = !st.advanced_expanded;
            shell_adv.update(cx, |_s, cx| cx.notify());
        },
        advanced_body.into_any_element(),
    );

    page.child(core_prefs).child(advanced_disclosure)
}
