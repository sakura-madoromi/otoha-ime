//! 嵌入式 ORP 规则包全类型动态参数编辑器（`bool` / `enum` / `int` / `float` / `string`）。
//!
//! 渲染为规则包行内下沉凹槽（`border_t_1 bg_sunken`，避免卡片嵌套卡片），
//! 支持草稿编辑、范围钳制、「恢复默认」与「保存并热生效」（`UpdateOrpSettingsBatch`）。

use std::collections::BTreeMap;

use gpui::{
    AppContext, Context, Div, Entity, FontWeight, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div, px,
};
use otoha_fluent_widgets::{
    ButtonVariant, FluentTextInput, FluentTheme, IconName, SegmentOption, button,
    button_with_icon, icon_button, segmented_control_disabled, toggle_switch,
};

use super::ModelsViewState;
use crate::data::{OrpPackDetail, OrpSettingSchema, StudioActionExt};
use crate::shell::StudioAppShell;

pub(super) fn load_orp_draft(detail: &OrpPackDetail, theme: FluentTheme, cx: &mut Context<StudioAppShell>) {
    let mut draft = BTreeMap::new();
    let mut to_sync = Vec::new();
    for def in &detail.settings {
        let raw = detail.effective_settings.get(&def.key).cloned().unwrap_or_else(|| def.default_json.clone());
        draft.insert(def.key.clone(), raw.clone());
        if matches!(def.value_type.as_str(), "int" | "float" | "string" | "text") {
            to_sync.push((def.key.clone(), json_to_display_text(&def.value_type, &raw)));
        }
    }
    cx.default_global::<ModelsViewState>().orp_drafts.insert(detail.rule_id.clone(), draft);
    for (key, display) in to_sync {
        let entity = ensure_orp_input(&detail.rule_id, &key, theme, cx);
        entity.update(cx, |i, cx| i.set_text(display, cx));
    }
}

pub(super) fn render_orp_settings_well(
    online: bool,
    detail: &OrpPackDetail,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    if !cx.default_global::<ModelsViewState>().orp_drafts.contains_key(&detail.rule_id) {
        load_orp_draft(detail, *theme, cx);
    }
    let (detail_reset, detail_save, theme_copy) = (detail.clone(), detail.clone(), *theme);

    let header = div()
        .w_full().min_w_0().border_b_1().border_color(theme.border_subtle).pb(px(8.0))
        .flex().items_center().justify_between().gap(px(10.0))
        .child(div().text_size(px(12.0)).font_weight(FontWeight::SEMIBOLD).text_color(theme.text).child("规则包参数配置"))
        .child(
            button_with_icon(format!("orp-reset-{}", detail.rule_id), IconName::RotateCcw, "恢复默认", ButtonVariant::Ghost, theme)
                .h(px(24.0)).text_size(px(11.5))
                .on_click(cx.listener(move |_this, _ev, _w, cx| {
                    reset_draft_to_defaults(&detail_reset, theme_copy, cx);
                    cx.notify();
                })),
        );

    let mut rows = div().w_full().min_w_0().flex().flex_col().gap(px(10.0));
    for (idx, def) in detail.settings.iter().enumerate() {
        rows = rows.child(render_setting_row(idx, online, &detail.rule_id, def, theme, cx));
    }

    let mut save_btn = button(format!("orp-save-{}", detail.rule_id), "保存并热生效", ButtonVariant::Primary, theme).h(px(28.0));
    if !online {
        save_btn = save_btn.opacity(0.45);
    } else {
        save_btn = save_btn.on_click(cx.listener(move |this, _ev, _w, cx| {
            let payload = build_coerced_payload(&detail_save, cx);
            this.controller().dispatch_ext(StudioActionExt::UpdateOrpSettingsBatch {
                rule_id: detail_save.rule_id.clone(),
                settings: payload,
            });
            cx.notify();
        }));
    }

    let footer = div()
        .w_full().pt(px(4.0)).flex().items_center().justify_end().gap(px(8.0))
        .child(
            button(format!("orp-close-{}", detail.rule_id), "收起", ButtonVariant::Secondary, theme)
                .h(px(28.0))
                .on_click(cx.listener(|_this, _ev, _w, cx| {
                    cx.default_global::<ModelsViewState>().expanded_orp_id = None;
                    cx.notify();
                })),
        )
        .child(save_btn);

    div()
        .w_full().min_w_0().border_t_1().border_color(theme.border_subtle)
        .bg(theme.bg_sunken.opacity(0.55)).px(px(18.0)).py(px(12.0))
        .flex().flex_col().gap(px(10.0))
        .child(header).child(rows).child(footer)
}

fn render_setting_row(
    idx: usize,
    online: bool,
    rule_id: &str,
    def: &OrpSettingSchema,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let cur_raw = cx
        .default_global::<ModelsViewState>()
        .orp_drafts
        .get(rule_id)
        .and_then(|m| m.get(&def.key))
        .cloned()
        .unwrap_or_else(|| def.default_json.clone());
    let (rid, key) = (rule_id.to_owned(), def.key.clone());

    let control = match def.value_type.as_str() {
        "bool" => {
            let val = cur_raw.trim() == "true";
            toggle_switch(format!("orp-b-{rule_id}-{idx}"), val, !online, theme)
                .on_click(cx.listener(move |_this, _ev, _w, cx| {
                    if online {
                        cx.default_global::<ModelsViewState>()
                            .orp_drafts.entry(rid.clone()).or_default()
                            .insert(key.clone(), if val { "false" } else { "true" }.to_owned());
                        cx.notify();
                    }
                }))
                .into_any_element()
        }
        "enum" | "select" if !def.options.is_empty() => {
            let selected = json_to_display_text("string", &cur_raw);
            let opts: Vec<SegmentOption> = def.options.iter().map(|o| SegmentOption::new(o.clone(), o.clone())).collect();
            let shell_ref = cx.entity().clone();
            segmented_control_disabled(
                format!("orp-e-{rule_id}-{idx}"), &opts, &selected, !online, theme,
                move |chosen: SharedString, _w, cx| {
                    let encoded = serde_json::to_string(chosen.as_ref()).unwrap_or_else(|_| "\"\"".to_owned());
                    cx.default_global::<ModelsViewState>().orp_drafts.entry(rid.clone()).or_default().insert(key.clone(), encoded);
                    shell_ref.update(cx, |_s, cx| cx.notify());
                },
            )
            .into_any_element()
        }
        "int" => {
            let entity = ensure_orp_input(rule_id, &def.key, *theme, cx);
            let cur_num = entity.read(cx).text().trim().parse::<i64>()
                .unwrap_or_else(|_| cur_raw.trim().parse::<i64>().unwrap_or(0));
            let (min_v, max_v) = (def.min.map(|m| m.ceil() as i64), def.max.map(|m| m.floor() as i64));
            let (e_dec, e_inc) = (entity.clone(), entity.clone());
            let mut dec_btn = icon_button(format!("orp-int-dec-{rule_id}-{idx}"), IconName::Minus, ButtonVariant::Secondary, theme).size(px(28.0));
            if online && min_v.is_none_or(|m| cur_num > m) {
                dec_btn = dec_btn.on_click(cx.listener(move |_this, _ev, _w, cx| {
                    let next = cur_num.saturating_sub(1);
                    e_dec.update(cx, |i, cx| i.set_text(min_v.map_or(next, |m| next.max(m)).to_string(), cx));
                    cx.notify();
                }));
            } else { dec_btn = dec_btn.opacity(0.4); }

            let mut inc_btn = icon_button(format!("orp-int-inc-{rule_id}-{idx}"), IconName::Plus, ButtonVariant::Secondary, theme).size(px(28.0));
            if online && max_v.is_none_or(|m| cur_num < m) {
                inc_btn = inc_btn.on_click(cx.listener(move |_this, _ev, _w, cx| {
                    let next = cur_num.saturating_add(1);
                    e_inc.update(cx, |i, cx| i.set_text(max_v.map_or(next, |m| next.min(m)).to_string(), cx));
                    cx.notify();
                }));
            } else { inc_btn = inc_btn.opacity(0.4); }

            div().flex().items_center().gap(px(6.0))
                .child(dec_btn).child(div().w(px(84.0)).child(entity)).child(inc_btn)
                .into_any_element()
        }
        "float" => div().w(px(120.0)).child(ensure_orp_input(rule_id, &def.key, *theme, cx)).into_any_element(),
        _ => div().w(px(200.0)).child(ensure_orp_input(rule_id, &def.key, *theme, cx)).into_any_element(),
    };

    let mut left = div().flex_1().min_w_0().flex().flex_col().gap(px(2.0))
        .child(div().text_size(px(12.0)).font_weight(FontWeight::MEDIUM).text_color(theme.text).child(if def.label.is_empty() { def.key.clone() } else { def.label.clone() }));
    if !def.description.is_empty() {
        left = left.child(div().text_size(px(11.0)).text_color(theme.text_muted).child(def.description.clone()));
    }
    div().w_full().min_w_0().flex().flex_wrap().items_center().justify_between().gap(px(12.0))
        .child(left).child(div().flex_shrink_0().child(control))
}

fn reset_draft_to_defaults(detail: &OrpPackDetail, theme: FluentTheme, cx: &mut Context<StudioAppShell>) {
    let mut draft = BTreeMap::new();
    let mut to_sync = Vec::new();
    for def in &detail.settings {
        draft.insert(def.key.clone(), def.default_json.clone());
        if matches!(def.value_type.as_str(), "int" | "float" | "string" | "text") {
            to_sync.push((def.key.clone(), json_to_display_text(&def.value_type, &def.default_json)));
        }
    }
    cx.default_global::<ModelsViewState>().orp_drafts.insert(detail.rule_id.clone(), draft);
    for (key, text) in to_sync {
        ensure_orp_input(&detail.rule_id, &key, theme, cx).update(cx, |i, cx| i.set_text(text, cx));
    }
}

fn build_coerced_payload(detail: &OrpPackDetail, cx: &mut Context<StudioAppShell>) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for def in &detail.settings {
        let val_json = match def.value_type.as_str() {
            "bool" | "enum" | "select" => cx
                .default_global::<ModelsViewState>().orp_drafts.get(&detail.rule_id)
                .and_then(|m| m.get(&def.key)).cloned().unwrap_or_else(|| def.default_json.clone()),
            "int" => {
                let raw = read_orp_input_text(&detail.rule_id, &def.key, cx);
                let mut n = raw.trim().parse::<f64>().ok().filter(|v| v.is_finite()).map(|v| v.round() as i64)
                    .unwrap_or_else(|| def.default_json.trim().parse::<i64>().unwrap_or(0));
                if let Some(lo) = def.min { n = n.max(lo.ceil() as i64); }
                if let Some(hi) = def.max { n = n.min(hi.floor() as i64); }
                n.to_string()
            }
            "float" => {
                let raw = read_orp_input_text(&detail.rule_id, &def.key, cx);
                let mut n = raw.trim().parse::<f64>().ok().filter(|v| v.is_finite())
                    .unwrap_or_else(|| def.default_json.trim().parse::<f64>().unwrap_or(0.0));
                if let Some(lo) = def.min { n = n.max(lo); }
                if let Some(hi) = def.max { n = n.min(hi); }
                serde_json::to_string(&n).unwrap_or_else(|_| "0.0".to_owned())
            }
            _ => serde_json::to_string(&read_orp_input_text(&detail.rule_id, &def.key, cx)).unwrap_or_else(|_| "\"\"".to_owned()),
        };
        out.insert(def.key.clone(), val_json);
    }
    out
}

fn read_orp_input_text(rule_id: &str, key: &str, cx: &mut Context<StudioAppShell>) -> String {
    let entity = cx
        .default_global::<ModelsViewState>()
        .orp_text_inputs
        .get(&(rule_id.to_owned(), key.to_owned()))
        .cloned();
    entity.map(|e| e.read(cx).text().to_owned()).unwrap_or_default()
}

fn ensure_orp_input(rule_id: &str, key: &str, theme: FluentTheme, cx: &mut Context<StudioAppShell>) -> Entity<FluentTextInput> {
    let map_key = (rule_id.to_owned(), key.to_owned());
    if let Some(existing) = cx.default_global::<ModelsViewState>().orp_text_inputs.get(&map_key).cloned() {
        return existing;
    }
    let created = cx.new(|cx| FluentTextInput::new("", theme, cx));
    cx.default_global::<ModelsViewState>().orp_text_inputs.insert(map_key, created.clone());
    created
}

fn json_to_display_text(value_type: &str, raw: &str) -> String {
    if matches!(value_type, "string" | "text" | "enum" | "select")
        && let Ok(s) = serde_json::from_str::<String>(raw)
    {
        return s;
    }
    raw.trim().to_owned()
}
