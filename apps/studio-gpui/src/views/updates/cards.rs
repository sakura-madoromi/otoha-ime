//! 更新中心辅助区块（轮询状态文案、官方公告分组与实时进度凹槽）。

use gpui::prelude::FluentBuilder;
use gpui::{
    Context, Div, FontWeight, IntoElement, ParentElement, StatefulInteractiveElement, Styled, div,
    px,
};
use otoha_fluent_widgets::{
    BadgeTone, ButtonVariant, FluentTheme, IconName, button_with_icon, mono_text, panel_surface,
    settings_group, slider_track, status_badge,
};

use crate::data::{
    AnnouncementSummary, StudioActionExt, UpdaterExtendedSummary, UpdaterProgress,
};
use crate::shell::StudioAppShell;

pub(super) const DEFAULT_LINUX_INSTALL_CMD: &str =
    "curl -fsSL https://dl.otoha.madoromi.dev/install.sh | sh";

/// 格式化守护进程内置 6h 后台轮询状态文案。
pub(super) fn format_poll_status(
    runtime_online: bool,
    update_check_enabled: bool,
    ext: &UpdaterExtendedSummary,
) -> String {
    if !update_check_enabled {
        return "已关闭（离线模式）".to_owned();
    }
    let secs = if ext.poll_interval_secs > 0 { ext.poll_interval_secs } else { 21_600 };
    let interval = if secs % 3600 == 0 {
        format!("每 {} 小时", secs / 3600)
    } else if secs % 60 == 0 {
        format!("每 {} 分钟", secs / 60)
    } else {
        format!("每 {secs} 秒")
    };
    if !ext.background_poller_active {
        if !runtime_online {
            "待机（守护进程离线）".to_owned()
        } else {
            "待机（后台轮询未激活）".to_owned()
        }
    } else {
        format!("守护进程内置轮询已启用（{interval}）")
    }
}

/// 渲染匹配本机的全部官方公告分组（含安全外链 `OpenExternalUrl`）。
pub(super) fn render_announcements_group(
    announcements: &[AnnouncementSummary],
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let mut cards = Vec::with_capacity(announcements.len());
    for (idx, ann) in announcements.iter().enumerate() {
        let tone = match ann.level.as_str() {
            "critical" => BadgeTone::Error,
            "warning" | "warn" => BadgeTone::Warning,
            _ => BadgeTone::Info,
        };
        let mut row = panel_surface(theme)
            .w_full()
            .min_w_0()
            .px(px(16.0))
            .py(px(13.0))
            .flex()
            .flex_wrap()
            .items_start()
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
                            .child(status_badge(
                                match ann.level.as_str() {
                                    "critical" => "重要",
                                    "warning" | "warn" => "提醒",
                                    _ => "公告",
                                },
                                tone,
                                true,
                                theme,
                            ))
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.text)
                                    .child(ann.title.clone()),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(theme.text_secondary)
                            .child(ann.body.clone()),
                    ),
            );

        if let Some(url) = &ann.action_url {
            let label = ann
                .action_label
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("查看详情")
                .to_owned();
            let url_open = url.clone();
            row = row.child(
                button_with_icon(
                    format!("upd-ann-link-{idx}"),
                    IconName::Globe,
                    label,
                    ButtonVariant::Secondary,
                    theme,
                )
                .h(px(28.0))
                .on_click(cx.listener(move |this, _ev, _w, cx| {
                    this.controller()
                        .dispatch_ext(StudioActionExt::OpenExternalUrl(url_open.clone()));
                    cx.notify();
                })),
            );
        }
        cards.push(row.into_any_element());
    }
    settings_group("官方公告", None, None, cards, theme)
}

/// 渲染主状态卡内的实时下载/验签进度条凹槽。
pub(super) fn render_progress_well(progress: &UpdaterProgress, theme: &FluentTheme) -> Div {
    let pct_text = format!("{:.1}%", progress.percent.clamp(0.0, 100.0));
    let headline = if !progress.detail.trim().is_empty() {
        progress.detail.clone()
    } else {
        progress.stage.clone()
    };
    let mirror = (!progress.mirror_name.trim().is_empty()).then(|| progress.mirror_name.clone());

    div()
        .w_full()
        .min_w_0()
        .px(px(14.0))
        .py(px(10.0))
        .rounded(theme.radius.sm)
        .border_1()
        .border_color(theme.primary.opacity(0.35))
        .bg(theme.primary_bg.opacity(0.45))
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(
            div()
                .w_full()
                .min_w_0()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(div().min_w_0().truncate().text_size(px(12.0)).font_weight(FontWeight::MEDIUM).text_color(theme.text).child(headline))
                        .when_some(mirror, |d, m| {
                            d.child(status_badge(m, BadgeTone::Info, false, theme))
                        }),
                )
                .child(
                    mono_text(theme)
                        .text_size(px(12.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.primary)
                        .child(pct_text),
                ),
        )
        .child(slider_track(progress.ratio, theme))
}
