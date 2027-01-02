//! 高级手感与隐私直通折叠区（`disclosure_section`）。

use gpui::{
    Context, Div, FontWeight, IntoElement, ParentElement, SharedString, StatefulInteractiveElement,
    Styled, div, px,
};
use otoha_fluent_widgets::{
    BadgeTone, ButtonVariant, FluentTheme, IconName, SegmentOption, button, disclosure_section,
    icon_button, mono_text, segmented_control, settings_card, slider_row, status_badge,
    sunken_well, toggle_switch,
};

use crate::data::{ExtendedConfigPatch, ExtendedConfigSummary, StudioActionExt};
use crate::shell::StudioAppShell;

/// 渲染高级手感与隐私直通折叠容器。
pub(super) fn render_advanced_disclosure(
    shell: &StudioAppShell,
    online: bool,
    ext: &ExtendedConfigSummary,
    expanded: bool,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let comma_paging = ext.comma_period_paging;
    let smart_num = ext.smart_number_punct;
    let brackets = ext.select_char_brackets;
    let underline = ext.candidate_underline;
    let diff_badge = ext.sentence_cycle_diff_badge;
    let brace_mode = ext.brace_punct_mode.clone();
    let margin_x100 = (ext.sentence_cycle_hint_margin * 100.0).round() as u16;
    let delay_ms = ext.sentence_cycle_hint_delay_ms;
    let excluded = ext.excluded_apps.clone();
    let stats_excluded = ext.stats_excluded_apps.clone();

    let brace_opts = [
        SegmentOption::new("corner", "「」"),
        SegmentOption::new("double_corner", "『』"),
        SegmentOption::new("halfwidth", "{}"),
    ];
    let shell_brace = cx.entity().clone();
    let shell_dec_m = cx.entity().clone();
    let shell_inc_m = cx.entity().clone();
    let shell_dec_d = cx.entity().clone();
    let shell_inc_d = cx.entity().clone();

    let toggles = div()
        .w_full().min_w_0().flex().flex_col().gap(px(8.0))
        .child(settings_card(
            Some(IconName::ArrowLeftRight), "逗号与句号翻页",
            Some("使用 , / . 键快速切换候选词上一页与下一页".into()),
            toggle_switch("adv-comma-paging", comma_paging, !online, theme).on_click(cx.listener(move |this, _ev, _w, cx| {
                if online { this.controller().dispatch_ext(StudioActionExt::PatchConfig(ExtendedConfigPatch::CommaPeriodPaging(!comma_paging))); cx.notify(); }
            })).into_any_element(), None, theme,
        ))
        .child(settings_card(
            Some(IconName::Hash), "数字后智能半角标点",
            Some("紧跟数字输入 . 或 : 时自动输出半角小数点与冒号".into()),
            toggle_switch("adv-smart-num", smart_num, !online, theme).on_click(cx.listener(move |this, _ev, _w, cx| {
                if online { this.controller().dispatch_ext(StudioActionExt::PatchConfig(ExtendedConfigPatch::SmartNumberPunct(!smart_num))); cx.notify(); }
            })).into_any_element(), None, theme,
        ))
        .child(settings_card(
            Some(IconName::Keyboard), "中文标点花括号映射",
            Some("选择中文状态下 { } 键输出的引号风格".into()),
            segmented_control("adv-brace-mode", &brace_opts, &brace_mode, theme, move |id: SharedString, _w, cx| {
                if online { shell_brace.update(cx, |s, cx| { s.controller().dispatch_ext(StudioActionExt::PatchConfig(ExtendedConfigPatch::BracePunctMode(id.to_string()))); cx.notify(); }); }
            }).into_any_element(), None, theme,
        ))
        .child(settings_card(
            Some(IconName::Check), "方括号以词定字",
            Some("按 [ 或 ] 选取当前词组的首字或尾字上屏".into()),
            toggle_switch("adv-brackets", brackets, !online, theme).on_click(cx.listener(move |this, _ev, _w, cx| {
                if online { this.controller().dispatch_ext(StudioActionExt::PatchConfig(ExtendedConfigPatch::SelectCharBrackets(!brackets))); cx.notify(); }
            })).into_any_element(), None, theme,
        ))
        .child(settings_card(
            Some(IconName::Sparkles), "神经预测候选下划线标识",
            Some("以轻柔下划线区分神经推理与词库直出候选".into()),
            toggle_switch("adv-underline", underline, !online, theme).on_click(cx.listener(move |this, _ev, _w, cx| {
                if online { this.controller().dispatch_ext(StudioActionExt::PatchConfig(ExtendedConfigPatch::CandidateUnderline(!underline))); cx.notify(); }
            })).into_any_element(), None, theme,
        ))
        .child(settings_card(
            Some(IconName::Info), "整句轮换差异角标",
            Some("显示可轮换整句间的差异提示角标".into()),
            toggle_switch("adv-cycle-badge", diff_badge, !online, theme).on_click(cx.listener(move |this, _ev, _w, cx| {
                if online { this.controller().dispatch_ext(StudioActionExt::PatchConfig(ExtendedConfigPatch::SentenceCycleDiffBadge(!diff_badge))); cx.notify(); }
            })).into_any_element(), None, theme,
        ))
        .child(settings_card(
            Some(IconName::Sliders), "轮换提示分差阈值", Some("范围 0.00–3.00，越低提示越积极".into()),
            slider_row(
                "adv-hint-margin", format!("{:.2}", f32::from(margin_x100) / 100.0), (f32::from(margin_x100) / 300.0).clamp(0.0, 1.0),
                online && margin_x100 >= 10, online && margin_x100 < 300, theme,
                move |_w, cx| shell_dec_m.update(cx, |s, cx| { s.controller().dispatch_ext(StudioActionExt::PatchConfig(ExtendedConfigPatch::SentenceCycleHintMarginX100(margin_x100.saturating_sub(10)))); cx.notify(); }),
                move |_w, cx| shell_inc_m.update(cx, |s, cx| { s.controller().dispatch_ext(StudioActionExt::PatchConfig(ExtendedConfigPatch::SentenceCycleHintMarginX100((margin_x100 + 10).min(300)))); cx.notify(); }),
            ).into_any_element(), None, theme,
        ))
        .child(settings_card(
            Some(IconName::RefreshCw), "轮换提示延迟", Some("范围 0–2000 ms，避免高速输入时视觉闪烁".into()),
            slider_row(
                "adv-hint-delay", format!("{delay_ms} ms"), (delay_ms as f32 / 2000.0).clamp(0.0, 1.0),
                online && delay_ms >= 50, online && delay_ms < 2000, theme,
                move |_w, cx| shell_dec_d.update(cx, |s, cx| { s.controller().dispatch_ext(StudioActionExt::PatchConfig(ExtendedConfigPatch::SentenceCycleHintDelayMs(delay_ms.saturating_sub(50)))); cx.notify(); }),
                move |_w, cx| shell_inc_d.update(cx, |s, cx| { s.controller().dispatch_ext(StudioActionExt::PatchConfig(ExtendedConfigPatch::SentenceCycleHintDelayMs((delay_ms + 50).min(2000)))); cx.notify(); }),
            ).into_any_element(), None, theme,
        ))
        .child(render_app_list_editor("excluded-apps", "隐私直通应用（excluded_apps）", "以下应用完全跳过输入法引擎、学习与统计", shell.excluded_app_input().clone(), excluded, online, false, theme, cx))
        .child(render_app_list_editor("stats-excluded-apps", "仅排除统计应用（stats_excluded_apps）", "以下应用正常输入，但不计入本地打字统计", shell.stats_excluded_app_input().clone(), stats_excluded, online, true, theme, cx));

    let shell_toggle = cx.entity().clone();
    disclosure_section(
        "pref-advanced-disclosure",
        "高级手感与隐私直通应用",
        Some("翻页、智能标点、花括号风格、轮换提示参数及应用豁免列表".into()),
        Some(
            status_badge(
                format!("豁免 {} 项", ext.excluded_apps.len() + ext.stats_excluded_apps.len()),
                BadgeTone::Neutral,
                false,
                theme,
            )
            .into_any_element(),
        ),
        expanded,
        theme,
        move |_w, cx| {
            shell_toggle.update(cx, |s, cx| s.toggle_pref_advanced(cx));
        },
        toggles.into_any_element(),
    )
}

#[allow(clippy::too_many_arguments)]
fn render_app_list_editor(
    id_prefix: &'static str,
    title: &'static str,
    subtitle: &'static str,
    input: gpui::Entity<otoha_fluent_widgets::FluentTextInput>,
    items: Vec<String>,
    online: bool,
    is_stats_only: bool,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let mut chips = div().w_full().min_w_0().flex().flex_wrap().gap(px(6.0));
    if items.is_empty() {
        chips = chips.child(div().text_size(px(11.5)).text_color(theme.text_muted).child("当前无豁免应用。"));
    } else {
        for (idx, app) in items.iter().enumerate() {
            let mut next_items = items.clone();
            next_items.remove(idx);
            chips = chips.child(
                div()
                    .h(px(26.0))
                    .pl(px(10.0))
                    .pr(px(4.0))
                    .rounded(px(999.0))
                    .bg(theme.bg_panel)
                    .border_1()
                    .border_color(theme.border)
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .child(mono_text(theme).text_size(px(11.5)).text_color(theme.text).child(app.clone()))
                    .child(
                        icon_button(format!("{id_prefix}-rm-{idx}"), IconName::X, ButtonVariant::Ghost, theme)
                            .size(px(20.0))
                            .on_click(cx.listener(move |this, _ev, _w, cx| {
                                if !online {
                                    return;
                                }
                                let patch = if is_stats_only {
                                    ExtendedConfigPatch::StatsExcludedApps(next_items.clone())
                                } else {
                                    ExtendedConfigPatch::ExcludedApps(next_items.clone())
                                };
                                this.controller().dispatch_ext(StudioActionExt::PatchConfig(patch));
                                cx.notify();
                            })),
                    ),
            );
        }
    }

    let add_items = items.clone();
    let input_for_add = input.clone();
    sunken_well(theme)
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(div().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).text_color(theme.text).child(title))
                .child(div().text_size(px(11.0)).text_color(theme.text_muted).child(subtitle)),
        )
        .child(
            div()
                .w_full()
                .min_w_0()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(8.0))
                .child(div().flex_1().min_w(px(180.0)).child(input))
                .child(
                    button(format!("{id_prefix}-add"), "添加", ButtonVariant::Secondary, theme)
                        .h(px(30.0))
                        .on_click(cx.listener(move |this, _ev, _w, cx| {
                            if !online {
                                return;
                            }
                            let val = input_for_add.read(cx).text().trim().to_owned();
                            if val.is_empty() || add_items.iter().any(|x| x == &val) {
                                return;
                            }
                            let mut next = add_items.clone();
                            next.push(val);
                            let patch = if is_stats_only {
                                ExtendedConfigPatch::StatsExcludedApps(next)
                            } else {
                                ExtendedConfigPatch::ExcludedApps(next)
                            };
                            this.controller().dispatch_ext(StudioActionExt::PatchConfig(patch));
                            input_for_add.update(cx, |i, cx| i.set_text("", cx));
                            cx.notify();
                        })),
                ),
        )
        .child(chips)
}
