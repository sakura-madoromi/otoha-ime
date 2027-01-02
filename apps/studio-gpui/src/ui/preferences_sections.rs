//! 偏好设置页的解码参数与应用模式分组渲染子模块。
//!
//! 从 `preferences_view` 拆出，使每个界面模块聚焦且不超过 350 行预算：
//! - `render_decoding_group`：神经整句推理、未完音节续写、繁体输出、候选数与解码束宽；
//! - `render_app_modes_group`：凹槽规则清单与内嵌 `FluentTextInput` 实时添加/移除。

use gpui::{
    Context, Div, FontWeight, IntoElement, ParentElement, StatefulInteractiveElement, Styled, div,
    px,
};
use otoha_fluent::{
    BadgeTone, ButtonVariant, FluentTheme, IconName, button, settings_card, settings_group,
    slider_row, status_badge, sunken_well, toggle_switch,
};

use crate::state::{AppModeRule, StudioAction, StudioConfigSummary};
use crate::ui::StudioAppShell;

pub(super) fn render_decoding_group(
    online: bool,
    cfg: &StudioConfigSummary,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let enabled = cfg.enabled;
    let partial = cfg.partial_completion_enabled;
    let traditional = cfg.traditional_chinese;
    let page_size = cfg.candidate_page_size;
    let beam_width = cfg.beam_width;

    let shell_dec_page = cx.entity().clone();
    let shell_inc_page = cx.entity().clone();
    let shell_dec_beam = cx.entity().clone();
    let shell_inc_beam = cx.entity().clone();

    settings_group(
        "解码与候选",
        Some("调整本地离线神经推理行为与候选栏分页参数".into()),
        None,
        vec![
            settings_card(
                Some(IconName::Sparkles),
                "启用神经整句推理",
                Some("关闭后退回基础拼音候选，暂停本地模型前向计算".into()),
                toggle_switch("pref-neural-enabled", enabled, !online, theme)
                    .on_click(cx.listener(move |this, _ev, _w, cx| {
                        if online {
                            this.controller().dispatch(StudioAction::SetEnabled(!enabled));
                            cx.notify();
                        }
                    }))
                    .into_any_element(),
                None,
                theme,
            )
            .into_any_element(),
            settings_card(
                Some(IconName::Zap),
                "未完音节续写预览",
                Some("拼音尚未输完时实时补全高频词组与整句预览".into()),
                toggle_switch("pref-partial-completion", partial, !online, theme)
                    .on_click(cx.listener(move |this, _ev, _w, cx| {
                        if online {
                            this.controller()
                                .dispatch(StudioAction::SetPartialCompletion(!partial));
                            cx.notify();
                        }
                    }))
                    .into_any_element(),
                None,
                theme,
            )
            .into_any_element(),
            settings_card(
                Some(IconName::Languages),
                "繁体中文输出",
                Some("将神经推理候选实时转换为繁体中文输出".into()),
                toggle_switch("pref-traditional", traditional, !online, theme)
                    .on_click(cx.listener(move |this, _ev, _w, cx| {
                        if online {
                            this.controller()
                                .dispatch(StudioAction::SetTraditional(!traditional));
                            cx.notify();
                        }
                    }))
                    .into_any_element(),
                None,
                theme,
            )
            .into_any_element(),
            settings_card(
                Some(IconName::Hash),
                "每页候选词数量",
                Some("控制候选栏单页展示条数（范围 3–9）".into()),
                slider_row(
                    "pref-page-size",
                    format!("{page_size} 项"),
                    f32::from(page_size.saturating_sub(3)) / 6.0,
                    online && page_size > 3,
                    online && page_size < 9,
                    theme,
                    move |_w, cx| {
                        shell_dec_page.update(cx, |s, cx| {
                            s.controller()
                                .dispatch(StudioAction::SetCandidatePageSize(page_size - 1));
                            cx.notify();
                        });
                    },
                    move |_w, cx| {
                        shell_inc_page.update(cx, |s, cx| {
                            s.controller()
                                .dispatch(StudioAction::SetCandidatePageSize(page_size + 1));
                            cx.notify();
                        });
                    },
                )
                .into_any_element(),
                None,
                theme,
            )
            .into_any_element(),
            settings_card(
                Some(IconName::GitBranch),
                "神经解码束宽（Beam Width）",
                Some("越大候选质量越高但单步计算量相应增加（范围 2–8）".into()),
                slider_row(
                    "pref-beam-width",
                    format!("{beam_width}"),
                    f32::from(beam_width.saturating_sub(2)) / 6.0,
                    online && beam_width > 2,
                    online && beam_width < 8,
                    theme,
                    move |_w, cx| {
                        shell_dec_beam.update(cx, |s, cx| {
                            s.controller().dispatch(StudioAction::SetBeamWidth(beam_width - 1));
                            cx.notify();
                        });
                    },
                    move |_w, cx| {
                        shell_inc_beam.update(cx, |s, cx| {
                            s.controller().dispatch(StudioAction::SetBeamWidth(beam_width + 1));
                            cx.notify();
                        });
                    },
                )
                .into_any_element(),
                None,
                theme,
            )
            .into_any_element(),
        ],
        theme,
    )
}

pub(super) fn render_app_modes_group(
    shell: &StudioAppShell,
    online: bool,
    cfg: &StudioConfigSummary,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let mut rules_well = sunken_well(theme).w_full().min_w_0().flex().flex_col().gap(px(8.0));
    if cfg.app_modes.is_empty() {
        rules_well = rules_well.child(
            div()
                .text_size(px(12.0))
                .text_color(theme.text_muted)
                .child("尚未配置应用模式覆盖规则。"),
        );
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
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(theme.text)
                                    .child(rule.app_id.clone()),
                            )
                            .child(status_badge(mode_label, tone, false, theme)),
                    )
                    .child(
                        button(
                            format!("pref-remove-appmode-{idx}"),
                            "移除",
                            ButtonVariant::Ghost,
                            theme,
                        )
                        .h(px(26.0))
                        .on_click(cx.listener(move |this, _ev, _w, cx| {
                            if online {
                                this.controller()
                                    .dispatch(StudioAction::RemoveAppMode(remove_id.clone()));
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
            button("pref-add-ascii-rule", "添加为英文应用", ButtonVariant::Secondary, theme)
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
                    this.app_mode_input()
                        .update(cx, |input, cx| input.set_text("", cx));
                    cx.notify();
                })),
        );

    settings_group(
        "应用模式",
        Some("按前台应用进程或窗口类自动切换初始中英文与无痕策略".into()),
        None,
        vec![
            settings_card(
                Some(IconName::AppWindow),
                "按应用自动覆盖模式",
                Some("新规则立即写入本地配置并在切换窗口时生效".into()),
                status_badge(
                    format!("{} 条规则", cfg.app_modes.len()),
                    BadgeTone::Neutral,
                    false,
                    theme,
                )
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
