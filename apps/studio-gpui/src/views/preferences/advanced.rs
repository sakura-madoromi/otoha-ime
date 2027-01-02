//! 高级手感与隐私选项渐进披露折叠区（1:1 对齐 `DecodingContextSection.vue`）。
//!
//! 严格遵循无卡片嵌套卡片原则（`DESIGN.md §7`），在 `disclosure_section_toned` 内使用
//! `border_t_1` 平铺行渲染全部 12 项设置；应用豁免芯片编辑器拆分至 `advanced_exempt.rs`。

use gpui::{
    AnyElement, Context, Div, FontWeight, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder, px,
};
use otoha_fluent_widgets::{
    BadgeTone, CardTone, FluentTheme, IconName, SegmentOption, disclosure_section_toned,
    segmented_control_disabled, slider_row, status_badge, toggle_switch,
};

use crate::data::{ExtendedConfigPatch, ExtendedConfigSummary, StudioActionExt};
use crate::shell::StudioAppShell;

use super::advanced_exempt::render_app_list_row;

fn flat_row(
    first: bool,
    title: impl Into<SharedString>,
    badge: Option<AnyElement>,
    desc: impl Into<SharedString>,
    control: AnyElement,
    dimmed: bool,
    theme: &FluentTheme,
) -> Div {
    div()
        .w_full().min_w_0().py(px(11.0))
        .when(!first, |d| d.border_t_1().border_color(theme.border_subtle))
        .when(dimmed, |d| d.opacity(0.6))
        .flex().flex_wrap().items_center().justify_between().gap(px(14.0))
        .child(
            div().flex_1().min_w(px(220.0)).flex().flex_col().gap(px(2.0))
                .child(
                    div().flex().flex_wrap().items_center().gap(px(8.0))
                        .child(div().text_size(px(13.0)).font_weight(FontWeight::MEDIUM).text_color(theme.text).child(title.into()))
                        .when_some(badge, |d, b| d.child(b)),
                )
                .child(div().text_size(px(11.5)).text_color(theme.text_muted).child(desc.into())),
        )
        .child(div().flex_shrink_0().child(control))
}

#[allow(clippy::too_many_arguments)]
fn patch_toggle_row(
    first: bool,
    id: &'static str,
    title: &'static str,
    badge: Option<AnyElement>,
    desc: &'static str,
    checked: bool,
    disabled: bool,
    dimmed: bool,
    next_patch: ExtendedConfigPatch,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let control = toggle_switch(id, checked, disabled, theme)
        .on_click(cx.listener(move |this, _ev, _w, cx| {
            if !disabled {
                this.controller().dispatch_ext(StudioActionExt::PatchConfig(next_patch.clone()));
                cx.notify();
            }
        }))
        .into_any_element();
    flat_row(first, title, badge, desc, control, dimmed, theme)
}

/// 渲染「高级手感与隐私选项」折叠容器。
pub(super) fn render_advanced_disclosure(
    shell: &StudioAppShell,
    online: bool,
    privacy_mode: bool,
    ext: &ExtendedConfigSummary,
    expanded: bool,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let excl_input = shell.excluded_app_input().clone();
    let stats_excl_input = shell.stats_excluded_app_input().clone();

    let brace_mode = ext.brace_punct_mode.clone();
    let cycle_off = ext.sentence_cycle_key == "off";
    let margin_x10 = ((ext.sentence_cycle_hint_margin * 10.0).round() as u16).min(30);
    let delay_ms = ext.sentence_cycle_hint_delay_ms.min(1000);
    let chunk_enabled = ext.chunk_grid_enabled;
    let chunk_margin_x100 = ((ext.chunk_low_margin_threshold * 100.0).round() as u16).min(500);

    let brace_opts = [
        SegmentOption::new("corner", "「」单直角"),
        SegmentOption::new("double_corner", "『』双直角"),
        SegmentOption::new("halfwidth", "{} 半角"),
    ];
    let (sh_brace, sh_dm, sh_im, sh_dd, sh_id, sh_dc, sh_ic) = (
        cx.entity().clone(),
        cx.entity().clone(),
        cx.entity().clone(),
        cx.entity().clone(),
        cx.entity().clone(),
        cx.entity().clone(),
        cx.entity().clone(),
    );

    let margin_label = if margin_x10 == 0 {
        "关闭".to_owned()
    } else {
        format!("{:.1}", f32::from(margin_x10) / 10.0)
    };
    let cycle_disabled = !online || cycle_off;
    let chunk_disabled = !online || !chunk_enabled;
    let stats_disabled = !online || privacy_mode;

    let body = div()
        .w_full().min_w_0().flex().flex_col()
        .child(patch_toggle_row(
            true, "adv-comma-paging", "逗号与句号翻页（, / .）", None,
            "关闭时使用减号与等号（- / =）翻页，把逗号和句号留给标点顶屏",
            ext.comma_period_paging, !online, false,
            ExtendedConfigPatch::CommaPeriodPaging(!ext.comma_period_paging), theme, cx,
        ))
        .child(patch_toggle_row(
            false, "adv-smart-num", "数字与协议前缀后自动半角标点", None,
            "在数字后紧跟 . 或 :（如 3.14、12:30）以及 https / localhost 等协议前缀后输入 : 时自动保持半角",
            ext.smart_number_punct, !online, false,
            ExtendedConfigPatch::SmartNumberPunct(!ext.smart_number_punct), theme, cx,
        ))
        .child(flat_row(
            false, "中文标点下 Shift + [ / ] 输出（花括号键）", None,
            "复刻雾凇拼音习惯：默认输出「」，可在全角中文标点态一键打出直角引号，半角标点态下始终保留 {}",
            segmented_control_disabled(
                "adv-brace-mode", &brace_opts, &brace_mode, !online, theme,
                move |id: SharedString, _w, cx| {
                    sh_brace.update(cx, |s, cx| {
                        s.controller().dispatch_ext(StudioActionExt::PatchConfig(
                            ExtendedConfigPatch::BracePunctMode(id.to_string()),
                        ));
                        cx.notify();
                    });
                },
            ).into_any_element(),
            false, theme,
        ))
        .child(patch_toggle_row(
            false, "adv-brackets", "方括号以词定字（[ / ]）", None,
            "按 [ 上屏当前候选第一个字，按 ] 上屏最后一个字",
            ext.select_char_brackets, !online, false,
            ExtendedConfigPatch::SelectCharBrackets(!ext.select_char_brackets), theme, cx,
        ))
        .child(patch_toggle_row(
            false, "adv-underline", "神经候选下划线标记", None,
            "为神经网络预测结果添加下划线，便于区分模型推理与词库直出",
            ext.candidate_underline, !online, false,
            ExtendedConfigPatch::CandidateUnderline(!ext.candidate_underline), theme, cx,
        ))
        .child(patch_toggle_row(
            false, "adv-cycle-badge", "整句轮换差异字标亮", None,
            "在备选整句旁标示与首选句不同的字词",
            ext.sentence_cycle_diff_badge, cycle_disabled, cycle_off,
            ExtendedConfigPatch::SentenceCycleDiffBadge(!ext.sentence_cycle_diff_badge), theme, cx,
        ))
        .child(flat_row(
            false,
            "低把握轮换提示阈值",
            None,
            "前两条整句分差低于该值时亮起轮换提示（0 为关闭，数值越高提示越积极）",
            slider_row(
                "adv-hint-margin",
                margin_label,
                (f32::from(margin_x10) / 30.0).clamp(0.0, 1.0),
                !cycle_disabled && margin_x10 >= 1,
                !cycle_disabled && margin_x10 < 30,
                theme,
                move |_w, cx| sh_dm.update(cx, |s, cx| {
                    s.controller().dispatch_ext(StudioActionExt::PatchConfig(
                        ExtendedConfigPatch::SentenceCycleHintMarginX100(margin_x10.saturating_sub(1) * 10),
                    ));
                    cx.notify();
                }),
                move |_w, cx| sh_im.update(cx, |s, cx| {
                    s.controller().dispatch_ext(StudioActionExt::PatchConfig(
                        ExtendedConfigPatch::SentenceCycleHintMarginX100((margin_x10 + 1).min(30) * 10),
                    ));
                    cx.notify();
                }),
            )
            .into_any_element(),
            cycle_off,
            theme,
        ))
        .child(flat_row(
            false,
            "轮换提示停手延迟",
            None,
            "停止击键满此时间后再显示轻提示，避免打字过程闪烁（范围 0–1000 ms）",
            slider_row(
                "adv-hint-delay",
                format!("{delay_ms} ms"),
                (delay_ms as f32 / 1000.0).clamp(0.0, 1.0),
                !cycle_disabled && delay_ms >= 50,
                !cycle_disabled && delay_ms < 1000,
                theme,
                move |_w, cx| sh_dd.update(cx, |s, cx| {
                    s.controller().dispatch_ext(StudioActionExt::PatchConfig(
                        ExtendedConfigPatch::SentenceCycleHintDelayMs(delay_ms.saturating_sub(50)),
                    ));
                    cx.notify();
                }),
                move |_w, cx| sh_id.update(cx, |s, cx| {
                    s.controller().dispatch_ext(StudioActionExt::PatchConfig(
                        ExtendedConfigPatch::SentenceCycleHintDelayMs((delay_ms + 50).min(1000)),
                    ));
                    cx.notify();
                }),
            )
            .into_any_element(),
            cycle_off,
            theme,
        ))
        .child(flat_row(
            false,
            "修订矩阵低置信提示阈值",
            None,
            "展开二维矩阵时，逐字 top1 - top2 分差低于此值将在第 0 行显示琥珀虚线低置信提示",
            slider_row(
                "adv-chunk-margin",
                format!("{:.2}", f32::from(chunk_margin_x100) / 100.0),
                (f32::from(chunk_margin_x100) / 500.0).clamp(0.0, 1.0),
                !chunk_disabled && chunk_margin_x100 >= 5,
                !chunk_disabled && chunk_margin_x100 < 500,
                theme,
                move |_w, cx| sh_dc.update(cx, |s, cx| {
                    s.controller().dispatch_ext(StudioActionExt::PatchConfig(
                        ExtendedConfigPatch::ChunkLowMarginThresholdX100(chunk_margin_x100.saturating_sub(5)),
                    ));
                    cx.notify();
                }),
                move |_w, cx| sh_ic.update(cx, |s, cx| {
                    s.controller().dispatch_ext(StudioActionExt::PatchConfig(
                        ExtendedConfigPatch::ChunkLowMarginThresholdX100((chunk_margin_x100 + 5).min(500)),
                    ));
                    cx.notify();
                }),
            )
            .into_any_element(),
            !chunk_enabled,
            theme,
        ))
        .child(patch_toggle_row(
            false,
            "adv-stats-enabled",
            "本地零明文打字统计",
            privacy_mode.then(|| status_badge("已由隐私模式暂停", BadgeTone::Neutral, false, theme).into_any_element()),
            "仅记录字数与耗时统计用于「统计概览」展示，绝不保存任何文字",
            ext.stats_enabled,
            stats_disabled,
            false,
            ExtendedConfigPatch::StatsEnabled(!ext.stats_enabled),
            theme,
            cx,
        ))
        .child(render_app_list_row(
            "excluded-apps",
            "隐私直通应用（禁用中文输入）",
            "在密码管理器等敏感应用窗口内直接透传英文，完全绕过输入法引擎且零统计",
            excl_input,
            ext.excluded_apps.clone(),
            online,
            false,
            theme,
            cx,
        ))
        .child(render_app_list_row(
            "stats-excluded-apps",
            "仅排除统计的应用",
            "照常使用中文输入法，仅在这些应用窗口内暂停记录本地打字计数",
            stats_excl_input,
            ext.stats_excluded_apps.clone(),
            online,
            true,
            theme,
            cx,
        ));

    let exempt_total = ext.excluded_apps.len() + ext.stats_excluded_apps.len();
    let badge = (exempt_total > 0)
        .then(|| status_badge(format!("豁免 {exempt_total} 项"), BadgeTone::Neutral, false, theme).into_any_element());
    let shell_toggle = cx.entity().clone();
    disclosure_section_toned(
        "pref-advanced-disclosure",
        Some(IconName::Sliders),
        "高级手感与隐私选项",
        Some("翻页键 · 直角引号 · 以词定字 · 轮换灵敏度 · 隐私直通与统计排除".into()),
        badge,
        CardTone::Default,
        expanded,
        theme,
        move |_w, cx| {
            shell_toggle.update(cx, |s, cx| s.toggle_pref_advanced(cx));
        },
        body.into_any_element(),
    )
}
