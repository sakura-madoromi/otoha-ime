//! 推理引擎 OMP 模型包分页（本地模型 + 每模型独立 SAE 补丁 + 官方在线目录 + 退役归档）。

use gpui::{
    AppContext, Context, Div, Entity, FontWeight, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, px,
};
use otoha_fluent_widgets::{
    BadgeTone, ButtonVariant, FluentTextInput, FluentTheme, button, disclosure_section,
    panel_surface, status_badge, sunken_well,
};

use super::ModelsViewState;
use super::omp_online::render_online_model_list;
use crate::data::{ModelSummary, OnlineModelEntry, SaePatchSummary, StudioAction, StudioActionExt};
use crate::shell::StudioAppShell;

pub(super) struct OmpTabCtx<'a> {
    pub(super) online: bool,
    pub(super) pinned: Option<&'a str>,
    pub(super) models: &'a [ModelSummary],
    pub(super) patches: &'a [SaePatchSummary],
    pub(super) online_models: &'a [OnlineModelEntry],
}

pub(super) fn render_omp_tab(
    shell: &StudioAppShell,
    ctx: OmpTabCtx<'_>,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let OmpTabCtx {
        online,
        pinned,
        models,
        patches,
        online_models,
    } = ctx;
    let import_bar = panel_surface(theme)
        .w_full().min_w_0().p(px(14.0)).flex().flex_wrap().items_center().gap(px(10.0))
        .child(div().flex_1().min_w(px(200.0)).child(shell.model_import_input().clone()))
        .child(
            button("models-import-btn", "导入本地包", ButtonVariant::Secondary, theme).on_click(
                cx.listener(move |this, _ev, _w, cx| {
                    let path = this.model_import_input().read(cx).text().trim().to_owned();
                    if online && !path.is_empty() {
                        this.controller().dispatch(StudioAction::ImportLocalAsset(path));
                        this.model_import_input().update(cx, |i, cx| i.set_text("", cx));
                        cx.notify();
                    }
                }),
            ),
        );

    let (expanded_sae, show_deprecated) = {
        let st = cx.default_global::<ModelsViewState>();
        (st.expanded_sae_model.clone(), st.show_deprecated_models)
    };

    let mut local_section = div().w_full().min_w_0().flex().flex_col().gap(px(10.0));
    if models.is_empty() {
        local_section = local_section.child(
            panel_surface(theme).w_full().p(px(16.0)).text_size(px(12.5)).text_color(theme.text_muted)
                .child("尚未发现本地 OMP 模型包，可导入本地文件或从下方官方目录下载。"),
        );
    } else {
        for (idx, model) in models.iter().enumerate() {
            let mid = model.id.clone();
            let mid_toggle = model.id.clone();
            let is_pinned = pinned == Some(model.id.as_str());
            let is_expanded = expanded_sae.as_deref() == Some(model.id.as_str())
                || (expanded_sae.is_none() && model.active);
            let model_patches: Vec<&SaePatchSummary> = patches
                .iter()
                .filter(|p| p.target_model_id == model.id || (p.target_model_id.is_empty() && model.active))
                .collect();

            let mut badges = div().flex().flex_wrap().items_center().gap(px(6.0));
            if model.active {
                badges = badges.child(status_badge("使用中", BadgeTone::Signal, true, theme));
            }
            if is_pinned {
                badges = badges.child(status_badge("已钉选", BadgeTone::Warning, false, theme));
            }
            if !model.valid || !model.compatible {
                badges = badges.child(status_badge("不兼容", BadgeTone::Error, false, theme));
            }

            let mut actions = div().flex_shrink_0().flex().items_center().gap(px(6.0));
            if is_pinned {
                actions = actions.child(
                    button(format!("model-unpin-{idx}"), "取消钉选", ButtonVariant::Ghost, theme).on_click(
                        cx.listener(|this, _ev, _w, cx| {
                            this.controller().dispatch(StudioAction::UnpinModel);
                            cx.notify();
                        }),
                    ),
                );
            }
            if !model.active && model.valid && model.compatible {
                actions = actions.child(
                    button(format!("model-switch-{idx}"), "切换使用", ButtonVariant::Primary, theme).on_click(
                        cx.listener(move |this, _ev, _w, cx| {
                            if online {
                                this.controller().dispatch(StudioAction::SwitchModel(mid.clone()));
                                cx.notify();
                            }
                        }),
                    ),
                );
            }

            let sae_input = ensure_sae_input(&model.id, *theme, cx);
            let sae_body = render_sae_well(online, &model.id, &model_patches, &sae_input, theme, cx);
            let sae_disclosure = disclosure_section(
                format!("model-sae-fold-{idx}"),
                format!("SAE 微调补丁（{}）", model_patches.len()),
                Some("独立绑定此基础模型，支持按模型导入与热挂载".into()),
                None,
                is_expanded,
                theme,
                move |_w, cx| {
                    let st = cx.default_global::<ModelsViewState>();
                    st.expanded_sae_model = if is_expanded { Some(String::new()) } else { Some(mid_toggle.clone()) };
                },
                sae_body.into_any_element(),
            );

            local_section = local_section.child(
                panel_surface(theme)
                    .w_full().min_w_0().p(px(14.0)).flex().flex_col().gap(px(10.0))
                    .child(
                        div().w_full().min_w_0().flex().flex_wrap().items_center().justify_between().gap(px(10.0))
                            .child(
                                div().flex_1().min_w_0().flex().flex_wrap().items_center().gap(px(8.0))
                                    .child(div().font_family(theme.font_mono).min_w_0().truncate().text_size(px(13.5)).font_weight(FontWeight::SEMIBOLD).text_color(theme.text).child(model.id.clone()))
                                    .child(badges),
                            )
                            .child(actions),
                    )
                    .child(sae_disclosure),
            );
        }
    }

    let (active_online, deprecated_online): (Vec<_>, Vec<_>) =
        online_models.iter().partition(|m| !m.deprecated);
    let mut result = div().w_full().min_w_0().flex().flex_col().gap(px(14.0)).child(import_bar).child(local_section);
    if !active_online.is_empty() {
        result = result.child(render_online_model_list("官方在线模型库", &active_online, models, theme, cx));
    }
    if !deprecated_online.is_empty() {
        let archived = render_online_model_list("已退役归档模型", &deprecated_online, models, theme, cx);
        result = result.child(disclosure_section(
            "models-deprecated-fold",
            format!("已退役归档模型（{}）", deprecated_online.len()),
            Some("仅作兼容回顾，建议优先选用上方推荐模型".into()),
            None,
            show_deprecated,
            theme,
            |_w, cx| {
                let st = cx.default_global::<ModelsViewState>();
                st.show_deprecated_models = !st.show_deprecated_models;
            },
            archived.into_any_element(),
        ));
    }
    result
}

fn ensure_sae_input(model_id: &str, theme: FluentTheme, cx: &mut Context<StudioAppShell>) -> Entity<FluentTextInput> {
    if let Some(entity) = cx.default_global::<ModelsViewState>().sae_inputs.get(model_id).cloned() {
        entity.update(cx, |i, cx| i.set_theme(theme, cx));
        return entity;
    }
    let created = cx.new(|cx| FluentTextInput::new("输入绑定此模型的 .sae 补丁路径…", theme, cx));
    cx.default_global::<ModelsViewState>().sae_inputs.insert(model_id.to_owned(), created.clone());
    created
}

fn render_sae_well(
    online: bool,
    model_id: &str,
    patches: &[&SaePatchSummary],
    sae_input: &Entity<FluentTextInput>,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let mid_import = model_id.to_owned();
    let input_ref = sae_input.clone();
    let mut well = sunken_well(theme)
        .w_full().min_w_0().flex().flex_col().gap(px(8.0))
        .child(
            div().w_full().min_w_0().flex().flex_wrap().items_center().gap(px(8.0))
                .child(div().flex_1().min_w(px(180.0)).child(sae_input.clone()))
                .child(
                    button(format!("sae-import-{model_id}"), "导入到此模型", ButtonVariant::Secondary, theme)
                        .h(px(28.0))
                        .on_click(cx.listener(move |this, _ev, _w, cx| {
                            let path = input_ref.read(cx).text().trim().to_owned();
                            if online && !path.is_empty() {
                                this.controller().dispatch(StudioAction::Ext(Box::new(
                                    StudioActionExt::ImportSaePatchForModel {
                                        model_id: mid_import.clone(),
                                        source_path: path,
                                        auto_activate: true,
                                    },
                                )));
                                input_ref.update(cx, |i, cx| i.set_text("", cx));
                                cx.notify();
                            }
                        })),
                ),
        );

    if patches.is_empty() {
        return well.child(div().text_size(px(12.0)).text_color(theme.text_muted).child("该模型尚未导入外部 SAE 补丁。"));
    }
    for (idx, patch) in patches.iter().enumerate() {
        let pid_toggle = patch.id.clone();
        let pid_remove = patch.id.clone();
        let active = patch.active;
        well = well.child(
            div().w_full().min_w_0().flex().items_center().justify_between().gap(px(10.0))
                .child(
                    div().flex_1().min_w_0().flex().flex_wrap().items_center().gap(px(6.0))
                        .child(div().min_w_0().truncate().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).text_color(theme.text).child(patch.name.clone()))
                        .child(status_badge(patch.size_label.clone(), BadgeTone::Neutral, false, theme))
                        .child(status_badge(if active { "已挂载" } else { "未启用" }, if active { BadgeTone::Signal } else { BadgeTone::Neutral }, active, theme)),
                )
                .child(
                    div().flex_shrink_0().flex().items_center().gap(px(6.0))
                        .child(
                            button(format!("sae-toggle-{model_id}-{idx}"), if active { "停用" } else { "激活" }, ButtonVariant::Secondary, theme)
                                .h(px(26.0))
                                .on_click(cx.listener(move |this, _ev, _w, cx| {
                                    if online {
                                        let act = if active {
                                            StudioAction::DeactivateSaePatch(pid_toggle.clone())
                                        } else {
                                            StudioAction::ActivateSaePatch(pid_toggle.clone())
                                        };
                                        this.controller().dispatch(act);
                                        cx.notify();
                                    }
                                })),
                        )
                        .child(
                            button(format!("sae-del-{model_id}-{idx}"), "删除", ButtonVariant::Ghost, theme)
                                .h(px(26.0))
                                .on_click(cx.listener(move |this, _ev, _w, cx| {
                                    if online {
                                        this.controller().dispatch(StudioAction::RemoveSaePatch(pid_remove.clone()));
                                        cx.notify();
                                    }
                                })),
                        ),
                ),
        );
    }
    well
}
