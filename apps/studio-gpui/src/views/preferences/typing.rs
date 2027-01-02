//! 常用输入手感设置分组（1:1 对齐 `AppearanceSection.vue`）。
//!
//! 包含：
//! - 每页候选词数量（`3..=9` 一键数字选择器，默认 `7`）；
//! - 中文标点一键顶屏 + 条件显示的 8 标点芯片（严格按 Vue 顺序 `, . ? ! ; : \ ^`）；
//! - 输出繁体中文；
//! - 双拼预编辑显示（仅双拼方案可见，`full_pinyin` 时自动隐藏）；
//! - 整句备选轮换快捷键。

use gpui::{
    Context, Div, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder, px, relative,
};
use otoha_fluent_widgets::{
    FluentTheme, IconName, SegmentOption, mono_text, segmented_control_disabled, settings_card,
    settings_group, toggle_switch,
};

use crate::data::{ExtendedConfigPatch, StudioAction, StudioActionExt, StudioConfigSummary};
use crate::shell::StudioAppShell;

const VUE_PUNCT_CHIPS: &[(&str, &str)] = &[
    (",", "，"),
    (".", "。"),
    ("?", "？"),
    ("!", "！"),
    (";", "；"),
    (":", "："),
    ("\\", "、"),
    ("^", "……"),
];

/// 渲染「常用输入手感」设置分组。
pub(super) fn render_typing_group(
    online: bool,
    cfg: &StudioConfigSummary,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let ext = &cfg.extended;
    let page_size = cfg.candidate_page_size;
    let adaptive_count = ext.adaptive_candidate_count;
    let traditional = cfg.traditional_chinese;
    let punct_on = ext.punct_auto_commit;
    let punct_keys = ext.punct_auto_commit_keys.clone();
    let preedit_mode = ext.double_pinyin_preedit_mode.clone();
    let cycle_key = ext.sentence_cycle_key.clone();
    let is_double_pinyin = cfg.input_scheme != "full_pinyin";

    // 每页候选词数量 3..=9 单行快捷按钮条
    let mut page_bar = div()
        .p(px(3.0))
        .rounded(theme.radius.sm)
        .bg(theme.bg_sunken)
        .border_1()
        .border_color(theme.border)
        .flex()
        .items_center()
        .gap(px(2.0));
    for n in 3u8..=9u8 {
        let selected = page_size == n;
        let hover_fg = theme.text;
        page_bar = page_bar.child(
            mono_text(theme)
                .id(format!("pref-page-size-{n}"))
                .size(px(28.0))
                .rounded(theme.radius.xs)
                .flex()
                .items_center()
                .justify_center()
                .pb(px(1.0))
                .text_size(px(12.0))
                .line_height(relative(1.0))
                .font_weight(FontWeight::SEMIBOLD)
                .when(selected, |d| {
                    d.bg(theme.bg_elevated)
                        .text_color(theme.primary)
                        .shadow(theme.card_shadows())
                })
                .when(!selected, |d| d.text_color(theme.text_secondary))
                .when(!online, |d| d.opacity(0.45))
                .when(online, |d| {
                    d.cursor_pointer()
                        .when(!selected, |s| s.hover(move |h| h.text_color(hover_fg)))
                        .on_click(cx.listener(move |this, _ev, _w, cx| {
                            this.controller().dispatch(StudioAction::SetCandidatePageSize(n));
                            cx.notify();
                        }))
                })
                .child(format!("{n}")),
        );
    }

    // 中文标点一键顶屏 8 芯片（仅在开启时展示）
    let punct_footer = punct_on.then(|| {
        let mut chips = div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(6.0))
            .child(
                div()
                    .mr(px(4.0))
                    .text_size(px(11.5))
                    .text_color(theme.text_muted)
                    .child("启用顶屏标点："),
            );
        for (idx, &(k, zh)) in VUE_PUNCT_CHIPS.iter().enumerate() {
            let active = punct_keys.iter().any(|item| item == k);
            let keys_next = punct_keys.clone();
            let chip_key = k.to_owned();
            let hover_border = theme.border_strong;
            let hover_fg = theme.text;
            chips = chips.child(
                mono_text(theme)
                    .id(format!("pref-punct-chip-{idx}"))
                    .h(px(26.0))
                    .px(px(10.0))
                    .pb(px(1.0))
                    .rounded(theme.radius.sm)
                    .border_1()
                    .border_color(if active { theme.primary.opacity(0.45) } else { theme.border })
                    .bg(if active { theme.primary_bg } else { theme.bg_panel })
                    .text_size(px(12.0))
                    .line_height(relative(1.0))
                    .font_weight(if active { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
                    .text_color(if active { theme.primary } else { theme.text_muted })
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(!online, |d| d.opacity(0.45))
                    .when(online, |d| {
                        d.cursor_pointer()
                            .hover(move |s| s.border_color(hover_border).text_color(hover_fg))
                            .on_click(cx.listener(move |this, _ev, _w, cx| {
                                let mut next = keys_next.clone();
                                if let Some(pos) = next.iter().position(|item| item == &chip_key) {
                                    next.remove(pos);
                                } else {
                                    next.push(chip_key.clone());
                                }
                                this.controller().dispatch_ext(StudioActionExt::PatchConfig(
                                    ExtendedConfigPatch::PunctAutoCommitKeys(next),
                                ));
                                cx.notify();
                            }))
                    })
                    .child(format!("{k} {zh}")),
            );
        }
        chips.into_any_element()
    });

    let preedit_opts = [
        SegmentOption::new("expanded", "展开全拼"),
        SegmentOption::new("compact", "紧凑原码"),
    ];
    let cycle_opts = [
        SegmentOption::new("tab", "Tab"),
        SegmentOption::new("grave", "反引号 `"),
        SegmentOption::new("off", "关闭"),
    ];
    let shell_preedit = cx.entity().clone();
    let shell_cycle = cx.entity().clone();

    let mut rows = vec![
        settings_card(
            Some(IconName::Hash),
            "每页候选词数量",
            Some("支持数字键 1–9 快速选词，默认 7 个".into()),
            page_bar.into_any_element(),
            None,
            theme,
        )
        .into_any_element(),
        settings_card(
            Some(IconName::Sliders),
            "长句自动精简候选数量",
            Some("首选整句较长时逐步减少同页其余候选词数量，避免单行候选栏过宽（上限仍受上方数量约束）".into()),
            toggle_switch("pref-adaptive-cand-count", adaptive_count, !online, theme)
                .on_click(cx.listener(move |this, _ev, _w, cx| {
                    if online {
                        this.controller().dispatch_ext(StudioActionExt::PatchConfig(
                            ExtendedConfigPatch::AdaptiveCandidateCount(!adaptive_count),
                        ));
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
            "中文标点一键顶屏",
            Some("打字途中敲下所选标点，直接把首选整句连同中文标点一并上屏".into()),
            toggle_switch("pref-punct-commit", punct_on, !online, theme)
                .on_click(cx.listener(move |this, _ev, _w, cx| {
                    if online {
                        this.controller().dispatch_ext(StudioActionExt::PatchConfig(
                            ExtendedConfigPatch::PunctAutoCommit(!punct_on),
                        ));
                        cx.notify();
                    }
                }))
                .into_any_element(),
            punct_footer,
            theme,
        )
        .into_any_element(),
        settings_card(
            Some(IconName::Languages),
            "输出繁体中文",
            Some("使用内置简繁词表实时将候选转换为繁体中文".into()),
            toggle_switch("pref-traditional", traditional, !online, theme)
                .on_click(cx.listener(move |this, _ev, _w, cx| {
                    if online {
                        this.controller().dispatch(StudioAction::SetTraditional(!traditional));
                        cx.notify();
                    }
                }))
                .into_any_element(),
            None,
            theme,
        )
        .into_any_element(),
    ];

    if is_double_pinyin {
        rows.push(
            settings_card(
                Some(IconName::Keyboard),
                "双拼预编辑显示",
                Some("展开全拼便于核对音节读音，紧凑原码直接显示按键编码（如 ve'ui'bu'vg）".into()),
                segmented_control_disabled(
                    "pref-dp-preedit",
                    &preedit_opts,
                    &preedit_mode,
                    !online,
                    theme,
                    move |id: SharedString, _w, cx| {
                        shell_preedit.update(cx, |s, cx| {
                            s.controller().dispatch_ext(StudioActionExt::PatchConfig(
                                ExtendedConfigPatch::DoublePinyinPreeditMode(id.to_string()),
                            ));
                            cx.notify();
                        });
                    },
                )
                .into_any_element(),
                None,
                theme,
            )
            .into_any_element(),
        );
    }

    rows.push(
        settings_card(
            Some(IconName::RefreshCw),
            "整句备选轮换快捷键",
            Some("遇到同音整句时，按此键原地切换多条整句候选".into()),
            segmented_control_disabled(
                "pref-sentence-cycle",
                &cycle_opts,
                &cycle_key,
                !online,
                theme,
                move |id: SharedString, _w, cx| {
                    shell_cycle.update(cx, |s, cx| {
                        s.controller().dispatch_ext(StudioActionExt::PatchConfig(
                            ExtendedConfigPatch::SentenceCycleKey(id.to_string()),
                        ));
                        cx.notify();
                    });
                },
            )
            .into_any_element(),
            None,
            theme,
        )
        .into_any_element(),
    );

    settings_group("常用输入手感", None, None, rows, theme)
}
