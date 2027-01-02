//! 控制面风格推理引擎与扩展包视图（`ModelsView`）。
//!
//! 遵循 `DESIGN.md` 的 CLI Proxy API 控制面轨道：
//! - 顶部三联摘要卡（当前激活 OMP 模型 / SAE 微调补丁 / OLP·ORP 扩展包）；
//! - OMP 本地模型卡片清单与手动切换、解除钉选、本地路径导入栏；
//! - 下沉凹槽 `sunken_well` 承载 SAE 补丁子区（激活/停用/删除），避免卡片套卡片；
//! - OLP 词库包与 ORP 规则包启停开关列表。

use gpui::{
    Context, Div, FontWeight, IntoElement, ParentElement, StatefulInteractiveElement, Styled, div,
    px,
};
use otoha_fluent::{
    BadgeTone, ButtonVariant, FluentTheme, IconName, button, page_header, panel_surface,
    settings_card, settings_group, status_badge, sunken_well, toggle_switch,
};

use crate::state::{ExtensionPackKind, StudioAction};
use crate::ui::StudioAppShell;

/// 渲染推理引擎、SAE 补丁与 OLP/ORP 扩展包视图。
pub fn render(shell: &StudioAppShell, theme: &FluentTheme, cx: &mut Context<StudioAppShell>) -> Div {
    let (online, active_label, pinned, models, patches, packs) = shell.controller().with_state(|s| {
        (
            s.snapshot.runtime_online,
            s.snapshot.active_model_label().to_owned(),
            s.snapshot.updater.pinned_model_id.clone(),
            s.snapshot.models.clone(),
            s.snapshot.sae_patches.clone(),
            s.snapshot.packs.clone(),
        )
    });

    let active_patches = patches.iter().filter(|p| p.active).count();
    let enabled_packs = packs.iter().filter(|p| p.enabled).count();

    let summary_strip = div()
        .w_full().min_w_0().flex().gap(px(12.0))
        .child(summary_tile(
            "当前激活模型",
            if online { "在线" } else { "离线" },
            &active_label,
            if pinned.is_some() { "已手动钉选（不自动覆盖）" } else { "随目录自动追新" },
            if online { BadgeTone::Signal } else { BadgeTone::Error },
            theme,
        ))
        .child(summary_tile(
            "SAE 微调补丁",
            if active_patches > 0 { "已挂载" } else { "未挂载" },
            &format!("{active_patches} / {}", patches.len()),
            "叠加挂载于激活模型，支持热切换",
            BadgeTone::Primary,
            theme,
        ))
        .child(summary_tile(
            "扩展词库与规则包",
            if enabled_packs > 0 { "已启用" } else { "未启用" },
            &format!("{enabled_packs} / {}", packs.len()),
            "OLP 词库包与 ORP 规则包热启停",
            BadgeTone::Info,
            theme,
        ));

    // 本地导入栏
    let import_bar = panel_surface(theme)
        .w_full().min_w_0().p(px(14.0)).flex().items_center().gap(px(10.0))
        .child(div().flex_1().min_w_0().child(shell.model_import_input().clone()))
        .child(
            button("models-import-btn", "导入本地包", ButtonVariant::Secondary, theme).on_click(
                cx.listener(move |this, _ev, _w, cx| {
                    if !online {
                        return;
                    }
                    let path = this.model_import_input().read(cx).text().trim().to_owned();
                    if path.is_empty() {
                        return;
                    }
                    this.controller().dispatch(StudioAction::ImportLocalAsset(path));
                    this.model_import_input().update(cx, |i, cx| i.set_text("", cx));
                    cx.notify();
                }),
            ),
        );

    // OMP 本地模型卡片清单
    let mut model_cards = div().w_full().flex().flex_col().gap(px(10.0));
    if models.is_empty() {
        model_cards = model_cards.child(
            panel_surface(theme)
                .w_full()
                .p(px(16.0))
                .text_size(px(12.5))
                .text_color(theme.text_muted)
                .child("尚未发现本地 OMP 模型包，可通过上方导入本地文件或前往「检查更新」下载。"),
        );
    } else {
        for (idx, model) in models.iter().enumerate() {
            let mid = model.id.clone();
            let is_pinned = pinned.as_deref() == Some(model.id.as_str());
            let mut badges = div().flex().items_center().gap(px(6.0));
            if model.active {
                badges = badges.child(status_badge("使用中", BadgeTone::Signal, true, theme));
            }
            if is_pinned {
                badges = badges.child(status_badge("已钉选", BadgeTone::Warning, false, theme));
            }
            if !model.valid || !model.compatible {
                badges = badges.child(status_badge("不兼容", BadgeTone::Error, false, theme));
            }

            let mut actions = div().flex_shrink_0().flex().items_center().gap(px(8.0));
            if is_pinned {
                actions = actions.child(
                    button(format!("model-unpin-{idx}"), "取消钉选", ButtonVariant::Ghost, theme)
                        .on_click(cx.listener(|this, _ev, _w, cx| {
                            this.controller().dispatch(StudioAction::UnpinModel);
                            cx.notify();
                        })),
                );
            }
            if !model.active && model.valid && model.compatible {
                actions = actions.child(
                    button(format!("model-switch-{idx}"), "切换使用", ButtonVariant::Primary, theme)
                        .on_click(cx.listener(move |this, _ev, _w, cx| {
                            if online {
                                this.controller().dispatch(StudioAction::SwitchModel(mid.clone()));
                                cx.notify();
                            }
                        })),
                );
            }

            let mut card = panel_surface(theme)
                .w_full().min_w_0().p(px(16.0)).flex().flex_col().gap(px(12.0))
                .child(
                    div().w_full().min_w_0().flex().items_center().justify_between().gap(px(12.0))
                        .child(
                            div().flex_1().min_w_0().flex().flex_wrap().items_center().gap(px(8.0))
                                .child(
                                    div().min_w_0().truncate().text_size(px(13.5))
                                        .font_weight(FontWeight::SEMIBOLD).text_color(theme.text)
                                        .child(model.id.clone()),
                                )
                                .child(badges),
                        )
                        .child(actions),
                );

            // 激活模型卡片下方嵌入凹槽 SAE 补丁列表（遵循禁止卡片套卡片）。
            if model.active {
                card = card.child(render_sae_well(online, &patches, theme, cx));
            }
            model_cards = model_cards.child(card);
        }
    }

    // OLP / ORP 扩展包开关列表
    let pack_rows = packs
        .into_iter()
        .enumerate()
        .map(|(idx, pack)| {
            let pid = pack.id.clone();
            let next_enabled = !pack.enabled;
            let kind_tag = match pack.kind {
                ExtensionPackKind::Lexicon => "OLP 词库包",
                ExtensionPackKind::Rule => "ORP 规则包",
            };
            settings_card(
                Some(if pack.kind == ExtensionPackKind::Lexicon {
                    IconName::BookOpen
                } else {
                    IconName::Zap
                }),
                pack.name,
                Some(format!("{kind_tag} · v{} · {} 条", pack.version, pack.entry_count).into()),
                toggle_switch(format!("pack-toggle-{idx}"), pack.enabled, !online, theme)
                    .on_click(cx.listener(move |this, _ev, _w, cx| {
                        if online {
                            this.controller().dispatch(StudioAction::TogglePack {
                                id: pid.clone(),
                                enabled: next_enabled,
                            });
                            cx.notify();
                        }
                    }))
                    .into_any_element(),
                None,
                theme,
            )
            .into_any_element()
        })
        .collect();

    let packs_group = settings_group(
        "OLP 词库包与 ORP 规则包",
        Some("控制领域词库与智能标点/日期宏扩展包的启用状态".into()),
        None,
        pack_rows,
        theme,
    );

    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(20.0))
        .child(page_header(
            "推理引擎",
            Some("管理本地离线 OMP 模型包、SAE 微调补丁以及 OLP/ORP 扩展资源".into()),
            None,
            None,
            theme,
        ))
        .child(summary_strip)
        .child(import_bar)
        .child(model_cards)
        .child(packs_group)
}

fn render_sae_well(
    online: bool,
    patches: &[crate::state::SaePatchSummary],
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let mut well = sunken_well(theme).w_full().min_w_0().flex().flex_col().gap(px(8.0)).child(
        div()
            .text_size(px(11.5))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(theme.text_secondary)
            .child("SAE 微调补丁（热挂载）"),
    );

    if patches.is_empty() {
        return well.child(
            div()
                .text_size(px(12.0))
                .text_color(theme.text_muted)
                .child("暂无已导入的 SAE 补丁，可在上方输入 .sae 文件路径导入。"),
        );
    }

    for (idx, patch) in patches.iter().enumerate() {
        let pid_toggle = patch.id.clone();
        let pid_remove = patch.id.clone();
        let active = patch.active;
        well = well.child(
            div().w_full().min_w_0().flex().items_center().justify_between().gap(px(10.0))
                .child(
                    div().flex_1().min_w_0().flex().flex_wrap().items_center().gap(px(8.0))
                        .child(div().min_w_0().truncate().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).text_color(theme.text).child(patch.name.clone()))
                        .child(status_badge(patch.size_label.clone(), BadgeTone::Neutral, false, theme))
                        .child(status_badge(
                            if active { "已挂载" } else { "未启用" },
                            if active { BadgeTone::Signal } else { BadgeTone::Neutral },
                            active,
                            theme,
                        )),
                )
                .child(
                    div().flex_shrink_0().flex().items_center().gap(px(6.0))
                        .child(
                            button(format!("sae-toggle-{idx}"), if active { "停用" } else { "激活" }, ButtonVariant::Secondary, theme)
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
                            button(format!("sae-del-{idx}"), "删除", ButtonVariant::Ghost, theme)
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

fn summary_tile(label: &str, badge: &str, figure: &str, sub: &str, tone: BadgeTone, theme: &FluentTheme) -> Div {
    panel_surface(theme)
        .flex_1().min_w_0().px(px(16.0)).py(px(14.0)).flex().flex_col().gap(px(6.0))
        .child(
            div().w_full().min_w_0().flex().items_center().justify_between().gap(px(8.0))
                .child(div().min_w_0().truncate().text_size(px(12.0)).font_weight(FontWeight::MEDIUM).text_color(theme.text_secondary).child(label.to_owned()))
                .child(status_badge(badge.to_owned(), tone, true, theme)),
        )
        .child(div().font_family(theme.font_mono).w_full().min_w_0().truncate().text_size(px(16.0)).font_weight(FontWeight::SEMIBOLD).text_color(theme.text).child(figure.to_owned()))
        .child(div().w_full().min_w_0().text_size(px(11.5)).text_color(theme.text_muted).child(sub.to_owned()))
}
