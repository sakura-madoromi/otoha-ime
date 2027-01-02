//! 高级更新区内的「线上全部历史版本」表格段落（含 `git_commit`、体积与按版本下载/外链）。

use gpui::prelude::FluentBuilder;
use gpui::{
    Context, Div, FontWeight, IntoElement, ParentElement, StatefulInteractiveElement, Styled, div,
    px,
};
use otoha_fluent_widgets::{
    BadgeTone, ButtonVariant, FluentTheme, IconName, button, button_with_icon, mono_text,
    status_badge, sunken_well,
};

use crate::data::{StudioActionExt, UpdaterExtendedSummary, format_byte_size};
use crate::shell::StudioAppShell;

fn channel_label(channel: &str) -> &str {
    match channel {
        "stable" => "稳定",
        "beta" => "测试",
        other => other,
    }
}

/// 渲染历史版本表格（零嵌套卡片，仅由单层细边框容器承载）。
pub(super) fn render_releases_section(
    online: bool,
    ext: &UpdaterExtendedSummary,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let releases = &ext.app_releases;
    let mut section = div()
        .w_full()
        .min_w_0()
        .pt(px(12.0))
        .border_t_1()
        .border_color(theme.border_subtle)
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(
            div()
                .text_size(px(13.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text)
                .child(format!("线上全部版本（{}）", releases.len())),
        );

    if releases.is_empty() {
        return section.child(
            sunken_well(theme)
                .text_size(px(12.0))
                .text_color(theme.text_muted)
                .child("尚未拉取历史版本目录（开启联网后点击右上角「检查更新」获取签名版本清单）。"),
        );
    }

    let mut table = div()
        .w_full()
        .min_w_0()
        .rounded(theme.radius.sm)
        .border_1()
        .border_color(theme.border)
        .overflow_hidden()
        .flex()
        .flex_col()
        .child(
            div()
                .w_full()
                .min_w_0()
                .px(px(12.0))
                .py(px(8.0))
                .bg(theme.bg_sunken)
                .border_b_1()
                .border_color(theme.border)
                .flex()
                .items_center()
                .gap(px(12.0))
                .text_size(px(11.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.text_muted)
                .child(div().w(px(140.0)).flex_shrink_0().child("版本"))
                .child(div().w(px(120.0)).flex_shrink_0().child("通道"))
                .child(div().flex_1().min_w_0().child("更新说明"))
                .child(div().w(px(132.0)).flex_shrink_0().flex().justify_end().child("操作")),
        );

    for (idx, rel) in releases.iter().enumerate() {
        let short_commit = rel
            .git_commit
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(|c| {
                let n = c.len().min(7);
                format!("+g{}", &c[..n])
            });
        let notes: String = rel.notes_md.lines().take(3).collect::<Vec<_>>().join(" · ");

        let mut chan_col = div()
            .w(px(120.0))
            .flex_shrink_0()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(4.0))
            .child(div().text_size(px(12.0)).text_color(theme.text_secondary).child(channel_label(&rel.channel).to_owned()));
        if rel.preferred {
            chan_col = chan_col.child(status_badge("推荐", BadgeTone::Primary, false, theme));
        }
        if rel.security_fix {
            chan_col = chan_col.child(status_badge("安全修复", BadgeTone::Warning, false, theme));
        }
        if rel.yanked {
            chan_col = chan_col.child(status_badge("已撤回", BadgeTone::Error, false, theme));
        }

        let action_cell = if ext.can_auto_update_app && !rel.yanked && let Some(size_bytes) = rel.asset_size_bytes {
            let ver = rel.version.clone();
            let can_dl = online && ext.busy_task.is_none();
            button(
                format!("upd-rel-dl-{idx}"),
                format!("下载（{}）", format_byte_size(size_bytes)),
                ButtonVariant::Secondary,
                theme,
            )
            .h(px(26.0))
            .px(px(8.0))
            .text_size(px(11.5))
            .when(!can_dl, |b| b.opacity(0.45))
            .on_click(cx.listener(move |this, _ev, _w, cx| {
                if can_dl {
                    this.controller()
                        .dispatch_ext(StudioActionExt::DownloadAppUpdateVersion(ver.clone()));
                    cx.notify();
                }
            }))
            .into_any_element()
        } else if let Some(url) = &rel.release_page_url {
            let url_open = url.clone();
            button_with_icon(
                format!("upd-rel-open-{idx}"),
                IconName::Globe,
                "查看",
                ButtonVariant::Ghost,
                theme,
            )
            .h(px(26.0))
            .on_click(cx.listener(move |this, _ev, _w, cx| {
                this.controller()
                    .dispatch_ext(StudioActionExt::OpenExternalUrl(url_open.clone()));
                cx.notify();
            }))
            .into_any_element()
        } else {
            div().text_size(px(12.0)).text_color(theme.text_muted).child("—").into_any_element()
        };

        table = table.child(
            div()
                .w_full()
                .min_w_0()
                .px(px(12.0))
                .py(px(10.0))
                .when(idx > 0, |r| r.border_t_1().border_color(theme.border_subtle))
                .flex()
                .items_center()
                .gap(px(12.0))
                .child(
                    div()
                        .w(px(140.0))
                        .flex_shrink_0()
                        .flex()
                        .flex_wrap()
                        .items_baseline()
                        .gap(px(4.0))
                        .child(
                            mono_text(theme)
                                .text_size(px(12.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text)
                                .child(format!("v{}", rel.version)),
                        )
                        .when_some(short_commit, |d, c| {
                            d.child(mono_text(theme).text_size(px(11.0)).text_color(theme.text_muted).child(c))
                        }),
                )
                .child(chan_col)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(12.0))
                        .text_color(theme.text_secondary)
                        .child(if notes.is_empty() { "无附加说明".to_owned() } else { notes }),
                )
                .child(div().w(px(132.0)).flex_shrink_0().flex().justify_end().child(action_cell)),
        );
    }

    section = section.child(table);
    section
}
