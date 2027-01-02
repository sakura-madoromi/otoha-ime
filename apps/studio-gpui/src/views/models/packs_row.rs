//! 单个 OLP 词库包 / ORP 规则包行渲染器（优先级序号、熔断告警、热升级、上下重排与嵌入式参数入口）。

use gpui::{
    Context, Div, FontWeight, InteractiveElement, ParentElement, StatefulInteractiveElement,
    Styled, div, px,
};
use otoha_fluent_widgets::{
    BadgeTone, ButtonVariant, FluentTheme, IconName, button_with_icon, icon, icon_button,
    icon_rotated, mono_text, status_badge, toggle_switch,
};

use super::orp_settings::{load_orp_draft, render_orp_settings_well};
use super::{ModelsViewState, text_tooltip};
use crate::data::{
    ExtensionPackKind, ExtensionPackSummary, OnlinePackEntry, OrpPackDetail, StudioAction,
    StudioActionExt, format_byte_size,
};
use crate::shell::StudioAppShell;

pub(super) struct MergedPack<'a> {
    pub(super) id: String,
    pub(super) installed: Option<&'a ExtensionPackSummary>,
    pub(super) remote: Option<&'a OnlinePackEntry>,
    pub(super) has_update: bool,
    pub(super) display_name: String,
    pub(super) description: String,
    pub(super) role: String,
    pub(super) domain_tags: Vec<String>,
    pub(super) permissions: Vec<String>,
    pub(super) license: String,
    pub(super) size_bytes: u64,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_pack_row(
    idx: usize,
    kind: ExtensionPackKind,
    online: bool,
    busy: bool,
    item: &MergedPack<'_>,
    enabled_ids: &[String],
    orp_detail: Option<&OrpPackDetail>,
    orp_open: bool,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let is_lex = kind == ExtensionPackKind::Lexicon;
    let tip = if item.license.is_empty() { format!("ID：{}", item.id) } else { format!("ID：{} · {}", item.id, item.license) };

    let mut title_line = div().flex().flex_wrap().items_center().gap(px(7.0));
    if let Some(inst) = item.installed.filter(|p| p.enabled)
        && let Some(ord) = inst.order_index
    {
        title_line = title_line.child(
            mono_text(theme).text_size(px(11.5)).font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.primary).child(format!("#{}", ord + 1)),
        );
    }
    title_line = title_line.child(
        div().text_size(px(13.5)).font_weight(FontWeight::MEDIUM).text_color(theme.text).child(item.display_name.clone()),
    );
    if is_lex && !item.role.is_empty() {
        title_line = title_line.child(div().text_size(px(11.5)).text_color(theme.text_muted).child(role_label(&item.role).to_owned()));
    }
    if item.has_update && let Some(rem) = item.remote {
        title_line = title_line.child(status_badge(format!("可更新 v{}", rem.version), BadgeTone::Signal, false, theme));
    }
    let tripped: Vec<_> = orp_detail.map(|d| d.health.iter().filter(|h| h.tripped).collect()).unwrap_or_default();
    if !tripped.is_empty() || item.installed.is_some_and(|p| p.has_tripped_script) {
        title_line = title_line.child(status_badge("安全熔断", BadgeTone::Warning, true, theme));
    }

    let ver_seg = if let Some(inst) = item.installed {
        if is_lex { format!("v{}", inst.version) } else {
            let scripts = if inst.script_count > 0 { inst.script_count } else { inst.entry_count };
            format!("v{} · {scripts} 脚本", inst.version)
        }
    } else if let Some(rem) = item.remote { format!("v{}", rem.version) } else { "—".to_owned() };

    let mut meta_parts = vec![ver_seg, format_byte_size(item.size_bytes)];
    if is_lex && !item.domain_tags.is_empty() {
        meta_parts.push(item.domain_tags.join(" / "));
    } else if !is_lex && !item.permissions.is_empty() {
        let perms = item.permissions.iter().map(|p| permission_label(p)).collect::<Vec<_>>().join("、");
        meta_parts.push(format!("权限：{perms}"));
    }

    let mut left = div().flex_1().min_w_0().flex().flex_col().gap(px(4.0)).child(title_line);
    if !item.description.is_empty() {
        left = left.child(div().text_size(px(12.0)).text_color(theme.text_muted).child(item.description.clone()));
    }
    left = left.child(mono_text(theme).text_size(px(11.0)).text_color(theme.text_muted).child(meta_parts.join(" · ")));

    if let Some(inst) = item.installed.filter(|p| !p.valid) {
        left = left.child(
            div().flex().items_center().gap(px(6.0)).text_size(px(11.5)).text_color(theme.error)
                .child(icon(IconName::AlertTriangle, px(13.0), theme.error))
                .child(format!(
                    "{}：{}",
                    if is_lex { "包校验异常" } else { "规则包校验异常" },
                    inst.error.as_deref().filter(|s| !s.is_empty()).unwrap_or("文件损坏或不兼容")
                )),
        );
    }
    if !tripped.is_empty() {
        let summary = tripped.iter().map(|h| match h.trip_reason.as_deref().filter(|s| !s.is_empty()) {
            Some(r) => format!("{}（{r}）", h.script_id),
            None => h.script_id.clone(),
        }).collect::<Vec<_>>().join("、");
        left = left.child(
            div().mt(px(4.0)).rounded(theme.radius.sm).border_1()
                .border_color(theme.warning.opacity(0.4)).bg(theme.warning_bg)
                .px(px(10.0)).py(px(6.0)).flex().items_start().gap(px(6.0))
                .text_size(px(11.0)).text_color(theme.warning)
                .child(div().pt(px(1.0)).child(icon(IconName::AlertTriangle, px(13.0), theme.warning)))
                .child(div().flex_1().min_w_0().child(format!(
                    "以下脚本因超预算或运行异常已触发安全熔断（已自动旁路，不影响打字）：{summary}"
                ))),
        );
    }

    let controls = render_pack_controls(idx, kind, online, busy, item, enabled_ids, orp_detail, orp_open, theme, cx);
    let mut wrapper = div().w_full().min_w_0().flex().flex_col();
    if idx > 0 { wrapper = wrapper.border_t_1().border_color(theme.border_subtle); }
    wrapper = wrapper.child(
        div()
            .id(format!("pack-row-{}-{idx}", item.id))
            .w_full().min_w_0().px(px(18.0)).py(px(13.0))
            .flex().flex_wrap().items_center().justify_between().gap(px(12.0))
            .tooltip(text_tooltip(tip, *theme))
            .child(left).child(controls),
    );
    if !is_lex && orp_open && let Some(detail) = orp_detail && !detail.settings.is_empty() {
        wrapper = wrapper.child(render_orp_settings_well(online, detail, theme, cx));
    }
    wrapper
}

#[allow(clippy::too_many_arguments)]
fn render_pack_controls(
    idx: usize,
    kind: ExtensionPackKind,
    online: bool,
    busy: bool,
    item: &MergedPack<'_>,
    enabled_ids: &[String],
    orp_detail: Option<&OrpPackDetail>,
    orp_open: bool,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let mut controls = div().flex_shrink_0().flex().flex_wrap().items_center().gap(px(6.0));
    if let Some(inst) = item.installed.filter(|p| p.enabled) {
        let pos = enabled_ids.iter().position(|x| x == &inst.id);
        let mut up_btn = div()
            .id(format!("pack-up-{}-{idx}", inst.id)).size(px(26.0))
            .flex().items_center().justify_center().tooltip(text_tooltip("提高优先级", *theme))
            .child(icon_rotated(IconName::ChevronDown, px(13.0), theme.text_secondary, std::f32::consts::PI));
        if online && let Some(p) = pos.filter(|&p| p > 0) {
            let mut next_ids = enabled_ids.to_vec();
            next_ids.swap(p, p - 1);
            up_btn = up_btn.cursor_pointer().on_click(cx.listener(move |this, _ev, _w, cx| {
                this.controller().dispatch_ext(StudioActionExt::ReorderPacks { kind, ordered_ids: next_ids.clone() });
                cx.notify();
            }));
        } else { up_btn = up_btn.opacity(0.35); }

        let mut dn_btn = div()
            .id(format!("pack-dn-{}-{idx}", inst.id)).size(px(26.0))
            .border_l_1().border_color(theme.border)
            .flex().items_center().justify_center().tooltip(text_tooltip("降低优先级", *theme))
            .child(icon(IconName::ChevronDown, px(13.0), theme.text_secondary));
        if online && let Some(p) = pos.filter(|&p| p + 1 < enabled_ids.len()) {
            let mut next_ids = enabled_ids.to_vec();
            next_ids.swap(p, p + 1);
            dn_btn = dn_btn.cursor_pointer().on_click(cx.listener(move |this, _ev, _w, cx| {
                this.controller().dispatch_ext(StudioActionExt::ReorderPacks { kind, ordered_ids: next_ids.clone() });
                cx.notify();
            }));
        } else { dn_btn = dn_btn.opacity(0.35); }

        controls = controls.child(
            div().rounded(theme.radius.sm).border_1().border_color(theme.border).bg(theme.bg_sunken)
                .flex().items_center().child(up_btn).child(dn_btn),
        );
    }

    if kind == ExtensionPackKind::Rule
        && item.installed.is_some_and(|p| p.valid)
        && let Some(detail) = orp_detail
        && !detail.settings.is_empty()
    {
        let (detail_owned, rid, theme_copy) = (detail.clone(), item.id.clone(), *theme);
        controls = controls.child(
            button_with_icon(
                format!("orp-cfg-btn-{}-{idx}", item.id), IconName::Sliders,
                if orp_open { "收起" } else { "参数" }, ButtonVariant::Secondary, theme,
            )
            .h(px(28.0))
            .on_click(cx.listener(move |_this, _ev, _w, cx| {
                if cx.default_global::<ModelsViewState>().expanded_orp_id.as_deref() == Some(rid.as_str()) {
                    cx.default_global::<ModelsViewState>().expanded_orp_id = None;
                } else {
                    load_orp_draft(&detail_owned, theme_copy, cx);
                    cx.default_global::<ModelsViewState>().expanded_orp_id = Some(rid.clone());
                }
                cx.notify();
            })),
        );
    }

    if item.remote.is_some() && (item.installed.is_none() || item.has_update) {
        let dl_id = item.id.clone();
        let mut dl_btn = button_with_icon(
            format!("pack-dl-{}-{idx}", item.id), IconName::Globe,
            if item.installed.is_some() { "更新" } else { "安装" }, ButtonVariant::Primary, theme,
        ).h(px(28.0));
        if !online || busy { dl_btn = dl_btn.opacity(0.45); } else {
            dl_btn = dl_btn.on_click(cx.listener(move |this, _ev, _w, cx| {
                this.run_action_ext_async(StudioActionExt::DownloadOnlinePack { kind, id: dl_id.clone() }, cx);
            }));
        }
        controls = controls.child(dl_btn);
    }

    if let Some(inst) = item.installed.filter(|p| p.valid) {
        let (pid, next_en) = (inst.id.clone(), !inst.enabled);
        controls = controls.child(
            toggle_switch(format!("pack-sw-{}-{idx}", inst.id), inst.enabled, !online, theme).on_click(
                cx.listener(move |this, _ev, _w, cx| {
                    if online {
                        this.controller().dispatch(StudioAction::TogglePack { id: pid.clone(), enabled: next_en });
                        cx.notify();
                    }
                }),
            ),
        );
    }

    if let Some(inst) = item.installed {
        let pid_rm = inst.id.clone();
        controls = controls.child(
            icon_button(format!("pack-rm-{}-{idx}", inst.id), IconName::Trash, ButtonVariant::CloseGhost, theme)
                .size(px(28.0))
                .tooltip(text_tooltip(if kind == ExtensionPackKind::Lexicon { "卸载词库包" } else { "卸载规则包" }, *theme))
                .on_click(cx.listener(move |this, _ev, _w, cx| {
                    if online {
                        this.controller().dispatch_ext(StudioActionExt::RemovePack { kind, id: pid_rm.clone() });
                        cx.notify();
                    }
                })),
        );
    }
    controls
}

fn role_label(role: &str) -> &str {
    match role {
        "base" => "基础词库",
        "domain" => "领域词库",
        "patch" => "纠错补丁",
        "mapping" => "映射扩展",
        other => other,
    }
}

fn permission_label(perm: &str) -> &str {
    match perm {
        "read_app_context" => "读取焦点应用",
        "read_surrounding_text" => "读取光标周边文本",
        "read_clock" => "读取本地时钟",
        "rewrite_commit" => "改写上屏文本",
        other => other,
    }
}
