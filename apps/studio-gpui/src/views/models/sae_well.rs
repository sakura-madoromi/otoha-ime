//! 单个 OMP 模型专属的嵌入式 SAE 特征补丁凹槽（零卡片嵌套，直接附着于模型卡底部）。
//!
//! 对齐 `SaePatchManager.vue`：OMP v1.0 锁图标静态提示、OMP v2.0+ 默认折叠摘要、
//! 按 `model_id` 启用/停用/删除（隐藏内嵌补丁删除按钮）与 `.sae_patch.safetensors` 导入条。

use gpui::{
    AppContext, Context, Div, Entity, FontWeight, InteractiveElement, ParentElement,
    StatefulInteractiveElement, Styled, div, px,
};
use otoha_fluent_widgets::{
    ButtonVariant, FluentTextInput, FluentTheme, IconName, TextInputEvent, button,
    button_with_icon, icon, icon_button, icon_rotated, mono_text,
};

use super::{ModelsViewState, text_tooltip};
use crate::data::{ModelSummary, SaePatchSummary, StudioActionExt, format_byte_size};
use crate::shell::StudioAppShell;

pub(super) fn render_sae_well(
    online: bool,
    model: &ModelSummary,
    is_active_model: bool,
    patches: &[&SaePatchSummary],
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let is_omp_v2 = model.format_version >= 2 || model.spec_version.trim().starts_with('2');
    if !is_omp_v2 {
        return div()
            .w_full().min_w_0().border_t_1().border_color(theme.border_subtle)
            .bg(theme.bg_sunken.opacity(0.45)).px(px(18.0)).py(px(9.0))
            .flex().items_center().gap(px(8.0))
            .child(icon(IconName::Lock, px(13.0), theme.text_muted))
            .child(div().text_size(px(11.5)).text_color(theme.text_muted).child("旧版格式不支持 SAE 特征补丁"));
    }

    let (is_open, show_import, auto_activate) = {
        let st = cx.default_global::<ModelsViewState>();
        (
            st.expanded_sae_model.as_deref() == Some(model.id.as_str()),
            st.sae_import_open_model.as_deref() == Some(model.id.as_str()),
            st.sae_auto_activate,
        )
    };
    let active_patch = patches.iter().copied().find(|p| p.active);
    let mid_toggle = model.id.clone();
    let hover_bg = theme.hover_tint;

    let mut header_left = div().flex_1().min_w_0().flex().items_center().gap(px(8.0))
        .child(icon(IconName::Sparkles, px(13.5), if active_patch.is_some() { theme.primary } else { theme.text_muted }))
        .child(div().text_size(px(12.0)).font_weight(FontWeight::MEDIUM).text_color(theme.text_secondary).child("SAE 补丁"));
    if let Some(ap) = active_patch {
        let label = if ap.name.is_empty() { ap.id.as_str() } else { ap.name.as_str() };
        header_left = header_left.child(div().min_w_0().truncate().text_size(px(12.0)).text_color(theme.signal).child(format!("· {label}")));
    } else if !patches.is_empty() {
        header_left = header_left.child(div().text_size(px(12.0)).text_color(theme.text_muted).child(format!("· {} 份可用，未启用", patches.len())));
    } else {
        header_left = header_left.child(div().text_size(px(12.0)).text_color(theme.text_muted).child("· 未导入"));
    }

    let mut header_right = div().flex_shrink_0().flex().items_center().gap(px(8.0));
    if let Some(ap) = active_patch {
        header_right = header_right.child(mono_text(theme).text_size(px(11.5)).text_color(theme.text_muted).child(format!("{} 特征", ap.total_features)));
    }
    let chev_angle = if is_open { std::f32::consts::PI } else { 0.0 };
    header_right = header_right.child(icon_rotated(IconName::ChevronDown, px(13.5), theme.text_muted, chev_angle));

    let trigger = div()
        .id(format!("sae-toggle-bar-{}", model.id))
        .w_full().min_w_0().px(px(18.0)).py(px(9.0))
        .flex().items_center().justify_between().gap(px(10.0))
        .cursor_pointer().hover(move |s| s.bg(hover_bg))
        .on_click(cx.listener(move |_this, _ev, _w, cx| {
            let st = cx.default_global::<ModelsViewState>();
            st.expanded_sae_model = if st.expanded_sae_model.as_deref() == Some(mid_toggle.as_str()) { None } else { Some(mid_toggle.clone()) };
            cx.notify();
        }))
        .child(header_left)
        .child(header_right);

    let mut container = div()
        .w_full().min_w_0().border_t_1().border_color(theme.border_subtle)
        .bg(theme.bg_sunken.opacity(0.45)).flex().flex_col()
        .child(trigger);
    if !is_open {
        return container;
    }

    let mut body = div().w_full().min_w_0().border_t_1().border_color(theme.border_subtle).flex().flex_col();
    if patches.is_empty() {
        body = body.child(
            div().px(px(18.0)).py(px(11.0)).text_size(px(11.5)).text_color(theme.text_muted)
                .child("尚未导入该模型的专属 SAE 补丁（约 10–64 KiB），可由 AI Agent 生成后点击下方导入。"),
        );
    } else {
        for (idx, patch) in patches.iter().enumerate() {
            body = body.child(render_patch_row(idx, online, &model.id, is_active_model, patch, theme, cx));
        }
    }
    if show_import {
        let sae_input = ensure_sae_input(&model.id, *theme, cx);
        body = body.child(render_sae_import_bar(online, &model.id, &sae_input, auto_activate, theme, cx));
    }

    let sha_prefix = if model.checkpoint_sha256.len() >= 12 {
        &model.checkpoint_sha256[..12]
    } else if !model.checkpoint_sha256.is_empty() {
        &model.checkpoint_sha256
    } else {
        "—"
    };
    let sha_tip = format!("绑定权重 SHA-256：{}", if model.checkpoint_sha256.is_empty() { "未知" } else { model.checkpoint_sha256.as_str() });
    let mid_imp = model.id.clone();

    let footer = div()
        .w_full().min_w_0().border_t_1().border_color(theme.border_subtle)
        .px(px(18.0)).py(px(8.0)).flex().flex_wrap().items_center().justify_between().gap(px(8.0))
        .child(
            div().id(format!("sae-sha-{}", model.id)).text_size(px(11.0)).text_color(theme.text_muted)
                .tooltip(text_tooltip(sha_tip, *theme))
                .child(format!("仅绑定当前权重 {sha_prefix}，不跨模型复用")),
        )
        .child(
            button_with_icon(format!("sae-open-import-{}", model.id), IconName::Plus, "导入 .safetensors", ButtonVariant::Ghost, theme)
                .h(px(24.0)).text_size(px(11.5)).text_color(theme.primary)
                .on_click(cx.listener(move |_this, _ev, _w, cx| {
                    if online {
                        let st = cx.default_global::<ModelsViewState>();
                        st.sae_import_open_model = if st.sae_import_open_model.as_deref() == Some(mid_imp.as_str()) { None } else { Some(mid_imp.clone()) };
                        cx.notify();
                    }
                })),
        );

    container = container.child(body.child(footer));
    container
}

fn render_patch_row(
    idx: usize,
    online: bool,
    model_id: &str,
    is_active_model: bool,
    patch: &SaePatchSummary,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let is_embedded = patch.source == "embedded";
    let display = if patch.name.is_empty() { patch.id.as_str() } else { patch.name.as_str() };
    let size_text = if patch.size_bytes > 0 { format_byte_size(patch.size_bytes) } else if !patch.size_label.is_empty() { patch.size_label.clone() } else { "—".to_owned() };
    let sites_str = if patch.sites.is_empty() { "—".to_owned() } else { patch.sites.join(", ") };
    let tip = format!("ID: {}\n位点: {sites_str}", patch.id);

    let mut name_row = div().flex().items_center().gap(px(7.0))
        .child(div().size(px(6.0)).rounded(px(999.0)).bg(if patch.active { theme.signal } else { theme.border_strong }))
        .child(div().min_w_0().truncate().text_size(px(12.0)).font_weight(FontWeight::MEDIUM).text_color(theme.text).child(display.to_owned()));
    if is_embedded {
        name_row = name_row.child(div().text_size(px(10.5)).text_color(theme.primary).child("内嵌"));
    }

    let mut meta_row = mono_text(theme).pl(px(13.0)).flex().flex_wrap().items_center().gap(px(5.0))
        .text_size(px(11.0)).text_color(theme.text_muted)
        .child(format!("{} 特征 · {} 位点 · {size_text}", patch.total_features, patch.sites.len()));
    if patch.active {
        meta_row = meta_row.child(div().text_color(theme.signal).child(if is_active_model { "· 生效中" } else { "· 切入时启用" }));
    }

    let (mid_act, pid_act, active) = (model_id.to_owned(), patch.id.clone(), patch.active);
    let mut actions = div().flex_shrink_0().flex().items_center().gap(px(6.0)).child(
        button(format!("sae-toggle-{model_id}-{idx}"), if active { "停用" } else { "启用" }, ButtonVariant::Secondary, theme)
            .h(px(26.0)).text_size(px(11.5))
            .on_click(cx.listener(move |this, _ev, _w, cx| {
                if online {
                    let ext = if active {
                        StudioActionExt::DeactivateSaePatchForModel { model_id: mid_act.clone() }
                    } else {
                        StudioActionExt::ActivateSaePatchForModel { model_id: mid_act.clone(), patch_id: pid_act.clone() }
                    };
                    this.controller().dispatch_ext(ext);
                    cx.notify();
                }
            })),
    );
    if !is_embedded {
        let (mid_rm, pid_rm) = (model_id.to_owned(), patch.id.clone());
        actions = actions.child(
            icon_button(format!("sae-del-{model_id}-{idx}"), IconName::Trash, ButtonVariant::CloseGhost, theme)
                .size(px(26.0)).tooltip(text_tooltip("删除外挂 SAE 补丁", *theme))
                .on_click(cx.listener(move |this, _ev, _w, cx| {
                    if online {
                        this.controller().dispatch_ext(StudioActionExt::RemoveSaePatchForModel { model_id: mid_rm.clone(), patch_id: pid_rm.clone() });
                        cx.notify();
                    }
                })),
        );
    }

    let mut row = div()
        .id(format!("sae-row-{model_id}-{idx}"))
        .w_full().min_w_0().px(px(18.0)).py(px(9.0))
        .flex().flex_wrap().items_center().justify_between().gap(px(10.0))
        .tooltip(text_tooltip(tip, *theme))
        .child(div().flex_1().min_w_0().flex().flex_col().gap(px(2.0)).child(name_row).child(meta_row))
        .child(actions);
    if idx > 0 { row = row.border_t_1().border_color(theme.border_subtle); }
    if patch.active { row = row.bg(theme.primary_bg.opacity(0.3)); }
    div().w_full().min_w_0().child(row)
}

fn render_sae_import_bar(
    online: bool,
    model_id: &str,
    sae_input: &Entity<FluentTextInput>,
    auto_activate: bool,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let (mid_imp, input_ref) = (model_id.to_owned(), sae_input.clone());
    let can_submit = online && !sae_input.read(cx).text().trim().is_empty();
    let mut import_btn = button(format!("sae-submit-{model_id}"), "导入", ButtonVariant::Primary, theme).h(px(28.0));
    if !can_submit {
        import_btn = import_btn.opacity(0.45);
    } else {
        import_btn = import_btn.on_click(cx.listener(move |this, _ev, _w, cx| {
            let path = input_ref.read(cx).text().trim().to_owned();
            if !path.is_empty() {
                let auto_act = cx.default_global::<ModelsViewState>().sae_auto_activate;
                this.run_action_ext_async(StudioActionExt::ImportSaePatchForModel {
                    model_id: mid_imp.clone(), source_path: path, auto_activate: auto_act,
                }, cx);
                input_ref.update(cx, |i, cx| i.set_text("", cx));
                cx.default_global::<ModelsViewState>().sae_import_open_model = None;
            }
        }));
    }

    let check_box = div()
        .id(format!("sae-auto-act-{model_id}")).cursor_pointer().flex().items_center().gap(px(6.0))
        .on_click(cx.listener(|_this, _ev, _w, cx| {
            let st = cx.default_global::<ModelsViewState>();
            st.sae_auto_activate = !st.sae_auto_activate;
            cx.notify();
        }))
        .child(
            div().size(px(14.0)).rounded(px(3.0)).border_1()
                .border_color(if auto_activate { theme.primary } else { theme.border_strong })
                .bg(if auto_activate { theme.primary } else { theme.bg_panel })
                .flex().items_center().justify_center()
                .child(icon(IconName::Check, px(10.0), if auto_activate { theme.text_on_color } else { theme.bg_panel.opacity(0.0) })),
        )
        .child(div().text_size(px(11.5)).text_color(theme.text_secondary).child("导入后立即为该模型启用"));

    div()
        .w_full().min_w_0().border_t_1().border_color(theme.border_subtle)
        .bg(theme.bg_panel.opacity(0.65)).px(px(18.0)).py(px(10.0)).flex().flex_col().gap(px(8.0))
        .child(
            div().w_full().min_w_0().flex().flex_wrap().items_center().gap(px(8.0))
                .child(div().flex_1().min_w(px(200.0)).child(sae_input.clone()))
                .child(import_btn)
                .child(
                    icon_button(format!("sae-cancel-{model_id}"), IconName::X, ButtonVariant::Ghost, theme)
                        .size(px(26.0)).tooltip(text_tooltip("取消", *theme))
                        .on_click(cx.listener(|_this, _ev, _w, cx| {
                            cx.default_global::<ModelsViewState>().sae_import_open_model = None;
                            cx.notify();
                        })),
                ),
        )
        .child(check_box)
}

fn ensure_sae_input(model_id: &str, theme: FluentTheme, cx: &mut Context<StudioAppShell>) -> Entity<FluentTextInput> {
    if let Some(entity) = cx.default_global::<ModelsViewState>().sae_inputs.get(model_id).cloned() {
        return entity;
    }
    let created = cx.new(|cx| FluentTextInput::new("输入 .sae_patch.safetensors 绝对路径…", theme, cx));
    let mid = model_id.to_owned();
    cx.subscribe(&created, move |this, entity, ev: &TextInputEvent, cx| {
        if let TextInputEvent::Submitted(raw) = ev {
            let path = raw.trim().to_owned();
            let online = this.controller().with_state(|s| s.snapshot.runtime_online);
            if online && !path.is_empty() {
                let auto_act = cx.default_global::<ModelsViewState>().sae_auto_activate;
                this.run_action_ext_async(StudioActionExt::ImportSaePatchForModel {
                    model_id: mid.clone(), source_path: path, auto_activate: auto_act,
                }, cx);
                entity.update(cx, |i, cx| i.set_text("", cx));
                cx.default_global::<ModelsViewState>().sae_import_open_model = None;
            }
        }
    })
    .detach();
    cx.default_global::<ModelsViewState>().sae_inputs.insert(model_id.to_owned(), created.clone());
    created
}
