//! 完整应用模式分组（自动记忆开关、已观测三态覆盖表与重置确认）。

use gpui::{
    Context, Div, FontWeight, IntoElement, ParentElement, SharedString, StatefulInteractiveElement,
    Styled, div, px,
};
use otoha_fluent_widgets::{
    BadgeTone, ButtonVariant, FluentTheme, IconName, SegmentOption, button, mono_text,
    segmented_control, settings_card, settings_group, status_badge, sunken_well, toggle_switch,
};

use crate::data::{
    AppModeEntrySummary, AppModeRule, ExtendedConfigPatch, StudioAction, StudioActionExt,
    StudioConfigSummary,
};
use crate::shell::StudioAppShell;

/// 渲染完整应用模式分组（自动学习 + 三态切换 + 手动新增 + 重置）。
pub(super) fn render_app_modes_group(
    shell: &StudioAppShell,
    online: bool,
    cfg: &StudioConfigSummary,
    observed: &[AppModeEntrySummary],
    confirm_reset_all: bool,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let auto_enabled = cfg.extended.auto_app_mode_enabled;
    let mode_opts = [
        SegmentOption::new("auto", "自动"),
        SegmentOption::new("zh", "中文"),
        SegmentOption::new("en", "英文"),
    ];

    let mut rules_well = sunken_well(theme).w_full().min_w_0().flex().flex_col().gap(px(8.0));
    if observed.is_empty() && cfg.app_modes.is_empty() {
        rules_well = rules_well.child(
            div()
                .text_size(px(12.0))
                .text_color(theme.text_muted)
                .child("尚未观测到应用模式记录；可手动添加应用或切换前台窗口积累偏好。"),
        );
    } else if !observed.is_empty() {
        for (idx, entry) in observed.iter().enumerate() {
            let selected = entry.override_mode.as_deref().unwrap_or("auto");
            let app_for_seg = entry.app.clone();
            let app_for_reset = entry.app.clone();
            let shell_seg = cx.entity().clone();
            let (eff_label, eff_tone) = if entry.effective_mode == "en" {
                ("生效：英文", BadgeTone::Info)
            } else {
                ("生效：中文", BadgeTone::Primary)
            };

            rules_well = rules_well.child(
                div()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(10.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(theme.text)
                                    .child(entry.app.clone()),
                            )
                            .child(status_badge(eff_label, eff_tone, false, theme))
                            .child(
                                mono_text(theme)
                                    .text_size(px(10.5))
                                    .text_color(theme.text_muted)
                                    .child(format!("EN {:.0}%", entry.en_ratio * 100.0)),
                            ),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(segmented_control(
                                format!("pref-appmode-tri-{idx}"),
                                &mode_opts,
                                selected,
                                theme,
                                move |id: SharedString, _w, cx| {
                                    if !online {
                                        return;
                                    }
                                    let target = match id.as_ref() {
                                        "zh" => Some("zh".to_owned()),
                                        "en" => Some("en".to_owned()),
                                        _ => None,
                                    };
                                    shell_seg.update(cx, |s, cx| {
                                        s.controller().dispatch_ext(StudioActionExt::SetAppModeState {
                                            app: app_for_seg.clone(),
                                            mode: target,
                                        });
                                        cx.notify();
                                    });
                                },
                            ))
                            .child(
                                button(format!("pref-appmode-rst-{idx}"), "重置", ButtonVariant::Ghost, theme)
                                    .h(px(26.0))
                                    .on_click(cx.listener(move |this, _ev, _w, cx| {
                                        if online {
                                            this.controller().dispatch_ext(StudioActionExt::ResetAppMode {
                                                app: Some(app_for_reset.clone()),
                                            });
                                            cx.notify();
                                        }
                                    })),
                            ),
                    ),
            );
        }
    } else {
        for (idx, rule) in cfg.app_modes.iter().enumerate() {
            let remove_id = rule.app_id.clone();
            let (mode_label, tone) = match rule.mode.as_str() {
                "ascii" => ("默认英文", BadgeTone::Info),
                "privacy_zdr" => ("强制无痕 ZDR", BadgeTone::Warning),
                _ => ("默认中文", BadgeTone::Primary),
            };
            rules_well = rules_well.child(
                div()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(10.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(div().min_w_0().truncate().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).text_color(theme.text).child(rule.app_id.clone()))
                            .child(status_badge(mode_label, tone, false, theme)),
                    )
                    .child(
                        button(format!("pref-remove-appmode-{idx}"), "移除", ButtonVariant::Ghost, theme)
                            .h(px(26.0))
                            .on_click(cx.listener(move |this, _ev, _w, cx| {
                                if online {
                                    this.controller().dispatch(StudioAction::RemoveAppMode(remove_id.clone()));
                                    cx.notify();
                                }
                            })),
                    ),
            );
        }
    }

    let add_bar = div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(8.0))
        .child(div().flex_1().min_w(px(180.0)).child(shell.app_mode_input().clone()))
        .child(
            button("pref-add-ascii-rule", "添加为英文", ButtonVariant::Secondary, theme)
                .on_click(cx.listener(move |this, _ev, _w, cx| {
                    if !online {
                        return;
                    }
                    let app_id = this.app_mode_input().read(cx).text().trim().to_owned();
                    if app_id.is_empty() {
                        return;
                    }
                    this.controller().dispatch(StudioAction::UpsertAppMode(AppModeRule {
                        app_id,
                        mode: "ascii".to_owned(),
                    }));
                    this.app_mode_input().update(cx, |i, cx| i.set_text("", cx));
                    cx.notify();
                })),
        )
        .child(
            button("pref-add-zh-rule", "添加为中文", ButtonVariant::Secondary, theme)
                .on_click(cx.listener(move |this, _ev, _w, cx| {
                    if !online {
                        return;
                    }
                    let app_id = this.app_mode_input().read(cx).text().trim().to_owned();
                    if app_id.is_empty() {
                        return;
                    }
                    this.controller().dispatch_ext(StudioActionExt::SetAppModeState {
                        app: app_id,
                        mode: Some("zh".to_owned()),
                    });
                    this.app_mode_input().update(cx, |i, cx| i.set_text("", cx));
                    cx.notify();
                })),
        );

    let reset_all = if confirm_reset_all {
        div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(
                button("pref-appmode-rstall-cancel", "取消", ButtonVariant::Ghost, theme)
                    .h(px(26.0))
                    .on_click(cx.listener(|this, _ev, _w, cx| {
                        this.set_confirm_reset_app_modes(false, cx);
                    })),
            )
            .child(
                button("pref-appmode-rstall-ok", "确认重置全部", ButtonVariant::Danger, theme)
                    .h(px(26.0))
                    .on_click(cx.listener(move |this, _ev, _w, cx| {
                        if online {
                            this.controller().dispatch_ext(StudioActionExt::ResetAppMode { app: None });
                            this.set_confirm_reset_app_modes(false, cx);
                        }
                    })),
            )
            .into_any_element()
    } else {
        button("pref-appmode-rstall-ask", "重置全部统计", ButtonVariant::Ghost, theme)
            .h(px(26.0))
            .on_click(cx.listener(move |this, _ev, _w, cx| {
                if online {
                    this.set_confirm_reset_app_modes(true, cx);
                }
            }))
            .into_any_element()
    };

    settings_group(
        "应用模式",
        Some("按前台应用进程或窗口类自动记忆或固定初始中英文模式".into()),
        Some(reset_all),
        vec![
            settings_card(
                Some(IconName::AppWindow),
                "自动记忆各应用初始模式",
                Some("根据每个应用的历史中英文切换习惯动态调整初始状态".into()),
                toggle_switch("pref-appmode-auto", auto_enabled, !online, theme)
                    .on_click(cx.listener(move |this, _ev, _w, cx| {
                        if online {
                            this.controller().dispatch_ext(StudioActionExt::PatchConfig(
                                ExtendedConfigPatch::AutoAppModeEnabled(!auto_enabled),
                            ));
                            cx.notify();
                        }
                    }))
                    .into_any_element(),
                Some(
                    div()
                        .w_full()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(10.0))
                        .child(add_bar)
                        .child(rules_well)
                        .into_any_element(),
                ),
                theme,
            )
            .into_any_element(),
        ],
        theme,
    )
}
