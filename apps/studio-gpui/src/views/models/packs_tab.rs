//! 推理引擎 OLP 词库包与 ORP 规则包分页（对齐 `ExtensionPacksSection.vue`）。
//!
//! 承载实时进度条、OLP 官方推荐默认词库组合横幅、可折叠 `.olp`/`.orp` 本地导入条，
//! 以及已装包与在线目录的合并排序与列表容器（单行渲染拆分在 `packs_row.rs`）。

use std::collections::BTreeMap;

use gpui::{
    AppContext, Context, Div, Entity, FontWeight, ParentElement, StatefulInteractiveElement,
    Styled, div, px,
};
use otoha_fluent_widgets::{
    ButtonVariant, FluentTextInput, FluentTheme, IconName, TextInputEvent, button,
    button_with_icon, icon, icon_button, mono_text, panel_surface,
};

use super::packs_row::{MergedPack, render_pack_row};
use super::{ModelsViewState, is_semver_newer, render_progress_banner, text_tooltip};
use crate::data::{
    ExtensionPackKind, ExtensionPackSummary, OnlinePackEntry, StudioAction, StudioActionExt,
    StudioSnapshot, format_byte_size,
};
use crate::shell::StudioAppShell;

const RECOMMENDED_DEFAULT_LEXICONS: &[&str] = &["otoha-culture-zh", "otoha-base-zh-max"];

pub(super) fn render_packs_tab(
    kind: ExtensionPackKind,
    snap: &StudioSnapshot,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let online = snap.runtime_online;
    let busy = snap.updater_ext.busy_task.is_some();
    let is_lex = kind == ExtensionPackKind::Lexicon;
    let kind_key = if is_lex { "lexicon" } else { "rule" };
    let online_catalog = if is_lex { &snap.updater_ext.online_lexicons } else { &snap.updater_ext.online_rules };
    let installed_list: Vec<&ExtensionPackSummary> = snap.packs.iter().filter(|p| p.kind == kind).collect();

    let mut enabled_order: Vec<(&str, u32)> = installed_list
        .iter().filter(|p| p.enabled)
        .map(|p| (p.id.as_str(), p.order_index.unwrap_or(u32::MAX)))
        .collect();
    enabled_order.sort_by_key(|(id, ord)| (*ord, *id));
    let enabled_ids: Vec<String> = enabled_order.iter().map(|(id, _)| (*id).to_owned()).collect();

    let merged = merge_and_sort_packs(&installed_list, online_catalog);
    let mut out = div().w_full().min_w_0().flex().flex_col().gap(px(14.0));

    if let Some(banner) = render_progress_banner(snap.updater.progress.as_ref(), kind_key, theme) {
        out = out.child(banner);
    }
    if is_lex
        && let Some(rec) = render_recommended_bundle_banner(online, busy, &installed_list, online_catalog, theme, cx)
    {
        out = out.child(rec);
    }

    let (show_import, expanded_orp) = {
        let st = cx.default_global::<ModelsViewState>();
        (if is_lex { st.show_olp_import } else { st.show_orp_import }, st.expanded_orp_id.clone())
    };
    let update_check_enabled = snap.updater.update_check_enabled;

    let header = div()
        .w_full().min_w_0().border_b_1().border_color(theme.border_subtle).px(px(18.0)).py(px(12.0))
        .flex().flex_wrap().items_center().justify_between().gap(px(10.0))
        .child(
            div().flex().flex_wrap().items_center().gap(px(8.0))
                .child(icon(if is_lex { IconName::Package } else { IconName::Sparkles }, px(15.0), theme.text_secondary))
                .child(div().text_size(px(13.5)).font_weight(FontWeight::SEMIBOLD).text_color(theme.text).child(if is_lex { "扩展词库包" } else { "可编程规则包" }))
                .child(mono_text(theme).text_size(px(12.0)).text_color(theme.text_muted).child(format!(
                    "已启用 {} / {} · {}",
                    enabled_ids.len(),
                    installed_list.len(),
                    if is_lex { "跨模型生效" } else { "沙箱运行" }
                ))),
        )
        .child(
            div().flex().items_center().gap(px(8.0))
                .child(
                    button_with_icon(
                        format!("packs-toggle-import-{kind_key}"),
                        IconName::Plus,
                        if is_lex { "导入 .olp" } else { "导入 .orp" },
                        ButtonVariant::Secondary,
                        theme,
                    )
                    .h(px(28.0))
                    .on_click(cx.listener(move |_this, _ev, _w, cx| {
                        if online {
                            let st = cx.default_global::<ModelsViewState>();
                            if is_lex { st.show_olp_import = !st.show_olp_import; } else { st.show_orp_import = !st.show_orp_import; }
                            cx.notify();
                        }
                    })),
                )
                .child(
                    icon_button(format!("packs-refresh-{kind_key}"), IconName::RefreshCw, ButtonVariant::Secondary, theme)
                        .size(px(28.0)).tooltip(text_tooltip("刷新本地与官方目录", *theme))
                        .on_click(cx.listener(move |this, _ev, _w, cx| {
                            if online {
                                let act = if update_check_enabled { StudioAction::CheckUpdatesNow } else { StudioAction::Refresh };
                                this.run_action_async(act, cx);
                            }
                        })),
                ),
        );

    let mut card = panel_surface(theme).w_full().min_w_0().overflow_hidden().flex().flex_col().child(header);
    if show_import {
        card = card.child(render_pack_import_bar(kind, online, theme, cx));
    }

    if merged.is_empty() {
        card = card.child(
            div().px(px(18.0)).py(px(32.0)).flex().justify_center()
                .text_size(px(12.0)).text_color(theme.text_muted)
                .child(if is_lex {
                    "暂无扩展词库包，可点击右上角刷新目录或导入本地 .olp。"
                } else {
                    "暂无规则包，可点击右上角刷新目录或导入本地 .orp。"
                }),
        );
    } else {
        for (idx, item) in merged.iter().enumerate() {
            let detail = if !is_lex { snap.orp_details.iter().find(|d| d.rule_id == item.id) } else { None };
            card = card.child(render_pack_row(
                idx, kind, online, busy, item, &enabled_ids, detail,
                expanded_orp.as_deref() == Some(item.id.as_str()), theme, cx,
            ));
        }
    }

    out.child(card)
}

fn render_recommended_bundle_banner(
    online: bool,
    busy: bool,
    installed: &[&ExtensionPackSummary],
    remote: &[OnlinePackEntry],
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Option<Div> {
    let missing: Vec<&OnlinePackEntry> = RECOMMENDED_DEFAULT_LEXICONS
        .iter()
        .filter_map(|id| {
            if installed.iter().any(|p| p.id == *id && p.valid) { return None; }
            remote.iter().find(|r| r.id == *id && !r.deprecated)
        })
        .collect();
    if missing.is_empty() { return None; }

    let names = missing.iter().map(|r| if r.display_name.is_empty() { r.id.as_str() } else { r.display_name.as_str() }).collect::<Vec<_>>().join(" + ");
    let total_bytes: u64 = missing.iter().map(|r| r.size_bytes).sum();
    let ids: Vec<String> = missing.iter().map(|r| r.id.clone()).collect();

    let mut btn = button_with_icon("packs-install-rec-olp", IconName::Globe, "安装推荐组合", ButtonVariant::Primary, theme).h(px(30.0));
    if !online || busy {
        btn = btn.opacity(0.45);
    } else {
        btn = btn.on_click(cx.listener(move |this, _ev, _w, cx| {
            for id in &ids {
                this.run_action_ext_async(StudioActionExt::DownloadOnlinePack { kind: ExtensionPackKind::Lexicon, id: id.clone() }, cx);
            }
        }));
    }

    Some(
        div()
            .w_full().min_w_0().rounded(theme.radius.md).border_1()
            .border_color(theme.primary.opacity(0.35)).bg(theme.primary_bg.opacity(0.5))
            .px(px(16.0)).py(px(12.0)).flex().flex_wrap().items_center().justify_between().gap(px(12.0))
            .child(
                div().flex_1().min_w_0().flex().flex_col().gap(px(2.0))
                    .child(
                        div().flex().items_center().gap(px(6.0))
                            .child(icon(IconName::Sparkles, px(14.0), theme.primary))
                            .child(div().text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).text_color(theme.text).child("推荐安装官方默认词库组合")),
                    )
                    .child(div().text_size(px(11.5)).text_color(theme.text_secondary).child(format!("{names}（约 {}）", format_byte_size(total_bytes)))),
            )
            .child(btn),
    )
}

fn render_pack_import_bar(
    kind: ExtensionPackKind,
    online: bool,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let is_lex = kind == ExtensionPackKind::Lexicon;
    let input = ensure_pack_import_input(kind, *theme, cx);
    let can_submit = online && !input.read(cx).text().trim().is_empty();
    let input_ref = input.clone();

    let mut submit_btn = button(if is_lex { "olp-import-submit" } else { "orp-import-submit" }, "导入并启用", ButtonVariant::Primary, theme).h(px(28.0));
    if !can_submit {
        submit_btn = submit_btn.opacity(0.45);
    } else {
        submit_btn = submit_btn.on_click(cx.listener(move |this, _ev, _w, cx| {
            let path = input_ref.read(cx).text().trim().to_owned();
            if !path.is_empty() {
                this.run_action_async(StudioAction::ImportLocalAsset(path), cx);
                input_ref.update(cx, |i, cx| i.set_text("", cx));
                let st = cx.default_global::<ModelsViewState>();
                if is_lex { st.show_olp_import = false; } else { st.show_orp_import = false; }
            }
        }));
    }

    div()
        .w_full().min_w_0().border_b_1().border_color(theme.border_subtle)
        .bg(theme.bg_sunken.opacity(0.5)).px(px(18.0)).py(px(10.0))
        .flex().flex_wrap().items_center().gap(px(8.0))
        .child(div().flex_1().min_w(px(200.0)).child(input))
        .child(submit_btn)
        .child(
            icon_button(if is_lex { "olp-import-cancel" } else { "orp-import-cancel" }, IconName::X, ButtonVariant::Ghost, theme)
                .size(px(26.0)).tooltip(text_tooltip("取消", *theme))
                .on_click(cx.listener(move |_this, _ev, _w, cx| {
                    let st = cx.default_global::<ModelsViewState>();
                    if is_lex { st.show_olp_import = false; } else { st.show_orp_import = false; }
                    cx.notify();
                })),
        )
}

fn merge_and_sort_packs<'a>(
    installed: &[&'a ExtensionPackSummary],
    remote: &'a [OnlinePackEntry],
) -> Vec<MergedPack<'a>> {
    let mut map: BTreeMap<String, MergedPack<'a>> = BTreeMap::new();
    for &inst in installed {
        map.insert(inst.id.clone(), MergedPack {
            id: inst.id.clone(), installed: Some(inst), remote: None, has_update: false,
            display_name: if inst.name.is_empty() { inst.id.clone() } else { inst.name.clone() },
            description: inst.description.clone(), role: inst.role.clone(),
            domain_tags: inst.domain_tags.clone(), permissions: inst.permissions.clone(),
            license: inst.license.clone(), size_bytes: inst.size_bytes,
        });
    }
    for rel in remote {
        if let Some(entry) = map.get_mut(&rel.id) {
            entry.remote = Some(rel);
            entry.has_update = !rel.deprecated
                && entry.installed.is_some_and(|i| i.valid && is_semver_newer(&rel.version, &i.version));
            if entry.description.is_empty() && !rel.summary.is_empty() { entry.description = rel.summary.clone(); }
            if entry.domain_tags.is_empty() { entry.domain_tags = rel.domain_tags.clone(); }
            if entry.permissions.is_empty() { entry.permissions = rel.permissions.clone(); }
            if entry.license.is_empty() { entry.license = rel.license.clone(); }
        } else if !rel.deprecated {
            map.insert(rel.id.clone(), MergedPack {
                id: rel.id.clone(), installed: None, remote: Some(rel), has_update: false,
                display_name: if rel.display_name.is_empty() { rel.id.clone() } else { rel.display_name.clone() },
                description: rel.summary.clone(), role: rel.role.clone(),
                domain_tags: rel.domain_tags.clone(), permissions: rel.permissions.clone(),
                license: rel.license.clone(), size_bytes: rel.size_bytes,
            });
        }
    }
    let mut list: Vec<MergedPack<'a>> = map.into_values().collect();
    list.sort_by(|a, b| {
        let rank = |m: &MergedPack<'_>| match m.installed { Some(i) if i.enabled => 0u8, Some(_) => 1u8, None => 2u8 };
        rank(a).cmp(&rank(b))
            .then_with(|| m_ord(a).cmp(&m_ord(b)))
            .then_with(|| a.id.cmp(&b.id))
    });
    list
}

fn m_ord(m: &MergedPack<'_>) -> u32 {
    m.installed.and_then(|i| i.order_index).unwrap_or(u32::MAX)
}

fn ensure_pack_import_input(kind: ExtensionPackKind, theme: FluentTheme, cx: &mut Context<StudioAppShell>) -> Entity<FluentTextInput> {
    let is_lex = kind == ExtensionPackKind::Lexicon;
    {
        let st = cx.default_global::<ModelsViewState>();
        if let Some(existing) = if is_lex { &st.olp_import_input } else { &st.orp_import_input } {
            return existing.clone();
        }
    }
    let placeholder = if is_lex { "输入本地 .olp 文件或已解包目录绝对路径…" } else { "输入本地 .orp 文件或已解包目录绝对路径…" };
    let created = cx.new(|cx| FluentTextInput::new(placeholder, theme, cx));
    cx.subscribe(&created, move |this, entity, ev: &TextInputEvent, cx| {
        if let TextInputEvent::Submitted(raw) = ev {
            let path = raw.trim().to_owned();
            let online = this.controller().with_state(|s| s.snapshot.runtime_online);
            if online && !path.is_empty() {
                this.run_action_async(StudioAction::ImportLocalAsset(path), cx);
                entity.update(cx, |i, cx| i.set_text("", cx));
                let st = cx.default_global::<ModelsViewState>();
                if is_lex { st.show_olp_import = false; } else { st.show_orp_import = false; }
            }
        }
    })
    .detach();
    let st = cx.default_global::<ModelsViewState>();
    if is_lex { st.olp_import_input = Some(created.clone()); } else { st.orp_import_input = Some(created.clone()); }
    created
}
