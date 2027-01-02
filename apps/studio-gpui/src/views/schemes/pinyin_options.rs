//! 全拼简码/混拼、V2.1 邻键 1-edit 纠错与 11 组模糊音折叠区。

use gpui::{
    Context, Div, FontWeight, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, px,
};
use otoha_fluent_widgets::{
    BadgeTone, FluentTheme, IconName, disclosure_section, settings_card, settings_group,
    status_badge, toggle_switch,
};

use crate::data::{ExtendedConfigPatch, ExtendedConfigSummary, FUZZY_PINYIN_PAIRS, StudioActionExt};
use crate::shell::StudioAppShell;

/// 渲染全拼与纠错增强设置分组（含 V2.1 11 组模糊音折叠区）。
pub(super) fn render_pinyin_options(
    online: bool,
    ext: &ExtendedConfigSummary,
    fuzzy_expanded: bool,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let abbr = ext.abbr_pinyin_enabled;
    let typo = ext.typo_1edit_enabled;
    let mask = ext.fuzzy_pinyin_mask;
    let enabled_fuzzy_count = FUZZY_PINYIN_PAIRS.iter().filter(|(bit, _, _)| (mask & bit) != 0).count();

    let mut initials_row = div().w_full().min_w_0().flex().flex_wrap().gap(px(6.0));
    let mut finals_row = div().w_full().min_w_0().flex().flex_wrap().gap(px(6.0));
    for (idx, &(bit, label, group)) in FUZZY_PINYIN_PAIRS.iter().enumerate() {
        let active = (mask & bit) != 0;
        let hover_border = theme.border_strong;
        let chip = div()
            .id(format!("scheme-fuzzy-chip-{idx}"))
            .h(px(28.0))
            .px(px(12.0))
            .rounded(theme.radius.sm)
            .border_1()
            .border_color(if active { theme.primary } else { theme.border })
            .bg(if active { theme.primary_bg } else { theme.bg_panel })
            .text_size(px(12.0))
            .font_weight(if active { FontWeight::MEDIUM } else { FontWeight::NORMAL })
            .text_color(if active { theme.primary } else { theme.text_secondary })
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(move |s| s.border_color(hover_border))
            .on_click(cx.listener(move |this, _ev, _w, cx| {
                if !online {
                    return;
                }
                let next_mask = mask ^ bit;
                this.controller().dispatch_ext(StudioActionExt::PatchConfig(
                    ExtendedConfigPatch::FuzzyPinyinMask(next_mask),
                ));
                cx.notify();
            }))
            .child(label);

        if group == "声母" {
            initials_row = initials_row.child(chip);
        } else {
            finals_row = finals_row.child(chip);
        }
    }

    let fuzzy_body = div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(div().text_size(px(11.5)).font_weight(FontWeight::MEDIUM).text_color(theme.text_secondary).child("声母模糊音（6 组）"))
                .child(initials_row),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(div().text_size(px(11.5)).font_weight(FontWeight::MEDIUM).text_color(theme.text_secondary).child("韵母模糊音（5 组）"))
                .child(finals_row),
        );

    let shell_toggle = cx.entity().clone();
    let fuzzy_disclosure = disclosure_section(
        "scheme-fuzzy-disclosure",
        "模糊音设置（V2.1 · 11 组）",
        Some("支持平翘舌、鼻边音及前后鼻音独立开关，实时作用于全拼与双拼".into()),
        Some(
            status_badge(
                format!("{enabled_fuzzy_count} / {} 已启用", FUZZY_PINYIN_PAIRS.len()),
                if enabled_fuzzy_count > 0 { BadgeTone::Primary } else { BadgeTone::Neutral },
                enabled_fuzzy_count > 0,
                theme,
            )
            .into_any_element(),
        ),
        fuzzy_expanded,
        theme,
        move |_w, cx| {
            shell_toggle.update(cx, |s, cx| s.toggle_schemes_fuzzy(cx));
        },
        fuzzy_body.into_any_element(),
    );

    settings_group(
        "全拼简码、纠错与模糊音",
        Some("配置全拼混拼策略、邻键单错纠错与声韵母模糊音分组".into()),
        None,
        vec![
            settings_card(
                Some(IconName::Zap),
                "全拼简码与简全混拼",
                Some("允许使用声母简拼或混拼快速匹配高频词组与整句".into()),
                toggle_switch("scheme-abbr-pinyin", abbr, !online, theme)
                    .on_click(cx.listener(move |this, _ev, _w, cx| {
                        if online {
                            this.controller().dispatch_ext(StudioActionExt::PatchConfig(
                                ExtendedConfigPatch::AbbrPinyinEnabled(!abbr),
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
                Some(IconName::Shield),
                "邻键 1-edit 拼写纠错（V2.1）",
                Some("自动容忍相邻按键误触、单字符遗漏或相邻换位".into()),
                toggle_switch("scheme-typo-1edit", typo, !online, theme)
                    .on_click(cx.listener(move |this, _ev, _w, cx| {
                        if online {
                            this.controller().dispatch_ext(StudioActionExt::PatchConfig(
                                ExtendedConfigPatch::Typo1EditEnabled(!typo),
                            ));
                            cx.notify();
                        }
                    }))
                    .into_any_element(),
                None,
                theme,
            )
            .into_any_element(),
            fuzzy_disclosure.into_any_element(),
        ],
        theme,
    )
}
