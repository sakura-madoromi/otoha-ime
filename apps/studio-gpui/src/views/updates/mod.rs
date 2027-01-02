//! 更新中心视图（`UpdatesView`）。
//!
//! 严格落实「先授权后联网、随时可切回纯离线、OpenPGP 验签透明度与模型回滚」。

mod cards;
mod prefs_group;
mod releases_panel;
mod telemetry_panel;

use gpui::{
    ClipboardItem, Context, Div, FontWeight, Global, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, px,
};
use otoha_fluent_widgets::{
    BadgeTone, ButtonVariant, FluentTheme, button, page_header, panel_surface, slider_track,
    status_badge, sunken_well,
};

use crate::data::{StudioAction, StudioActionExt};
use crate::shell::StudioAppShell;
use cards::{render_consent_card, render_model_slot_card};

#[derive(Default)]
struct UpdatesViewState {
    releases_expanded: bool,
    payload_preview_open: bool,
}

impl Global for UpdatesViewState {}

/// 渲染 Magpie 风格软件与模型更新中心页。
pub fn render(shell: &StudioAppShell, theme: &FluentTheme, cx: &mut Context<StudioAppShell>) -> Div {
    let (updater, ext) = shell
        .controller()
        .with_state(|s| (s.snapshot.updater.clone(), s.snapshot.updater_ext.clone()));

    let mut page = div()
        .w_full().min_w_0().flex().flex_col().gap(px(18.0))
        .child(page_header(
            "检查更新",
            Some("通过 OpenPGP 分离签名校验获取应用、OMP 模型与扩展包更新；离线守护进程绝不联网".into()),
            None,
            None,
            theme,
        ));

    if !updater.consent_decided {
        page = page.child(render_consent_card(theme, cx));
    }

    for (idx, ann) in ext.active_announcements.iter().enumerate() {
        let tone = match ann.level.as_str() {
            "critical" => BadgeTone::Error,
            "warn" => BadgeTone::Warning,
            _ => BadgeTone::Info,
        };
        let ann_id = ann.id.clone();
        page = page.child(
            panel_surface(theme)
                .w_full().min_w_0().px(px(16.0)).py(px(12.0))
                .flex().flex_wrap().items_center().justify_between().gap(px(10.0))
                .child(
                    div().flex_1().min_w_0().flex().flex_col().gap(px(2.0))
                        .child(
                            div().flex().flex_wrap().items_center().gap(px(8.0))
                                .child(status_badge("官方公告", tone, true, theme))
                                .child(div().text_size(px(13.0)).font_weight(FontWeight::SEMIBOLD).text_color(theme.text).child(ann.title.clone())),
                        )
                        .child(div().text_size(px(12.0)).text_color(theme.text_secondary).child(ann.body.clone())),
                )
                .child(if ann.dismissible {
                    button(format!("upd-ann-dismiss-{idx}"), "不再提示", ButtonVariant::Ghost, theme)
                        .h(px(26.0))
                        .on_click(cx.listener(move |this, _ev, _w, cx| {
                            this.controller().dispatch(StudioAction::Ext(Box::new(
                                StudioActionExt::DismissAnnouncement(ann_id.clone()),
                            )));
                            cx.notify();
                        }))
                        .into_any_element()
                } else {
                    div().into_any_element()
                }),
        );
    }

    let has_new_app = updater.latest_app_version.as_deref().is_some_and(|v| v != updater.current_version);
    let mut hero_actions = div().flex_shrink_0().flex().flex_wrap().items_center().gap(px(8.0)).child(
        button("upd-check-now", "检查更新", ButtonVariant::Secondary, theme).on_click(cx.listener(|this, _ev, _w, cx| {
            this.controller().dispatch(StudioAction::CheckUpdatesNow);
            cx.notify();
        })),
    );
    if updater.staged_app_version.is_some() {
        hero_actions = hero_actions.child(
            button("upd-apply-app", "应用已就绪更新", ButtonVariant::Primary, theme).on_click(cx.listener(|this, _ev, _w, cx| {
                this.controller().dispatch(StudioAction::ApplyStagedAppUpdate);
                cx.notify();
            })),
        );
    } else if has_new_app && ext.can_auto_update_app {
        hero_actions = hero_actions.child(
            button("upd-download-app", "下载应用更新", ButtonVariant::Primary, theme).on_click(cx.listener(|this, _ev, _w, cx| {
                this.controller().dispatch(StudioAction::DownloadAppUpdate);
                cx.notify();
            })),
        );
    }

    let status_text = if let Some(ver) = &updater.staged_app_version {
        format!("新版本 v{ver} 已校验暂存，点击右侧按钮应用")
    } else if let Some(ver) = &updater.latest_app_version {
        format!("目录最新版本 v{ver}（上次检查：{}）", updater.last_checked_at.as_deref().unwrap_or("刚刚"))
    } else if updater.update_check_enabled {
        format!("当前已是最新检查状态（上次检查：{}）", updater.last_checked_at.as_deref().unwrap_or("尚未检查"))
    } else {
        "纯离线模式：已禁用所有联网更新检查，仅通过本地资源包维护".to_owned()
    };

    let mut hero_badges = div().flex().flex_wrap().items_center().gap(px(6.0)).child(status_badge(
        if updater.staged_app_version.is_some() { "更新就绪" } else if has_new_app { "发现新版本" } else { "当前稳定" },
        if updater.staged_app_version.is_some() || has_new_app { BadgeTone::Primary } else { BadgeTone::Signal },
        true,
        theme,
    ));
    if let Some(key_id) = &ext.verified_key_id {
        let short_id = if key_id.len() > 16 { &key_id[key_id.len() - 16..] } else { key_id.as_str() };
        let sig_fmt = ext.verified_sig_format.as_deref().unwrap_or("openpgp");
        hero_badges = hero_badges.child(status_badge(
            format!("{sig_fmt} · #{} · {short_id}", ext.verified_catalog_seq),
            BadgeTone::Info,
            false,
            theme,
        ));
    }

    let mut hero = panel_surface(theme)
        .w_full().min_w_0().p(px(18.0)).flex().flex_col().gap(px(12.0))
        .child(
            div().w_full().min_w_0().flex().flex_wrap().items_center().justify_between().gap(px(12.0))
                .child(
                    div().flex_1().min_w_0().flex().flex_col().gap(px(4.0))
                        .child(
                            div().flex().flex_wrap().items_center().gap(px(8.0))
                                .child(div().font_family(theme.font_mono).text_size(px(16.0)).font_weight(FontWeight::SEMIBOLD).text_color(theme.text).child(format!("Otoha Studio v{}", updater.current_version)))
                                .child(hero_badges),
                        )
                        .child(div().text_size(px(12.0)).text_color(theme.text_muted).child(status_text)),
                )
                .child(hero_actions),
        );

    if let Some(cmd) = &ext.non_self_hosted_upgrade_cmd && !cmd.trim().is_empty() {
        let cmd_copy = cmd.clone();
        hero = hero.child(
            sunken_well(theme).w_full().min_w_0().flex().flex_wrap().items_center().justify_between().gap(px(10.0))
                .child(
                    div().flex_1().min_w_0().flex().flex_col().gap(px(2.0))
                        .child(div().text_size(px(11.5)).font_weight(FontWeight::MEDIUM).text_color(theme.text_secondary).child("系统包管理器 / 非自托管升级命令"))
                        .child(div().font_family(theme.font_mono).text_size(px(12.0)).text_color(theme.text).child(cmd.clone())),
                )
                .child(button("upd-copy-upgrade-cmd", "复制命令", ButtonVariant::Secondary, theme).h(px(26.0)).on_click(
                    cx.listener(move |_this, _ev, _w, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(cmd_copy.clone()));
                    }),
                )),
        );
    }

    if let Some(progress) = &updater.progress {
        hero = hero.child(
            sunken_well(theme).w_full().min_w_0().flex().items_center().justify_between().gap(px(12.0))
                .child(
                    div().flex_1().min_w_0().flex().flex_col().gap(px(2.0))
                        .child(div().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).text_color(theme.text).child(progress.stage.clone()))
                        .child(div().text_size(px(11.5)).text_color(theme.text_muted).child(progress.detail.clone())),
                )
                .child(div().flex_shrink_0().child(slider_track(progress.ratio, theme))),
        );
    }

    page.child(hero)
        .child(render_model_slot_card(&updater, theme, cx))
        .child(prefs_group::render_update_prefs_group(shell, &updater, &ext, theme, cx))
        .child(telemetry_panel::render_telemetry_panel(updater.telemetry_enabled, &ext, theme, cx))
        .child(releases_panel::render_releases_panel(&ext.app_releases, theme, cx))
}
