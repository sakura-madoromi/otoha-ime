//! 常用输入手感设置分组（标点一键顶屏 + 8 标点芯片、双拼预编辑、整句轮换键）。

use gpui::{
    Context, Div, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div, px,
};
use otoha_fluent_widgets::{
    FluentTheme, IconName, SegmentOption, mono_text, segmented_control, settings_card,
    settings_group, toggle_switch,
};

use crate::data::{
    DEFAULT_PUNCT_AUTO_COMMIT_KEYS, ExtendedConfigPatch, ExtendedConfigSummary, StudioActionExt,
};
use crate::shell::StudioAppShell;

/// 渲染常用输入手感分组。
pub(super) fn render_typing_group(
    online: bool,
    ext: &ExtendedConfigSummary,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let punct_on = ext.punct_auto_commit;
    let punct_keys = ext.punct_auto_commit_keys.clone();
    let preedit_mode = ext.double_pinyin_preedit_mode.clone();
    let cycle_key = ext.sentence_cycle_key.clone();

    let mut key_chips = div().w_full().min_w_0().flex().flex_wrap().gap(px(6.0));
    for (idx, &k) in DEFAULT_PUNCT_AUTO_COMMIT_KEYS.iter().enumerate() {
        let active = punct_keys.iter().any(|item| item == k);
        let keys_next = punct_keys.clone();
        let chip_key = k.to_owned();
        let hover_border = theme.border_strong;
        let label = match k {
            "," => ", ，",
            "." => ". 。",
            ";" => "; ；",
            ":" => ": ：",
            "!" => "! ！",
            "?" => "? ？",
            "\\" => "\\ 、",
            "^" => "^ ……",
            other => other,
        };
        key_chips = key_chips.child(
            mono_text(theme)
                .id(format!("pref-punct-chip-{idx}"))
                .h(px(26.0))
                .px(px(10.0))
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
                    if !online || !punct_on {
                        return;
                    }
                    let mut next = keys_next.clone();
                    if let Some(pos) = next.iter().position(|item| item == &chip_key) {
                        next.remove(pos);
                    } else {
                        next.push(chip_key.clone());
                    }
                    this.controller()
                        .dispatch_ext(StudioActionExt::PatchConfig(ExtendedConfigPatch::PunctAutoCommitKeys(next)));
                    cx.notify();
                }))
                .child(label),
        );
    }

    let preedit_opts = [
        SegmentOption::new("expanded", "展开全拼"),
        SegmentOption::new("compact", "紧凑双拼"),
    ];
    let cycle_opts = [
        SegmentOption::new("tab", "Tab"),
        SegmentOption::new("grave", "` 反引号"),
        SegmentOption::new("off", "关闭"),
    ];
    let shell_preedit = cx.entity().clone();
    let shell_cycle = cx.entity().clone();

    settings_group(
        "常用输入手感",
        Some("控制高频标点一键顶屏、双拼预编辑展示风格与整句轮换键位".into()),
        None,
        vec![
            settings_card(
                Some(IconName::Zap),
                "标点一键顶屏",
                Some("输入以下标点时自动提交当前首选候选并附加标点".into()),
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
                Some(
                    div()
                        .w_full()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(theme.text_muted)
                                .child("启用一键顶屏的标点（点击切换）："),
                        )
                        .child(key_chips)
                        .into_any_element(),
                ),
                theme,
            )
            .into_any_element(),
            settings_card(
                Some(IconName::Keyboard),
                "双拼顶部预编辑风格",
                Some("展开显示转换后的全拼，或保留紧凑原始双拼编码".into()),
                segmented_control(
                    "pref-dp-preedit",
                    &preedit_opts,
                    &preedit_mode,
                    theme,
                    move |id: SharedString, _w, cx| {
                        if !online {
                            return;
                        }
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
            settings_card(
                Some(IconName::RefreshCw),
                "整句轮换键",
                Some("在多个高置信整句候选之间快速循环切换".into()),
                segmented_control(
                    "pref-sentence-cycle",
                    &cycle_opts,
                    &cycle_key,
                    theme,
                    move |id: SharedString, _w, cx| {
                        if !online {
                            return;
                        }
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
        ],
        theme,
    )
}
