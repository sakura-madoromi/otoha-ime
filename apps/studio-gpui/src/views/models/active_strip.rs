//! 推理引擎顶部紧凑活跃模型状态条与零模型琥珀色警告条。

use gpui::{
    Context, Div, FontWeight, InteractiveElement, ParentElement, StatefulInteractiveElement,
    Styled, div, px,
};
use otoha_fluent_widgets::{
    BadgeTone, ButtonVariant, FluentTheme, IconName, button_with_icon, icon, mono_text,
    panel_surface, status_badge,
};

use super::{EngineTab, ModelsViewState, format_mib, replacement_label, text_tooltip};
use crate::data::{ExtensionPackKind, ModelSummary, StudioAction, StudioSnapshot};
use crate::shell::StudioAppShell;

pub(super) fn render_zero_model_banner(theme: &FluentTheme) -> Div {
    div()
        .w_full().min_w_0().rounded(theme.radius.md).border_1()
        .border_color(theme.warning.opacity(0.4)).bg(theme.warning_bg)
        .px(px(16.0)).py(px(12.0)).flex().items_start().gap(px(10.0))
        .child(div().pt(px(2.0)).child(icon(IconName::AlertTriangle, px(15.0), theme.warning)))
        .child(
            div().flex_1().min_w_0().flex().flex_col().gap(px(2.0))
                .child(div().text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).text_color(theme.warning).child("尚未启用神经网络模型"))
                .child(div().text_size(px(12.0)).text_color(theme.text_secondary).child("请从下方「官方库」下载推荐模型，或点击「导入 .omp」导入本地包。")),
        )
}

pub(super) fn render_active_model_strip(
    active: &ModelSummary,
    snap: &StudioSnapshot,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let online = snap.runtime_online;
    let active_online = snap.updater_ext.online_models.iter().find(|m| m.model_id == active.id);
    let active_patch = snap.sae_patches.iter().find(|p| p.target_model_id == active.id && p.active);
    let olp_total = snap.packs.iter().filter(|p| p.kind == ExtensionPackKind::Lexicon).count();
    let olp_en = snap.packs.iter().filter(|p| p.kind == ExtensionPackKind::Lexicon && p.enabled).count();
    let orp_total = snap.packs.iter().filter(|p| p.kind == ExtensionPackKind::Rule).count();
    let orp_en = snap.packs.iter().filter(|p| p.kind == ExtensionPackKind::Rule && p.enabled).count();

    let can_rollback = snap.updater_ext.last_auto_updated_model_id.as_deref() == Some(active.id.as_str())
        && snap.updater_ext.previous_model_id.is_some();
    let prev_id = snap.updater_ext.previous_model_id.clone();
    let is_pinned = snap.updater.pinned_model_id.is_some();

    let mut tip = format!("模型 ID：{}", active.id);
    if !active.checkpoint_sha256.is_empty() {
        tip.push_str(&format!("\nSHA-256：{}", active.checkpoint_sha256));
    }

    let mut title_row = div().flex().flex_wrap().items_center().gap(px(8.0))
        .child(div().size(px(8.0)).rounded(px(999.0)).bg(theme.signal))
        .child(div().text_size(px(14.5)).font_weight(FontWeight::SEMIBOLD).text_color(theme.text).child(active.title().to_owned()));
    if active_online.is_some_and(|m| m.deprecated) {
        title_row = title_row.child(status_badge("已退役", BadgeTone::Warning, false, theme));
    }
    if let Some(patch) = active_patch {
        let label = if patch.name.is_empty() { patch.id.as_str() } else { patch.name.as_str() };
        title_row = title_row.child(status_badge(format!("SAE: {label}"), BadgeTone::Primary, true, theme));
    }

    let hover_pill = theme.text;
    let olp_pill = div()
        .id("active-strip-olp").cursor_pointer().text_color(theme.text_muted)
        .hover(move |s| s.text_color(hover_pill))
        .on_click(cx.listener(|_this, _ev, _w, cx| {
            cx.default_global::<ModelsViewState>().tab = EngineTab::Olp;
            cx.notify();
        }))
        .child(format!("词库 {olp_en}/{olp_total}"));
    let orp_pill = div()
        .id("active-strip-orp").cursor_pointer().text_color(theme.text_muted)
        .hover(move |s| s.text_color(hover_pill))
        .on_click(cx.listener(|_this, _ev, _w, cx| {
            cx.default_global::<ModelsViewState>().tab = EngineTab::Orp;
            cx.notify();
        }))
        .child(format!("规则 {orp_en}/{orp_total}"));

    let mut left = div().flex_1().min_w_0().flex().flex_col().gap(px(4.0))
        .child(title_row)
        .child(
            div().pl(px(16.0)).flex().flex_wrap().items_center().gap(px(8.0))
                .text_size(px(12.0)).text_color(theme.text_muted)
                .child(mono_text(theme).child(format_mib(active.size_bytes)))
                .child("·")
                .child(if let Some(p) = active_patch {
                    format!("SAE：{}", if p.name.is_empty() { "已启用" } else { p.name.as_str() })
                } else {
                    "SAE：未启用".to_owned()
                })
                .child("·")
                .child(olp_pill)
                .child("·")
                .child(orp_pill),
        );

    if let Some(online_entry) = active_online.filter(|m| m.deprecated) {
        let warn_msg = match online_entry.superseded_by.as_deref() {
            Some(rep) if !rep.is_empty() => format!(
                "已由 {} 替代，建议前往「官方库」切换",
                replacement_label(rep, &snap.updater_ext.online_models, &snap.models)
            ),
            _ => "当前模型已退役，建议前往「官方库」切换至现役版本".to_owned(),
        };
        left = left.child(div().pl(px(16.0)).text_size(px(11.5)).text_color(theme.warning).child(warn_msg));
    }

    let mut actions = div().flex_shrink_0().flex().flex_wrap().items_center().gap(px(8.0));
    if can_rollback {
        let rb_tip = format!("回滚至 {}", prev_id.as_deref().unwrap_or("上一版本"));
        actions = actions.child(
            button_with_icon("models-strip-rollback", IconName::RotateCcw, "回滚上一版", ButtonVariant::Secondary, theme)
                .h(px(28.0))
                .tooltip(text_tooltip(rb_tip, *theme))
                .on_click(cx.listener(move |this, _ev, _w, cx| {
                    if online {
                        this.run_action_async(StudioAction::RollbackModel, cx);
                    }
                })),
        );
    }
    if is_pinned {
        actions = actions.child(
            button_with_icon("models-strip-unpin", IconName::X, "取消锁定", ButtonVariant::Secondary, theme)
                .h(px(28.0))
                .on_click(cx.listener(move |this, _ev, _w, cx| {
                    if online {
                        this.run_action_async(StudioAction::UnpinModel, cx);
                    }
                })),
        );
    }

    panel_surface(theme).w_full().min_w_0().child(
        div()
            .id("models-active-strip")
            .w_full().min_w_0().px(px(16.0)).py(px(12.0))
            .flex().flex_wrap().items_center().justify_between().gap(px(12.0))
            .tooltip(text_tooltip(tip, *theme))
            .child(left)
            .child(actions),
    )
}
