//! 更新中心「历史版本与更新说明」折叠表格面板。

use gpui::{
    Context, Div, FontWeight, IntoElement, ParentElement, Styled, div, px,
};
use otoha_fluent_widgets::{BadgeTone, FluentTheme, disclosure_section, status_badge, sunken_well};

use super::UpdatesViewState;
use crate::data::AppReleaseHistoryItem;
use crate::shell::StudioAppShell;

pub(super) fn render_releases_panel(
    releases: &[AppReleaseHistoryItem],
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let expanded = cx.default_global::<UpdatesViewState>().releases_expanded;
    let mut body = sunken_well(theme).w_full().min_w_0().flex().flex_col().gap(px(10.0));
    if releases.is_empty() {
        body = body.child(
            div()
                .text_size(px(12.0))
                .text_color(theme.text_muted)
                .child("尚未拉取历史版本目录（点击上方「检查更新」获取签名版本清单）。"),
        );
    } else {
        for rel in releases {
            let mut badges = div().flex().flex_wrap().items_center().gap(px(6.0))
                .child(status_badge(rel.channel.clone(), BadgeTone::Neutral, false, theme));
            if rel.preferred {
                badges = badges.child(status_badge("推荐", BadgeTone::Primary, true, theme));
            }
            if rel.security_fix {
                badges = badges.child(status_badge("安全修复", BadgeTone::Warning, true, theme));
            }
            if rel.yanked {
                badges = badges.child(status_badge("已撤回", BadgeTone::Error, true, theme));
            }
            let notes: String = rel.notes_md.lines().take(4).collect::<Vec<_>>().join(" · ");
            body = body.child(
                div()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(3.0))
                    .pb(px(8.0))
                    .border_b_1()
                    .border_color(theme.border_subtle)
                    .child(
                        div()
                            .w_full()
                            .min_w_0()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .justify_between()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(
                                        div()
                                            .font_family(theme.font_mono)
                                            .text_size(px(13.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(theme.text)
                                            .child(format!("v{}", rel.version)),
                                    )
                                    .child(badges),
                            )
                            .child(
                                div()
                                    .font_family(theme.font_mono)
                                    .text_size(px(11.0))
                                    .text_color(theme.text_muted)
                                    .child(rel.published_at.clone()),
                            ),
                    )
                    .child(
                        div()
                            .w_full()
                            .min_w_0()
                            .text_size(px(12.0))
                            .text_color(theme.text_secondary)
                            .child(if notes.is_empty() { "无附加说明".to_owned() } else { notes }),
                    ),
            );
        }
    }

    div().w_full().min_w_0().child(disclosure_section(
        "upd-releases-history-fold",
        format!("历史版本与更新说明（{}）", releases.len()),
        Some("展示已验签目录中的全部应用发行版本与关键变更".into()),
        None,
        expanded,
        theme,
        |_w, cx| {
            let st = cx.default_global::<UpdatesViewState>();
            st.releases_expanded = !st.releases_expanded;
        },
        body.into_any_element(),
    ))
}
