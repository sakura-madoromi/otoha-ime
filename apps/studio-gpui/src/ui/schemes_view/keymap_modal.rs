//! 完整自定义双拼编辑器弹窗（`CustomKeymapModal`）。
//!
//! 对齐旧版 `CustomKeymapModal.vue` 核心能力：
//! - 一键导入内置双拼方案模板（小鹤 / 自然码 / 微软 / 搜狗 / 智能ABC / 紫光 / 加加）；
//! - 零声母规则切换与 `sh` / `ch` / `zh` 独立声母键编辑；
//! - 全部 27 物理键位与 32 标准韵母映射可视化点选编辑 + 缺失韵母实时校验。

use std::collections::BTreeMap;

use gpui::{
    Context, Div, ElementId, FontWeight, InteractiveElement, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, div, px,
};
use otoha_fluent::{
    BadgeTone, ButtonVariant, FluentTheme, SegmentOption, button, modal_dialog, mono_text,
    segmented_control, status_badge, sunken_well,
};

use crate::state::{CustomKeymapSummary, SchemeSummary, StudioActionExt};
use crate::ui::StudioAppShell;

const ALL_KEYS: &[&str] = &[
    "q", "w", "e", "r", "t", "y", "u", "i", "o", "p",
    "a", "s", "d", "f", "g", "h", "j", "k", "l", ";",
    "z", "x", "c", "v", "b", "n", "m",
];

const STANDARD_FINALS: &[&str] = &[
    "a", "o", "e", "i", "u", "v",
    "ai", "ei", "ui", "ao", "ou", "iu", "ie", "ve",
    "an", "en", "in", "un",
    "ang", "eng", "ing", "ong",
    "ia", "iao", "ian", "iang", "iong",
    "ua", "uo", "uai", "uan", "uang",
];

fn normalize_final(raw: &str) -> String {
    raw.trim().to_lowercase().replace("üe", "ve").replace('ü', "v")
}

/// 从内置方案键帽图谱构建完整 `CustomKeymapSummary` 模板。
pub(in crate::ui) fn import_template(scheme: &SchemeSummary) -> CustomKeymapSummary {
    let mut finals: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let (mut sh_key, mut ch_key, mut zh_key) = ("u".to_owned(), "i".to_owned(), "v".to_owned());
    for cap in &scheme.keymap {
        match cap.initial.as_str() {
            "sh" => sh_key = cap.key.to_lowercase(),
            "ch" => ch_key = cap.key.to_lowercase(),
            "zh" => zh_key = cap.key.to_lowercase(),
            _ => {}
        }
        for fin in &cap.finals {
            let norm = normalize_final(fin);
            if !norm.is_empty() {
                let entry = finals.entry(norm).or_default();
                let key = cap.key.to_lowercase();
                if !entry.contains(&key) {
                    entry.push(key);
                }
            }
        }
    }
    let zero_mode = if scheme.id == "mspy" || scheme.id == "sogou" {
        "o_or_self_prefix"
    } else if scheme.id == "abc" || scheme.id == "ziguang" {
        "fixed_o"
    } else {
        "flypy_zrm"
    };
    CustomKeymapSummary {
        id: "custom".to_owned(),
        name: "自定义双拼".to_owned(),
        description: format!("基于 {} 自定义的键位映射", scheme.name),
        zero_initial_mode: zero_mode.to_owned(),
        sh_key,
        ch_key,
        zh_key,
        finals,
    }
}

/// 渲染完整自定义双拼编辑器弹窗。
pub(in crate::ui) fn render(
    shell: &StudioAppShell,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let (online, schemes, draft_opt, selected_final) = shell.controller().with_state(|s| {
        (
            s.snapshot.runtime_online,
            s.snapshot.schemes.clone(),
            shell.custom_keymap_draft().cloned().or_else(|| s.snapshot.custom_keymap.clone()),
            shell.selected_keymap_final().to_owned(),
        )
    });
    let draft = draft_opt.unwrap_or_else(|| CustomKeymapSummary {
        id: "custom".to_owned(),
        name: "自定义双拼".to_owned(),
        description: "用户自定义双拼键位映射".to_owned(),
        zero_initial_mode: "flypy_zrm".to_owned(),
        sh_key: "u".to_owned(),
        ch_key: "i".to_owned(),
        zh_key: "v".to_owned(),
        finals: BTreeMap::new(),
    });

    let missing: Vec<&str> = STANDARD_FINALS
        .iter()
        .copied()
        .filter(|f| draft.finals.get(*f).is_none_or(|v| v.is_empty()))
        .collect();

    // 模板快捷导入按钮组
    let mut templates = div().w_full().min_w_0().flex().flex_wrap().gap(px(6.0));
    for s in schemes.iter().filter(|s| s.kind != "full_pinyin" && s.id != "custom") {
        let imported = import_template(s);
        templates = templates.child(
            button(format!("km-tpl-{}", s.id), s.name.clone(), ButtonVariant::Secondary, theme)
                .h(px(26.0))
                .px(px(8.0))
                .text_size(px(11.5))
                .on_click(cx.listener(move |this, _ev, _w, cx| {
                    this.set_custom_keymap_draft(imported.clone(), cx);
                })),
        );
    }

    let zero_opts = [
        SegmentOption::new("flypy_zrm", "小鹤/自然码"),
        SegmentOption::new("o_or_self_prefix", "O或首字母"),
        SegmentOption::new("fixed_o", "固定 O"),
    ];
    let shell_zero = cx.entity().clone();
    let zero_control = segmented_control(
        "km-zero-mode",
        &zero_opts,
        &draft.zero_initial_mode,
        theme,
        move |id: SharedString, _w, cx| {
            shell_zero.update(cx, |s, cx| {
                s.mutate_custom_keymap_draft(|d| d.zero_initial_mode = id.to_string(), cx);
            });
        },
    );

    // sh / ch / zh 三声母快捷行
    let mut sibilants = div().w_full().min_w_0().flex().flex_wrap().items_center().gap(px(12.0));
    for (label, cur_key, kind) in [
        ("sh", draft.sh_key.clone(), 0u8),
        ("ch", draft.ch_key.clone(), 1u8),
        ("zh", draft.zh_key.clone(), 2u8),
    ] {
        let cur_disp = cur_key.to_ascii_uppercase();
        sibilants = sibilants.child(
            div().flex().items_center().gap(px(6.0))
                .child(mono_text(theme).text_size(px(12.0)).font_weight(FontWeight::SEMIBOLD).text_color(theme.text_secondary).child(format!("{label}:")))
                .child(status_badge(cur_disp, BadgeTone::Primary, false, theme))
                .child(
                    div().flex().flex_wrap().gap(px(3.0)).children(
                        ["u", "i", "v", "a", "e", "o"].into_iter().map(|k| {
                            let active = cur_key == k;
                            div()
                                .id(ElementId::Name(format!("km-sib-{label}-{k}").into()))
                                .size(px(22.0))
                                .rounded(theme.radius.xs)
                                .border_1()
                                .border_color(if active { theme.primary } else { theme.border })
                                .bg(if active { theme.primary_bg } else { theme.bg_panel })
                                .flex().items_center().justify_center()
                                .cursor_pointer()
                                .text_size(px(10.5))
                                .text_color(if active { theme.primary } else { theme.text_secondary })
                                .on_click(cx.listener(move |this, _ev, _w, cx| {
                                    this.mutate_custom_keymap_draft(|d| match kind {
                                        0 => d.sh_key = k.to_owned(),
                                        1 => d.ch_key = k.to_owned(),
                                        _ => d.zh_key = k.to_owned(),
                                    }, cx);
                                }))
                                .child(k.to_ascii_uppercase())
                        }),
                    ),
                ),
        );
    }

    // 32 韵母芯片选择器
    let mut final_chips = div().w_full().min_w_0().flex().flex_wrap().gap(px(5.0));
    for &fin in STANDARD_FINALS {
        let keys_text = draft.finals.get(fin).map(|v| v.join("/").to_ascii_uppercase()).unwrap_or_default();
        let is_missing = keys_text.is_empty();
        let is_sel = fin == selected_final;
        let fin_owned = fin.to_owned();
        final_chips = final_chips.child(
            div()
                .id(ElementId::Name(format!("km-fin-{fin}").into()))
                .h(px(26.0))
                .px(px(7.0))
                .rounded(theme.radius.xs)
                .border_1()
                .border_color(if is_sel { theme.primary } else if is_missing { theme.warning } else { theme.border })
                .bg(if is_sel { theme.primary_bg } else if is_missing { theme.warning_bg } else { theme.bg_panel })
                .flex().items_center().gap(px(4.0))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _ev, _w, cx| {
                    this.set_selected_keymap_final(fin_owned.clone(), cx);
                }))
                .child(mono_text(theme).text_size(px(11.0)).font_weight(FontWeight::MEDIUM).text_color(theme.text).child(fin))
                .child(mono_text(theme).text_size(px(10.0)).text_color(if is_missing { theme.warning } else { theme.primary }).child(if is_missing { "?".to_owned() } else { keys_text })),
        );
    }

    // 27 物理键位分配面板（为当前选中韵母勾选映射键）
    let active_keys = draft.finals.get(&selected_final).cloned().unwrap_or_default();
    let mut key_picker = div().w_full().min_w_0().flex().flex_wrap().gap(px(4.0));
    for &k in ALL_KEYS {
        let mapped = active_keys.iter().any(|x| x == k);
        let fin_target = selected_final.clone();
        let key_str = k.to_owned();
        key_picker = key_picker.child(
            mono_text(theme)
                .id(ElementId::Name(format!("km-key-{k}").into()))
                .w(px(28.0))
                .h(px(26.0))
                .rounded(theme.radius.xs)
                .border_1()
                .border_color(if mapped { theme.primary } else { theme.border })
                .bg(if mapped { theme.primary } else { theme.bg_panel })
                .text_size(px(11.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(if mapped { theme.text_on_color } else { theme.text })
                .flex().items_center().justify_center()
                .cursor_pointer()
                .on_click(cx.listener(move |this, _ev, _w, cx| {
                    this.mutate_custom_keymap_draft(|d| {
                        let list = d.finals.entry(fin_target.clone()).or_default();
                        if let Some(pos) = list.iter().position(|x| x == &key_str) {
                            list.remove(pos);
                        } else {
                            list.push(key_str.clone());
                        }
                    }, cx);
                }))
                .child(k.to_ascii_uppercase()),
        );
    }

    let validation_badge = if missing.is_empty() {
        status_badge("32 标准韵母已完整映射", BadgeTone::Signal, true, theme)
    } else {
        status_badge(format!("缺失 {} 个韵母：{}", missing.len(), missing.iter().take(4).copied().collect::<Vec<_>>().join("/")), BadgeTone::Warning, true, theme)
    };

    let body = div()
        .id(ElementId::Name("km-modal-scroll".into()))
        .w_full().min_w_0().max_h(px(420.0)).overflow_y_scroll()
        .flex().flex_col().gap(px(12.0))
        .child(sunken_well(theme).flex().flex_col().gap(px(6.0))
            .child(div().text_size(px(11.5)).font_weight(FontWeight::MEDIUM).text_color(theme.text_secondary).child("从内置双拼方案导入模板"))
            .child(templates))
        .child(div().w_full().min_w_0().flex().flex_wrap().items_center().justify_between().gap(px(8.0))
            .child(div().text_size(px(12.0)).text_color(theme.text_secondary).child("零声母规则"))
            .child(zero_control))
        .child(sunken_well(theme).flex().flex_col().gap(px(6.0))
            .child(div().text_size(px(11.5)).font_weight(FontWeight::MEDIUM).text_color(theme.text_secondary).child("sh / ch / zh 独立声母键"))
            .child(sibilants))
        .child(sunken_well(theme).flex().flex_col().gap(px(8.0))
            .child(div().w_full().min_w_0().flex().flex_wrap().items_center().justify_between().gap(px(6.0))
                .child(div().text_size(px(11.5)).font_weight(FontWeight::MEDIUM).text_color(theme.text_secondary).child(format!("点选韵母分配按键（当前：{selected_final}）")))
                .child(validation_badge))
            .child(final_chips)
            .child(key_picker))
        .into_any_element();

    let can_save = online && missing.is_empty();
    let draft_for_save = draft.clone();
    let footer = div().flex().items_center().gap(px(8.0))
        .child(button("km-cancel", "取消", ButtonVariant::Ghost, theme).on_click(cx.listener(|this, _ev, _w, cx| this.close_custom_keymap_modal(cx))))
        .child(button("km-save", "保存并启用自定义双拼", ButtonVariant::Primary, theme)
            .on_click(cx.listener(move |this, _ev, _w, cx| {
                if can_save {
                    this.controller().dispatch_ext(StudioActionExt::SaveFullCustomKeymap(draft_for_save.clone()));
                    this.close_custom_keymap_modal(cx);
                }
            })))
        .into_any_element();

    let entity = cx.entity().clone();
    modal_dialog(
        "otoha-custom-keymap-modal",
        "自定义双拼键位编辑器",
        Some("支持 27 物理键位与 32 项标准韵母映射编辑，保存后实时生效".into()),
        body,
        Some(footer),
        theme,
        move |_w, cx| {
            entity.update(cx, |s, cx| s.close_custom_keymap_modal(cx));
        },
    )
}
