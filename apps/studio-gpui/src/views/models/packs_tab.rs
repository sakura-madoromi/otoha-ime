//! 推理引擎 OLP 词库包与 ORP 规则包分页（启停、优先级排序、卸载、在线下载与动态参数）。

use gpui::{
    Context, Div, FontWeight, IntoElement, ParentElement, StatefulInteractiveElement, Styled, div,
    px,
};
use otoha_fluent_widgets::{
    BadgeTone, ButtonVariant, FluentTheme, button, disclosure_section, panel_surface,
    status_badge, sunken_well, toggle_switch,
};

use super::ModelsViewState;
use crate::data::{
    ExtensionPackKind, ExtensionPackSummary, OnlinePackEntry, OrpPackDetail, StudioAction,
    StudioActionExt,
};
use crate::shell::StudioAppShell;

pub(super) fn render_packs_tab(
    kind: ExtensionPackKind,
    online: bool,
    all_packs: &[ExtensionPackSummary],
    orp_details: &[OrpPackDetail],
    online_catalog: &[OnlinePackEntry],
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let mut installed: Vec<&ExtensionPackSummary> =
        all_packs.iter().filter(|p| p.kind == kind).collect();
    installed.sort_by_key(|p| (!p.enabled, p.order_index.unwrap_or(u32::MAX), p.id.as_str()));

    let enabled_ids: Vec<String> = installed
        .iter()
        .filter(|p| p.enabled)
        .map(|p| p.id.clone())
        .collect();

    let expanded_orp = cx.default_global::<ModelsViewState>().expanded_orp_id.clone();
    let kind_label = if kind == ExtensionPackKind::Lexicon { "OLP 词库包" } else { "ORP 规则包" };

    let mut list_box = div().w_full().min_w_0().flex().flex_col().gap(px(10.0));
    if installed.is_empty() {
        list_box = list_box.child(
            panel_surface(theme)
                .w_full()
                .p(px(16.0))
                .text_size(px(12.5))
                .text_color(theme.text_muted)
                .child(format!("尚未安装本地{kind_label}，可从下方官方目录一键下载安装。")),
        );
    } else {
        for (idx, pack) in installed.iter().enumerate() {
            let pid = pack.id.clone();
            let pid_rm = pack.id.clone();
            let next_enabled = !pack.enabled;
            let pos_in_enabled = enabled_ids.iter().position(|x| x == &pack.id);

            let mut badges = div().flex().flex_wrap().items_center().gap(px(6.0))
                .child(status_badge(format!("v{}", pack.version), BadgeTone::Neutral, false, theme))
                .child(status_badge(format!("{} 条", pack.entry_count), BadgeTone::Info, false, theme));
            if !pack.role.is_empty() {
                badges = badges.child(status_badge(pack.role.clone(), BadgeTone::Primary, false, theme));
            }
            if pack.has_tripped_script {
                badges = badges.child(status_badge("脚本已熔断", BadgeTone::Error, true, theme));
            }
            if !pack.valid {
                badges = badges.child(status_badge("校验异常", BadgeTone::Error, true, theme));
            }

            let mut controls = div().flex_shrink_0().flex().items_center().gap(px(6.0));
            if let Some(pos) = pos_in_enabled {
                if pos > 0 {
                    let mut up = enabled_ids.clone();
                    up.swap(pos, pos - 1);
                    controls = controls.child(
                        button(format!("pack-up-{idx}"), "上移", ButtonVariant::Ghost, theme)
                            .h(px(26.0))
                            .on_click(cx.listener(move |this, _ev, _w, cx| {
                                if online {
                                    this.controller().dispatch(StudioAction::Ext(Box::new(
                                        StudioActionExt::ReorderPacks { kind, ordered_ids: up.clone() },
                                    )));
                                    cx.notify();
                                }
                            })),
                    );
                }
                if pos + 1 < enabled_ids.len() {
                    let mut dn = enabled_ids.clone();
                    dn.swap(pos, pos + 1);
                    controls = controls.child(
                        button(format!("pack-dn-{idx}"), "下移", ButtonVariant::Ghost, theme)
                            .h(px(26.0))
                            .on_click(cx.listener(move |this, _ev, _w, cx| {
                                if online {
                                    this.controller().dispatch(StudioAction::Ext(Box::new(
                                        StudioActionExt::ReorderPacks { kind, ordered_ids: dn.clone() },
                                    )));
                                    cx.notify();
                                }
                            })),
                    );
                }
            }
            controls = controls
                .child(
                    toggle_switch(format!("pack-sw-{idx}"), pack.enabled, !online, theme).on_click(
                        cx.listener(move |this, _ev, _w, cx| {
                            if online {
                                this.controller().dispatch(StudioAction::TogglePack {
                                    id: pid.clone(),
                                    enabled: next_enabled,
                                });
                                cx.notify();
                            }
                        }),
                    ),
                )
                .child(
                    button(format!("pack-rm-{idx}"), "卸载", ButtonVariant::Ghost, theme)
                        .h(px(26.0))
                        .on_click(cx.listener(move |this, _ev, _w, cx| {
                            if online {
                                this.controller().dispatch(StudioAction::Ext(Box::new(
                                    StudioActionExt::RemovePack { kind, id: pid_rm.clone() },
                                )));
                                cx.notify();
                            }
                        })),
                );

            let mut card = panel_surface(theme)
                .w_full()
                .min_w_0()
                .p(px(14.0))
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(
                    div().w_full().min_w_0().flex().flex_wrap().items_center().justify_between().gap(px(10.0))
                        .child(
                            div().flex_1().min_w_0().flex().flex_col().gap(px(4.0))
                                .child(
                                    div().flex().flex_wrap().items_center().gap(px(8.0))
                                        .child(div().text_size(px(13.0)).font_weight(FontWeight::SEMIBOLD).text_color(theme.text).child(pack.name.clone()))
                                        .child(badges),
                                )
                                .child(div().text_size(px(11.5)).text_color(theme.text_muted).child(if pack.description.is_empty() { pack.id.clone() } else { pack.description.clone() })),
                        )
                        .child(controls),
                );

            if kind == ExtensionPackKind::Rule
                && let Some(detail) = orp_details.iter().find(|d| d.rule_id == pack.id)
                && (!detail.settings.is_empty() || detail.health.iter().any(|h| h.tripped))
            {
                let is_open = expanded_orp.as_deref() == Some(pack.id.as_str());
                let rid_toggle = pack.id.clone();
                card = card.child(disclosure_section(
                    format!("orp-detail-{idx}"),
                    "动态参数与脚本健康状态",
                    Some(format!("{} 项可调参数 · {} 个脚本", detail.settings.len(), detail.health.len()).into()),
                    None,
                    is_open,
                    theme,
                    move |_w, cx| {
                        let st = cx.default_global::<ModelsViewState>();
                        st.expanded_orp_id = if is_open { None } else { Some(rid_toggle.clone()) };
                    },
                    render_orp_detail_body(online, detail, theme, cx).into_any_element(),
                ));
            }
            list_box = list_box.child(card);
        }
    }

    let missing_recommended: Vec<String> = online_catalog
        .iter()
        .filter(|e| !e.deprecated && e.compatible && !installed.iter().any(|p| p.id == e.id))
        .take(3)
        .map(|e| e.id.clone())
        .collect();

    let mut online_box = panel_surface(theme)
        .w_full()
        .min_w_0()
        .p(px(14.0))
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(
            div().w_full().min_w_0().flex().flex_wrap().items_center().justify_between().gap(px(8.0))
                .child(div().text_size(px(13.0)).font_weight(FontWeight::SEMIBOLD).text_color(theme.text).child(format!("官方在线{kind_label}目录")))
                .child(if missing_recommended.is_empty() {
                    status_badge("已同步", BadgeTone::Signal, true, theme).into_any_element()
                } else {
                    let ids = missing_recommended.clone();
                    button(format!("packs-install-rec-{kind_label}"), "安装推荐组合", ButtonVariant::Secondary, theme)
                        .h(px(28.0))
                        .on_click(cx.listener(move |this, _ev, _w, cx| {
                            for id in &ids {
                                this.controller().dispatch(StudioAction::Ext(Box::new(
                                    StudioActionExt::DownloadOnlinePack { kind, id: id.clone() },
                                )));
                            }
                            cx.notify();
                        }))
                        .into_any_element()
                }),
        );

    if online_catalog.is_empty() {
        online_box = online_box.child(
            div().text_size(px(12.0)).text_color(theme.text_muted).child("尚未获取在线目录（可在「检查更新」开启联网检查后拉取）。"),
        );
    } else {
        for (idx, item) in online_catalog.iter().filter(|e| !e.deprecated).enumerate() {
            let is_inst = installed.iter().any(|p| p.id == item.id);
            let dl_id = item.id.clone();
            let size_kib = item.size_bytes as f64 / 1024.0;
            let act = if is_inst {
                status_badge("已安装", BadgeTone::Signal, true, theme).into_any_element()
            } else if !item.compatible {
                status_badge("不兼容", BadgeTone::Error, false, theme).into_any_element()
            } else {
                button(format!("online-pack-dl-{kind_label}-{idx}"), "下载安装", ButtonVariant::Primary, theme)
                    .h(px(26.0))
                    .on_click(cx.listener(move |this, _ev, _w, cx| {
                        this.controller().dispatch(StudioAction::Ext(Box::new(
                            StudioActionExt::DownloadOnlinePack { kind, id: dl_id.clone() },
                        )));
                        cx.notify();
                    }))
                    .into_any_element()
            };
            online_box = online_box.child(
                sunken_well(theme).w_full().min_w_0().flex().flex_wrap().items_center().justify_between().gap(px(10.0))
                    .child(
                        div().flex_1().min_w_0().flex().flex_col().gap(px(2.0))
                            .child(
                                div().flex().flex_wrap().items_center().gap(px(6.0))
                                    .child(div().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).text_color(theme.text).child(item.display_name.clone()))
                                    .child(status_badge(format!("v{}", item.version), BadgeTone::Neutral, false, theme))
                                    .child(status_badge(format!("{size_kib:.0} KiB"), BadgeTone::Info, false, theme)),
                            )
                            .child(div().text_size(px(11.5)).text_color(theme.text_muted).child(if item.summary.is_empty() { item.id.clone() } else { item.summary.clone() })),
                    )
                    .child(div().flex_shrink_0().child(act)),
            );
        }
    }

    div().w_full().min_w_0().flex().flex_col().gap(px(14.0)).child(list_box).child(online_box)
}

fn render_orp_detail_body(
    online: bool,
    detail: &OrpPackDetail,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let mut well = sunken_well(theme).w_full().min_w_0().flex().flex_col().gap(px(8.0));
    for h in detail.health.iter().filter(|h| h.tripped) {
        well = well.child(
            div().w_full().min_w_0().flex().flex_wrap().items_center().gap(px(8.0))
                .child(status_badge("熔断", BadgeTone::Error, true, theme))
                .child(div().text_size(px(12.0)).text_color(theme.error).child(format!(
                    "脚本 {} 已熔断：{}",
                    h.script_id,
                    h.trip_reason.as_deref().unwrap_or("执行超时或异常")
                ))),
        );
    }
    for (idx, s) in detail.settings.iter().enumerate() {
        let cur = detail
            .effective_settings
            .get(&s.key)
            .cloned()
            .unwrap_or_else(|| s.default_json.clone());
        let rid = detail.rule_id.clone();
        let key = s.key.clone();
        let control = if s.value_type == "bool" {
            let val = cur == "true";
            toggle_switch(format!("orp-s-{}-{idx}", detail.rule_id), val, !online, theme)
                .on_click(cx.listener(move |this, _ev, _w, cx| {
                    if online {
                        this.controller().dispatch(StudioAction::Ext(Box::new(
                            StudioActionExt::UpdateOrpSetting {
                                rule_id: rid.clone(),
                                key: key.clone(),
                                value_json: if val { "false" } else { "true" }.to_owned(),
                            },
                        )));
                        cx.notify();
                    }
                }))
                .into_any_element()
        } else {
            status_badge(cur, BadgeTone::Neutral, false, theme).into_any_element()
        };
        well = well.child(
            div().w_full().min_w_0().flex().items_center().justify_between().gap(px(10.0))
                .child(
                    div().flex_1().min_w_0().flex().flex_col().gap(px(1.0))
                        .child(div().text_size(px(12.0)).font_weight(FontWeight::MEDIUM).text_color(theme.text).child(if s.label.is_empty() { s.key.clone() } else { s.label.clone() }))
                        .child(div().text_size(px(11.0)).text_color(theme.text_muted).child(s.description.clone())),
                )
                .child(div().flex_shrink_0().child(control)),
        );
    }
    well
}
