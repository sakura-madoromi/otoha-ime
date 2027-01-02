//! 按应用自动记忆初始中英文模式面板（1:1 对齐 `AppModeSection.vue`）。
//!
//! 嵌入在 `LearningSection` 的 `panel_surface` 内渲染，支持总开关、隐私模式胶囊、
//! 限高滚动观测列表（三态分段 + 单应用重置）、手动刷新、统计重置确认与手动固定 EN/ZH。

use gpui::{
    Context, Div, ElementId, FontWeight, InteractiveElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder, px,
};
use otoha_fluent_widgets::{
    BadgeTone, ButtonVariant, FluentTheme, IconName, SegmentOption, button, button_with_icon,
    icon_button, mono_text, segmented_control_disabled, status_badge, sunken_well, toggle_switch,
};

use crate::data::{
    AppModeEntrySummary, ExtendedConfigPatch, StudioAction, StudioActionExt, StudioConfigSummary,
};
use crate::shell::StudioAppShell;

fn app_mode_subtitle(entry: &AppModeEntrySummary) -> String {
    let total = entry.zh_score + entry.en_score;
    let pct = (entry.en_ratio * 100.0).round() as i64;
    match entry.override_mode.as_deref() {
        Some("en") if total > 0.01 => format!("手动固定英文 · 统计英文占比 {pct}%"),
        Some("en") => "手动固定初始英文".to_owned(),
        Some("zh") if total > 0.01 => format!("手动固定中文 · 统计英文占比 {pct}%"),
        Some("zh") => "手动固定初始中文".to_owned(),
        _ => match entry.learned_mode.as_str() {
            "en" => format!("自动学习为英文 · 英文占比 {pct}%"),
            "zh" => format!("自动学习为中文 · 英文占比 {pct}%"),
            _ => format!("样本积累中 · 英文占比 {pct}%"),
        },
    }
}

fn is_valid_app_target(raw: &str) -> bool {
    let t = raw.trim();
    !t.is_empty() && t.len() <= 128 && !t.chars().any(char::is_control)
}

/// 渲染嵌入式「按应用自动记忆初始中英文」区块（由外层 `panel_surface` 包裹）。
pub(super) fn render_app_modes_panel(
    shell: &StudioAppShell,
    online: bool,
    cfg: &StudioConfigSummary,
    observed: &[AppModeEntrySummary],
    confirm_reset_all: bool,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let privacy_mode = cfg.privacy_mode;
    let auto_enabled = cfg.extended.auto_app_mode_enabled;
    let input_entity = shell.app_mode_input().clone();
    let can_add = online && is_valid_app_target(input_entity.read(cx).text());
    let has_learned = observed.iter().any(|e| e.zh_score + e.en_score > 0.01);
    let rule_count = if observed.is_empty() { cfg.app_modes.len() } else { observed.len() };

    let header_row = div()
        .w_full().min_w_0().flex().items_center().justify_between().gap(px(14.0))
        .child(
            div().flex_1().min_w_0().flex().flex_col().gap(px(2.0))
                .child(
                    div().flex().flex_wrap().items_center().gap(px(8.0))
                        .child(div().text_size(px(13.0)).font_weight(FontWeight::MEDIUM).text_color(theme.text).child("按应用自动记忆初始中英文"))
                        .when(privacy_mode, |d| {
                            d.child(status_badge("隐私模式下仅生效手动固定项", BadgeTone::Neutral, false, theme))
                        }),
                )
                .child(div().text_size(px(11.5)).text_color(theme.text_muted).child(
                    "零明文统计各应用的中英文使用比例并设定切入默认态；窗口内手动切换的状态将保留 10 分钟",
                )),
        )
        .child(
            toggle_switch("pref-appmode-auto", auto_enabled, !online, theme).on_click(
                cx.listener(move |this, _ev, _w, cx| {
                    if online {
                        this.controller().dispatch_ext(StudioActionExt::PatchConfig(
                            ExtendedConfigPatch::AutoAppModeEnabled(!auto_enabled),
                        ));
                        cx.notify();
                    }
                }),
            ),
        );

    let mut well_actions = div().flex().items_center().gap(px(6.0)).child(
        button("pref-appmode-refresh", "刷新", ButtonVariant::Secondary, theme)
            .h(px(26.0)).px(px(10.0)).text_size(px(11.5))
            .when(!online, |d| d.opacity(0.45))
            .when(online, |d| d.on_click(cx.listener(|this, _ev, _w, cx| {
                this.controller().dispatch(StudioAction::Refresh);
                cx.notify();
            }))),
    );
    if has_learned && !privacy_mode {
        if confirm_reset_all {
            well_actions = well_actions
                .child(
                    button("pref-appmode-rstall-cancel", "取消", ButtonVariant::Ghost, theme)
                        .h(px(26.0)).text_size(px(11.5))
                        .on_click(cx.listener(|this, _ev, _w, cx| {
                            this.set_confirm_reset_app_modes(false, cx);
                        })),
                )
                .child(
                    button("pref-appmode-rstall-ok", "确认重置", ButtonVariant::Danger, theme)
                        .h(px(26.0)).text_size(px(11.5))
                        .on_click(cx.listener(move |this, _ev, _w, cx| {
                            if online {
                                this.controller().dispatch_ext(StudioActionExt::ResetAppMode { app: None });
                                this.set_confirm_reset_app_modes(false, cx);
                            }
                        })),
                );
        } else {
            well_actions = well_actions.child(
                button_with_icon("pref-appmode-rstall-ask", IconName::RotateCcw, "重置自动统计", ButtonVariant::Secondary, theme)
                    .h(px(26.0)).px(px(10.0)).text_size(px(11.5))
                    .when(!online, |d| d.opacity(0.45))
                    .when(online, |d| d.on_click(cx.listener(|this, _ev, _w, cx| {
                        this.set_confirm_reset_app_modes(true, cx);
                    }))),
            );
        }
    }

    let input_en = input_entity.clone();
    let input_zh = input_entity.clone();
    let add_bar = div()
        .w_full().min_w_0().flex().flex_wrap().items_center().gap(px(8.0))
        .child(div().flex_1().min_w(px(200.0)).child(input_entity))
        .child(
            button("pref-add-en-rule", "固定英文", ButtonVariant::Secondary, theme)
                .h(px(30.0)).text_size(px(12.0))
                .when(!can_add, |d| d.opacity(0.45))
                .when(can_add, |d| d.on_click(cx.listener(move |this, _ev, _w, cx| {
                    let app = input_en.read(cx).text().trim().to_owned();
                    if is_valid_app_target(&app) {
                        this.controller().dispatch_ext(StudioActionExt::SetAppModeState {
                            app,
                            mode: Some("en".to_owned()),
                        });
                        input_en.update(cx, |i, cx| i.set_text("", cx));
                        cx.notify();
                    }
                }))),
        )
        .child(
            button("pref-add-zh-rule", "固定中文", ButtonVariant::Secondary, theme)
                .h(px(30.0)).text_size(px(12.0))
                .when(!can_add, |d| d.opacity(0.45))
                .when(can_add, |d| d.on_click(cx.listener(move |this, _ev, _w, cx| {
                    let app = input_zh.read(cx).text().trim().to_owned();
                    if is_valid_app_target(&app) {
                        this.controller().dispatch_ext(StudioActionExt::SetAppModeState {
                            app,
                            mode: Some("zh".to_owned()),
                        });
                        input_zh.update(cx, |i, cx| i.set_text("", cx));
                        cx.notify();
                    }
                }))),
        );

    let rules_well = sunken_well(theme)
        .w_full().min_w_0().flex().flex_col().gap(px(10.0))
        .child(
            div().w_full().min_w_0().flex().flex_wrap().items_center().justify_between().gap(px(8.0))
                .child(div().text_size(px(12.0)).font_weight(FontWeight::MEDIUM).text_color(theme.text_secondary).child(format!("应用初始中英文规则（{rule_count}）")))
                .child(well_actions),
        )
        .child(render_app_list(online, privacy_mode, cfg, observed, theme, cx))
        .child(add_bar);

    div().w_full().min_w_0().px(px(16.0)).py(px(12.0)).flex().flex_col().gap(px(12.0))
        .child(header_row)
        .child(rules_well)
}

fn render_app_list(
    online: bool,
    privacy_mode: bool,
    cfg: &StudioConfigSummary,
    observed: &[AppModeEntrySummary],
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    if observed.is_empty() && cfg.app_modes.is_empty() {
        return div().w_full().py(px(10.0)).flex().justify_center().text_size(px(11.5)).text_color(theme.text_muted)
            .child("暂无已记录或手动固定的应用；正常在各应用打字后会自动积累，或直接在下方指定固定应用");
    }

    let mode_opts = [
        SegmentOption::new("auto", "自动"),
        SegmentOption::new("zh", "中文"),
        SegmentOption::new("en", "英文"),
    ];
    let mut rows = div()
        .id(ElementId::Name("pref-appmode-scroll".into()))
        .w_full().min_w_0().max_h(px(224.0)).overflow_y_scroll()
        .rounded(theme.radius.sm).bg(theme.bg_panel).border_1().border_color(theme.border)
        .flex().flex_col();

    if !observed.is_empty() {
        for (idx, entry) in observed.iter().enumerate() {
            let selected = entry.override_mode.as_deref().unwrap_or("auto");
            let (app_seg, app_rst) = (entry.app.clone(), entry.app.clone());
            let shell_seg = cx.entity().clone();
            let (eff_label, eff_tone) = if entry.effective_mode == "en" {
                ("默认英文", BadgeTone::Primary)
            } else {
                ("默认中文", BadgeTone::Neutral)
            };
            let show_reset = entry.zh_score + entry.en_score > 0.01 && !privacy_mode;

            rows = rows.child(
                div().w_full().min_w_0().px(px(12.0)).py(px(8.0))
                    .when(idx > 0, |d| d.border_t_1().border_color(theme.border_subtle))
                    .flex().flex_wrap().items_center().justify_between().gap(px(8.0))
                    .child(
                        div().flex_1().min_w_0().flex().flex_col().gap(px(2.0))
                            .child(
                                div().flex().items_center().gap(px(8.0))
                                    .child(mono_text(theme).min_w_0().truncate().text_size(px(12.0)).font_weight(FontWeight::SEMIBOLD).text_color(theme.text).child(entry.app.clone()))
                                    .child(status_badge(eff_label, eff_tone, false, theme)),
                            )
                            .child(div().text_size(px(11.0)).text_color(theme.text_muted).child(app_mode_subtitle(entry))),
                    )
                    .child(
                        div().flex_shrink_0().flex().items_center().gap(px(6.0))
                            .child(segmented_control_disabled(
                                format!("pref-appmode-tri-{idx}"),
                                &mode_opts,
                                selected,
                                !online,
                                theme,
                                move |id: SharedString, _w, cx| {
                                    let target = match id.as_ref() {
                                        "zh" => Some("zh".to_owned()),
                                        "en" => Some("en".to_owned()),
                                        _ => None,
                                    };
                                    shell_seg.update(cx, |s, cx| {
                                        s.controller().dispatch_ext(StudioActionExt::SetAppModeState {
                                            app: app_seg.clone(),
                                            mode: target,
                                        });
                                        cx.notify();
                                    });
                                },
                            ))
                            .when(show_reset, |d| {
                                d.child(
                                    icon_button(format!("pref-appmode-rst-{idx}"), IconName::RotateCcw, ButtonVariant::Ghost, theme)
                                        .size(px(26.0))
                                        .when(!online, |b| b.opacity(0.45))
                                        .when(online, |b| b.on_click(cx.listener(move |this, _ev, _w, cx| {
                                            this.controller().dispatch_ext(StudioActionExt::ResetAppMode {
                                                app: Some(app_rst.clone()),
                                            });
                                            cx.notify();
                                        }))),
                                )
                            }),
                    ),
            );
        }
    } else {
        for (idx, rule) in cfg.app_modes.iter().enumerate() {
            let remove_id = rule.app_id.clone();
            let (mode_label, tone) = match rule.mode.as_str() {
                "ascii" => ("默认英文", BadgeTone::Primary),
                "privacy_zdr" => ("强制无痕 ZDR", BadgeTone::Warning),
                _ => ("默认中文", BadgeTone::Neutral),
            };
            rows = rows.child(
                div().w_full().min_w_0().px(px(12.0)).py(px(8.0))
                    .when(idx > 0, |d| d.border_t_1().border_color(theme.border_subtle))
                    .flex().items_center().justify_between().gap(px(8.0))
                    .child(
                        div().flex_1().min_w_0().flex().items_center().gap(px(8.0))
                            .child(mono_text(theme).min_w_0().truncate().text_size(px(12.0)).font_weight(FontWeight::SEMIBOLD).text_color(theme.text).child(rule.app_id.clone()))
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
    div().w_full().min_w_0().child(rows)
}
