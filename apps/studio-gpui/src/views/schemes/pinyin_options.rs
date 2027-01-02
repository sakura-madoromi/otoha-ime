//! 全拼简码/混拼、V2.1 邻键 1-edit 纠错与 11 组模糊音折叠区（1:1 对齐 `InputSchemesView.vue`）。

use gpui::prelude::FluentBuilder;
use gpui::{
    Context, Div, FontWeight, IntoElement, ParentElement, StatefulInteractiveElement, Styled, div,
    px,
};
use otoha_fluent_widgets::{
    BadgeTone, ButtonVariant, FluentTheme, IconName, button, disclosure_section, mono_text,
    settings_card, status_badge, sunken_well, toggle_switch,
};

use crate::data::{ExtendedConfigPatch, ExtendedConfigSummary, StudioActionExt};
use crate::shell::StudioAppShell;

struct FuzzyPair {
    bit: u16,
    label: &'static str,
    example: &'static str,
}

const INITIAL_FUZZY_PAIRS: &[FuzzyPair] = &[
    FuzzyPair { bit: 1 << 0, label: "z / zh", example: "总 / 中" },
    FuzzyPair { bit: 1 << 1, label: "c / ch", example: "次 / 吃" },
    FuzzyPair { bit: 1 << 2, label: "s / sh", example: "思 / 是" },
    FuzzyPair { bit: 1 << 3, label: "l / n", example: "蓝 / 男" },
    FuzzyPair { bit: 1 << 4, label: "f / h", example: "发 / 花" },
    FuzzyPair { bit: 1 << 5, label: "r / l", example: "热 / 乐" },
];

const FINAL_FUZZY_PAIRS: &[FuzzyPair] = &[
    FuzzyPair { bit: 1 << 6, label: "an / ang", example: "班 / 帮" },
    FuzzyPair { bit: 1 << 7, label: "en / eng", example: "分 / 风" },
    FuzzyPair { bit: 1 << 8, label: "in / ing", example: "心 / 星" },
    FuzzyPair { bit: 1 << 9, label: "ian / iang", example: "先 / 香" },
    FuzzyPair { bit: 1 << 10, label: "uan / uang", example: "关 / 光" },
];

/// 渲染全拼简码、V2.1 1-edit 纠错（仅全拼显示）与 V2.1 11 组模糊音折叠区。
pub(super) fn render_pinyin_options(
    online: bool,
    is_full_pinyin: bool,
    supports_dag: bool,
    ext: &ExtendedConfigSummary,
    fuzzy_expanded: bool,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let abbr = ext.abbr_pinyin_enabled;
    let typo = ext.typo_1edit_enabled;
    let mask = ext.fuzzy_pinyin_mask & 0x07FF;
    let enabled_count = (mask.count_ones()) as usize;

    let mut container = div().w_full().min_w_0().flex().flex_col().gap(px(12.0));

    if is_full_pinyin {
        container = container
            .child(settings_card(
                Some(IconName::Keyboard),
                "全拼简码与简全混拼",
                Some("允许用声母简拼与完整音节混输整句（例如输入 wshizgr 输出「我是中国人」）".into()),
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
            ))
            .child(
                settings_card(
                    Some(IconName::Sparkles),
                    "全拼邻键 1-edit 纠错",
                    Some("自动容忍全拼中的单键误触、漏键或相邻换位（如 zhonngguo 到「中国」），双拼下自动禁用".into()),
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .when(!supports_dag, |d| {
                            d.child(status_badge("需 V2.1 模型", BadgeTone::Neutral, false, theme))
                        })
                        .child(
                            toggle_switch("scheme-typo-1edit", typo, !online || !supports_dag, theme)
                                .on_click(cx.listener(move |this, _ev, _w, cx| {
                                    if online && supports_dag {
                                        this.controller().dispatch_ext(StudioActionExt::PatchConfig(
                                            ExtendedConfigPatch::Typo1EditEnabled(!typo),
                                        ));
                                        cx.notify();
                                    }
                                })),
                        )
                        .into_any_element(),
                    None,
                    theme,
                )
                .when(!supports_dag, |c| c.opacity(0.65)),
            );
    }

    let mut fuzzy_body = div().w_full().min_w_0().flex().flex_col().gap(px(14.0));
    if !supports_dag {
        fuzzy_body = fuzzy_body.child(
            sunken_well(theme)
                .text_size(px(12.0))
                .text_color(theme.text_muted)
                .child("当前激活模型不支持 V2.1 DAG 原生模糊音，切换至 Otoha V2.1 模型后以下配置自动生效。"),
        );
    }

    let pair_list = |title: &str, pairs: &[FuzzyPair], id_prefix: &str, cx: &mut Context<StudioAppShell>| {
        let mut rows = div()
            .w_full()
            .min_w_0()
            .rounded(theme.radius.sm)
            .border_1()
            .border_color(theme.border)
            .bg(theme.bg_sunken.opacity(0.55))
            .flex()
            .flex_col();
        for (idx, item) in pairs.iter().enumerate() {
            let bit = item.bit;
            let on = (mask & bit) != 0;
            let disabled = !online || !supports_dag;
            rows = rows.child(
                div()
                    .w_full()
                    .min_w_0()
                    .px(px(14.0))
                    .py(px(10.0))
                    .when(idx > 0, |r| r.border_t_1().border_color(theme.border_subtle))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(10.0))
                    .child(
                        div()
                            .min_w_0()
                            .flex()
                            .items_baseline()
                            .gap(px(8.0))
                            .child(
                                mono_text(theme)
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.text)
                                    .child(item.label),
                            )
                            .child(div().text_size(px(12.0)).text_color(theme.text_muted).child(item.example)),
                    )
                    .child(
                        toggle_switch(format!("scheme-fuzzy-{id_prefix}-{idx}"), on, disabled, theme)
                            .on_click(cx.listener(move |this, _ev, _w, cx| {
                                if online && supports_dag {
                                    let next_mask = (mask ^ bit) & 0x07FF;
                                    this.controller().dispatch_ext(StudioActionExt::PatchConfig(
                                        ExtendedConfigPatch::FuzzyPinyinMask(next_mask),
                                    ));
                                    cx.notify();
                                }
                            })),
                    ),
            );
        }
        div()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(
                div()
                    .text_size(px(11.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text_muted)
                    .child(title.to_owned()),
            )
            .child(rows)
    };

    fuzzy_body = fuzzy_body.child(
        div()
            .w_full()
            .min_w_0()
            .grid()
            .grid_cols(2)
            .gap(px(14.0))
            .child(pair_list("声母模糊（6 组）", INITIAL_FUZZY_PAIRS, "init", cx))
            .child(pair_list("韵母模糊（5 组）", FINAL_FUZZY_PAIRS, "fin", cx)),
    );

    if enabled_count > 0 {
        fuzzy_body = fuzzy_body.child(
            div().w_full().flex().justify_end().child(
                button("scheme-fuzzy-clear-all", "全部关闭", ButtonVariant::Secondary, theme)
                    .h(px(28.0))
                    .when(!online || !supports_dag, |b| b.opacity(0.45))
                    .on_click(cx.listener(move |this, _ev, _w, cx| {
                        if online && supports_dag {
                            this.controller().dispatch_ext(StudioActionExt::PatchConfig(
                                ExtendedConfigPatch::FuzzyPinyinMask(0),
                            ));
                            cx.notify();
                        }
                    })),
            ),
        );
    }

    let summary_text = if enabled_count > 0 {
        format!("已开启 {enabled_count} 组 · 全拼与双拼共用")
    } else {
        "已全部关闭 · 支持 6 组声母与 5 组前后鼻音模糊匹配".to_owned()
    };
    let header_badge = if !supports_dag {
        Some(status_badge("需 V2.1 模型", BadgeTone::Neutral, false, theme).into_any_element())
    } else if enabled_count > 0 {
        Some(
            status_badge(format!("已开 {enabled_count}/11"), BadgeTone::Primary, true, theme)
                .into_any_element(),
        )
    } else {
        None
    };

    let shell_toggle = cx.entity().clone();
    let fuzzy_disclosure = disclosure_section(
        "scheme-fuzzy-disclosure",
        "模糊音设置（11 组）",
        Some(summary_text.into()),
        header_badge,
        fuzzy_expanded,
        theme,
        move |_w, cx| {
            shell_toggle.update(cx, |s, cx| s.toggle_schemes_fuzzy(cx));
        },
        fuzzy_body.into_any_element(),
    )
    .when(!supports_dag, |d| d.opacity(0.72));

    container.child(fuzzy_disclosure)
}
