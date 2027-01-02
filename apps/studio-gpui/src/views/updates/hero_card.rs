//! 更新中心首屏主版本状态卡（版本/验签/轮询/下载与暂存应用/非自托管命令/实时进度）。

use gpui::prelude::FluentBuilder;
use gpui::{
    Context, Div, FontWeight, ParentElement, StatefulInteractiveElement, Styled, div, px,
};
use otoha_fluent_widgets::{
    BadgeTone, ButtonVariant, FluentTheme, IconName, button_with_icon, mono_text, panel_surface,
    status_badge,
};

use super::cards::{DEFAULT_LINUX_INSTALL_CMD, format_poll_status, render_progress_well};
use super::copy_with_feedback;
use crate::data::{StudioActionExt, UpdaterExtendedSummary, UpdaterSnapshot};
use crate::shell::StudioAppShell;

/// 渲染更新中心首屏核心版本状态卡。
pub(super) fn render_hero_card(
    online: bool,
    updater: &UpdaterSnapshot,
    ext: &UpdaterExtendedSummary,
    copied_key: Option<&str>,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let latest_ver = updater.latest_app_version.clone();
    let staged_ver = updater.staged_app_version.clone();
    let has_new_app = ext.app_update_available && latest_ver.is_some();
    let title_text = if has_new_app {
        format!("发现新版本 v{}", latest_ver.as_deref().unwrap_or_default())
    } else if latest_ver.is_some() {
        format!("已是最新版本（v{}）", updater.current_version)
    } else {
        format!("当前版本 v{}", updater.current_version)
    };

    let mut hero_badges = div().flex().flex_wrap().items_center().gap(px(6.0));
    if ext.preferred_app_security_fix {
        hero_badges = hero_badges.child(status_badge("安全更新", BadgeTone::Error, true, theme));
    }
    if ext.verified_catalog_seq > 0 {
        let sig_fmt = ext.verified_sig_format.as_deref().unwrap_or("openpgp");
        hero_badges = hero_badges.child(status_badge(
            format!("已验签 · {sig_fmt} #{}", ext.verified_catalog_seq),
            BadgeTone::Signal,
            true,
            theme,
        ));
    }

    let mut hero_actions = div().flex_shrink_0().flex().flex_wrap().items_center().gap(px(8.0));
    if ext.can_auto_update_app
        && has_new_app
        && let Some(ver) = &latest_ver
        && staged_ver.as_deref() != Some(ver.as_str())
    {
        let ver_dl = ver.clone();
        let can_dl = online && ext.busy_task.is_none();
        hero_actions = hero_actions.child(
            button_with_icon("upd-download-app", IconName::Package, "下载更新", ButtonVariant::Primary, theme)
                .when(!can_dl, |b| b.opacity(0.45))
                .on_click(cx.listener(move |this, _ev, _w, cx| {
                    if can_dl {
                        this.controller().dispatch_ext(StudioActionExt::DownloadAppUpdateVersion(ver_dl.clone()));
                        cx.notify();
                    }
                })),
        );
    }
    if let Some(url) = &ext.preferred_app_release_page_url {
        let url_open = url.clone();
        hero_actions = hero_actions.child(
            button_with_icon("upd-release-notes", IconName::Globe, "发布说明", ButtonVariant::Secondary, theme)
                .on_click(cx.listener(move |this, _ev, _w, cx| {
                    this.controller().dispatch_ext(StudioActionExt::OpenExternalUrl(url_open.clone()));
                    cx.notify();
                })),
        );
    }

    let poll_status = format_poll_status(online, updater.update_check_enabled, ext);
    let last_checked = updater.last_checked_at.as_deref().unwrap_or("尚未检测");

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
                        .gap(px(5.0))
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap(px(8.0))
                                .child(div().text_size(px(15.0)).font_weight(FontWeight::SEMIBOLD).text_color(theme.text).child(title_text))
                                .child(hero_badges),
                        )
                        .when(!ext.preferred_app_notes_md.trim().is_empty(), |d| {
                            d.child(div().text_size(px(12.0)).text_color(theme.text_secondary).child(ext.preferred_app_notes_md.clone()))
                        })
                        .child(div().text_size(px(11.5)).text_color(theme.text_muted).child(format!(
                            "当前 v{} · 最近检测：{last_checked} · 后台自动检查：{poll_status}",
                            updater.current_version
                        ))),
                )
                .child(hero_actions),
        );

    if let Some(staged) = &staged_ver {
        let staged_apply = staged.clone();
        hero = hero.child(
            div()
                .w_full()
                .min_w_0()
                .px(px(14.0))
                .py(px(10.0))
                .rounded(theme.radius.sm)
                .border_1()
                .border_color(theme.signal.opacity(0.35))
                .bg(theme.signal_bg)
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(10.0))
                .child(div().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).text_color(theme.text).child(format!(
                    "v{staged} 程序升级包已校验就绪，可随时应用升级。"
                )))
                .child(
                    button_with_icon("upd-apply-app", IconName::CheckCircle, "立即升级并重启", ButtonVariant::Primary, theme)
                        .h(px(28.0))
                        .on_click(cx.listener(move |this, _ev, _w, cx| {
                            this.controller().dispatch_ext(StudioActionExt::ApplyAppUpdateVersion(staged_apply.clone()));
                            cx.notify();
                        })),
                ),
        );
    }

    if !ext.can_auto_update_app && ext.app_update_available {
        let cmd = ext
            .non_self_hosted_upgrade_cmd
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(DEFAULT_LINUX_INSTALL_CMD)
            .to_owned();
        let cmd_copy = cmd.clone();
        let is_copied = copied_key == Some("install_sh_hint");
        hero = hero.child(
            div()
                .w_full()
                .min_w_0()
                .px(px(14.0))
                .py(px(10.0))
                .rounded(theme.radius.sm)
                .border_1()
                .border_color(theme.border)
                .bg(theme.bg_sunken)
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
                        .gap(px(4.0))
                        .child(div().text_size(px(11.5)).text_color(theme.text_secondary).child("当前为非自托管安装，可运行官方安装脚本升级（模型支持在「推理引擎」直接热更新）："))
                        .child(mono_text(theme).text_size(px(12.0)).text_color(theme.primary).child(cmd)),
                )
                .child(
                    button_with_icon(
                        "upd-copy-upgrade-cmd",
                        if is_copied { IconName::Check } else { IconName::Copy },
                        if is_copied { "已复制" } else { "复制命令" },
                        ButtonVariant::Secondary,
                        theme,
                    )
                    .h(px(28.0))
                    .on_click(cx.listener(move |_this, _ev, _w, cx| {
                        copy_with_feedback("install_sh_hint", cmd_copy.clone(), cx);
                    })),
                ),
        );
    }

    if let Some(progress) = updater.progress.as_ref().filter(|p| p.stage != "done") {
        hero = hero.child(render_progress_well(progress, theme));
    }

    hero
}
