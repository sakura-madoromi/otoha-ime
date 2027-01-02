//! 推理引擎 OMP 模型包分页（已安装 / 官方库二级分段、可折叠 `.omp` 导入条与本地模型卡）。
//!
//! 严格遵循零卡片嵌套规范：每张本地模型卡底部以 `border_t_1 bg_sunken` 嵌入式子槽承载 SAE 补丁。

use gpui::{
    Context, Div, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div, px,
};
use otoha_fluent_widgets::{
    BadgeTone, ButtonVariant, FluentTheme, IconName, SegmentOption, TextInputEvent, button,
    button_with_icon, icon_button, mono_text, panel_surface, segmented_control, status_badge,
};

use super::omp_online::render_online_catalog;
use super::sae_well::render_sae_well;
use super::{ModelsViewState, OmpListTab, format_mib, render_progress_banner, text_tooltip};
use crate::data::{ModelSummary, OnlineModelEntry, SaePatchSummary, StudioAction, StudioSnapshot};
use crate::shell::StudioAppShell;

pub(super) fn render_omp_tab(
    shell: &StudioAppShell,
    snap: &StudioSnapshot,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let online = snap.runtime_online;
    let models = &snap.models;
    let online_models = &snap.updater_ext.online_models;
    let active_online_count = online_models.iter().filter(|m| !m.deprecated).count();
    ensure_omp_import_subscription(shell, cx);

    let (list_tab, show_import, switching_id) = {
        let st = cx.default_global::<ModelsViewState>();
        let effective = match st.omp_list_tab {
            Some(t) => t,
            None if models.is_empty() && !online_models.is_empty() => OmpListTab::Online,
            None => OmpListTab::Installed,
        };
        (effective, st.show_omp_import, st.switching_model_id.clone())
    };

    let list_opts = [
        SegmentOption::new("installed", format!("已安装 ({})", models.len())),
        SegmentOption::new("online", format!("官方库 ({active_online_count})")),
    ];
    let shell_tab = cx.entity().clone();
    let update_check_enabled = snap.updater.update_check_enabled;

    let toolbar = div()
        .w_full().min_w_0().flex().flex_wrap().items_center().justify_between().gap(px(10.0))
        .child(segmented_control(
            "models-omp-subtab",
            &list_opts,
            list_tab.as_key(),
            theme,
            move |id: SharedString, _w, cx| {
                cx.default_global::<ModelsViewState>().omp_list_tab = Some(if id.as_ref() == "online" {
                    OmpListTab::Online
                } else {
                    OmpListTab::Installed
                });
                shell_tab.update(cx, |_s, cx| cx.notify());
            },
        ))
        .child(
            div().flex().items_center().gap(px(8.0))
                .child(
                    button_with_icon("models-toggle-omp-import", IconName::Plus, "导入 .omp", ButtonVariant::Secondary, theme)
                        .h(px(30.0))
                        .on_click(cx.listener(move |_this, _ev, _w, cx| {
                            if online {
                                let st = cx.default_global::<ModelsViewState>();
                                st.show_omp_import = !st.show_omp_import;
                                cx.notify();
                            }
                        })),
                )
                .child(
                    icon_button("models-omp-refresh", IconName::RefreshCw, ButtonVariant::Secondary, theme)
                        .size(px(30.0))
                        .tooltip(text_tooltip("重新扫描本地模型与刷新官方目录", *theme))
                        .on_click(cx.listener(move |this, _ev, _w, cx| {
                            if online {
                                let act = if update_check_enabled {
                                    StudioAction::CheckUpdatesNow
                                } else {
                                    StudioAction::Refresh
                                };
                                this.run_action_async(act, cx);
                            }
                        })),
                ),
        );

    let mut out = div().w_full().min_w_0().flex().flex_col().gap(px(14.0));
    if let Some(banner) = render_progress_banner(snap.updater.progress.as_ref(), "model", theme) {
        out = out.child(banner);
    }
    out = out.child(toolbar);
    if show_import {
        out = out.child(render_omp_import_bar(shell, online, theme, cx));
    }

    match list_tab {
        OmpListTab::Installed => out.child(render_local_models(
            online,
            snap.active_model_id.as_deref(),
            switching_id.as_deref(),
            models,
            &snap.sae_patches,
            online_models,
            theme,
            cx,
        )),
        OmpListTab::Online => out.child(render_online_catalog(snap, theme, cx)),
    }
}

fn ensure_omp_import_subscription(shell: &StudioAppShell, cx: &mut Context<StudioAppShell>) {
    let st = cx.default_global::<ModelsViewState>();
    if st.omp_import_subscribed {
        return;
    }
    st.omp_import_subscribed = true;
    let input = shell.model_import_input().clone();
    cx.subscribe(&input, |this, entity, ev: &TextInputEvent, cx| {
        if let TextInputEvent::Submitted(raw) = ev {
            let trimmed = raw.trim().to_owned();
            let online = this.controller().with_state(|s| s.snapshot.runtime_online);
            if online && !trimmed.is_empty() {
                this.run_action_async(StudioAction::ImportLocalAsset(trimmed), cx);
                entity.update(cx, |i, cx| i.set_text("", cx));
                cx.default_global::<ModelsViewState>().show_omp_import = false;
            }
        }
    })
    .detach();
}

fn render_omp_import_bar(
    shell: &StudioAppShell,
    online: bool,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let can_submit = online && !shell.model_import_input().read(cx).text().trim().is_empty();
    let mut submit_btn = button("models-omp-import-submit", "校验并导入", ButtonVariant::Primary, theme).h(px(30.0));
    if !can_submit {
        submit_btn = submit_btn.opacity(0.45);
    } else {
        submit_btn = submit_btn.on_click(cx.listener(|this, _ev, _w, cx| {
            let path = this.model_import_input().read(cx).text().trim().to_owned();
            if !path.is_empty() {
                this.run_action_async(StudioAction::ImportLocalAsset(path), cx);
                this.model_import_input().update(cx, |i, cx| i.set_text("", cx));
                cx.default_global::<ModelsViewState>().show_omp_import = false;
            }
        }));
    }

    panel_surface(theme)
        .w_full().min_w_0().p(px(12.0)).flex().flex_wrap().items_center().gap(px(8.0))
        .child(div().flex_1().min_w(px(220.0)).child(shell.model_import_input().clone()))
        .child(submit_btn)
        .child(
            icon_button("models-omp-import-cancel", IconName::X, ButtonVariant::Ghost, theme)
                .tooltip(text_tooltip("取消", *theme))
                .on_click(cx.listener(|_this, _ev, _w, cx| {
                    cx.default_global::<ModelsViewState>().show_omp_import = false;
                    cx.notify();
                })),
        )
}

#[allow(clippy::too_many_arguments)]
fn render_local_models(
    online: bool,
    active_model_id: Option<&str>,
    switching_id: Option<&str>,
    models: &[ModelSummary],
    patches: &[SaePatchSummary],
    online_models: &[OnlineModelEntry],
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    if models.is_empty() {
        return panel_surface(theme)
            .w_full().px(px(20.0)).py(px(36.0)).flex().justify_center()
            .text_size(px(12.5)).text_color(theme.text_muted)
            .child("本机暂未扫描到可用模型，可切换至「官方库」下载或点击「导入 .omp」");
    }

    let mut stack = div().w_full().min_w_0().flex().flex_col().gap(px(12.0));
    for (idx, model) in models.iter().enumerate() {
        let is_active = model.active || active_model_id == Some(model.id.as_str());
        let is_switching = switching_id == Some(model.id.as_str());
        let is_deprecated = online_models.iter().any(|o| o.model_id == model.id && o.deprecated);
        let model_patches: Vec<&SaePatchSummary> = patches
            .iter()
            .filter(|p| p.target_model_id == model.id || (p.target_model_id.is_empty() && is_active))
            .collect();

        let mut tip = format!("ID：{}\n路径：{}", model.id, if model.path.is_empty() { "—" } else { model.path.as_str() });
        if !model.license.is_empty() { tip.push_str(&format!("\n许可：{}", model.license)); }
        if model.step > 0 { tip.push_str(&format!("\n检查点步数：{}", model.step)); }

        let mut title_line = div().flex().flex_wrap().items_center().gap(px(6.0))
            .child(div().text_size(px(14.0)).font_weight(FontWeight::SEMIBOLD).text_color(theme.text).child(model.title().to_owned()));
        if model.supports_dag() { title_line = title_line.child(status_badge("V2.1 DAG", BadgeTone::Info, false, theme)); }
        if model.is_bundled() { title_line = title_line.child(status_badge("内置", BadgeTone::Neutral, false, theme)); }
        if is_deprecated { title_line = title_line.child(status_badge("已退役", BadgeTone::Warning, false, theme)); }

        let spec_ver = if !model.spec_version.trim().is_empty() {
            model.spec_version.clone()
        } else if model.format_version > 0 {
            format!("{}.0", model.format_version)
        } else {
            "2.0".to_owned()
        };

        let mut info_col = div().flex_1().min_w_0().flex().flex_col().gap(px(3.0))
            .child(title_line)
            .child(mono_text(theme).text_size(px(12.0)).text_color(theme.text_muted).child(format!("{} · OMP v{spec_ver}", format_mib(model.size_bytes))));
        if !model.compatible
            && let Some(reason) = model.incompatibility_reason.as_deref().filter(|s| !s.is_empty())
        {
            info_col = info_col.child(div().pt(px(2.0)).text_size(px(11.5)).text_color(theme.error).child(reason.to_owned()));
        }

        let mid = model.id.clone();
        let action_el = if is_active {
            status_badge("使用中", BadgeTone::Signal, true, theme).into_any_element()
        } else if !model.compatible || !model.valid {
            status_badge("不兼容", BadgeTone::Error, false, theme).into_any_element()
        } else {
            let mut btn = button(format!("model-switch-{idx}"), if is_switching { "切换中…" } else { "切换启用" }, ButtonVariant::Secondary, theme).h(px(30.0));
            if !online || is_switching {
                btn = btn.opacity(0.5);
            } else {
                btn = btn.on_click(cx.listener(move |this, _ev, _w, cx| {
                    cx.default_global::<ModelsViewState>().switching_model_id = Some(mid.clone());
                    this.run_action_async(StudioAction::SwitchModel(mid.clone()), cx);
                }));
            }
            btn.into_any_element()
        };

        let header = div()
            .id(format!("local-model-head-{idx}"))
            .w_full().min_w_0().px(px(18.0)).py(px(14.0))
            .flex().flex_wrap().items_center().justify_between().gap(px(12.0))
            .tooltip(text_tooltip(tip, *theme))
            .child(info_col)
            .child(div().flex_shrink_0().child(action_el));

        let mut card = panel_surface(theme).w_full().min_w_0().overflow_hidden().flex().flex_col();
        if is_active { card = card.border_color(theme.primary.opacity(0.45)); }
        stack = stack.child(card.child(header).child(render_sae_well(online, model, is_active, &model_patches, theme, cx)));
    }
    stack
}
