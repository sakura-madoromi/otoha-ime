//! 完整自定义双拼编辑器弹窗（`CustomKeymapModal`，1:1 对齐 `CustomKeymapModal.vue`）。
//!
//! - 使用 `modal_dialog_with_options`（`max_w(760px)` + 右上角关闭 `X`）与文件路径提示；
//! - 可编辑方案名称输入框 + 3 种零声母规则完整说明；
//! - 全部 26 字母 `A–Z` 选 `zh / ch / sh` 并实时阻断三声母重复冲突（`keymap_sibilants`）；
//! - 模板导入经 `data::import_keymap_template`（含 `jiajia` 正确零声母与 `ve -> ue` 镜像）；
//! - 满 `>= 15` 韵母即允许保存，展示全部缺失韵母警告（不截断）并在保存时自动镜像 `ve -> ue`。

use std::collections::BTreeMap;

use gpui::prelude::FluentBuilder;
use gpui::{
    AppContext, Context, Div, ElementId, Entity, FontWeight, Global, Hsla, InteractiveElement,
    IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, div, px,
};
use otoha_fluent_widgets::{
    ButtonVariant, FluentTextInput, FluentTheme, IconName, ModalOptions, SegmentOption, button,
    icon, modal_dialog_with_options, segmented_control, sunken_well,
};

use super::keymap_sibilants::{render_finals_matrix, render_sibilant_picker};
use crate::data::{
    CustomKeymapSummary, SchemeSummary, StudioActionExt, import_keymap_template, mirror_ve_to_ue,
};
use crate::shell::{StudioAppShell, lock_overlay_scroll};

pub(super) const ALL_KEYS: &[&str] = &[
    "q", "w", "e", "r", "t", "y", "u", "i", "o", "p",
    "a", "s", "d", "f", "g", "h", "j", "k", "l", ";",
    "z", "x", "c", "v", "b", "n", "m",
];

pub(super) const LETTER_KEYS: &[&str] = &[
    "a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m",
    "n", "o", "p", "q", "r", "s", "t", "u", "v", "w", "x", "y", "z",
];

pub(super) const STANDARD_FINALS: &[&str] = &[
    "a", "o", "e", "i", "u", "v",
    "ai", "ei", "ui", "ao", "ou", "iu", "ie", "ve",
    "an", "en", "in", "un",
    "ang", "eng", "ing", "ong",
    "ia", "iao", "ian", "iang", "iong",
    "ua", "uo", "uai", "uan", "uang",
];

const MIN_REQUIRED_FINALS: usize = 15;

#[derive(Default)]
pub(super) struct KeymapModalState {
    pub(super) name_input: Option<Entity<FluentTextInput>>,
    pub(super) synced_name: String,
    pub(super) synced_theme_sig: Option<(Hsla, Hsla)>,
    pub(super) active_sibilant: u8,
}

impl Global for KeymapModalState {}

/// 从内置方案键帽图谱构建完整 `CustomKeymapSummary` 模板（委托 `data::import_keymap_template`）。
pub(crate) fn import_template(scheme: &SchemeSummary) -> CustomKeymapSummary {
    import_keymap_template(scheme)
}

fn zero_mode_description(mode: &str) -> &'static str {
    match mode {
        "o_or_self_prefix" => "微软 / 搜狗 / 拼音加加：O 引导，a/e 开头兼容首字母引导",
        "fixed_o" => "智能 ABC / 紫光：统一固定 O 引导零声母",
        _ => "小鹤 / 自然码：单韵母双写，双字母直接打，三字母首字母 + 韵母键",
    }
}

/// 渲染完整自定义双拼编辑器弹窗。
pub(crate) fn render(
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

    let theme_sig = (theme.bg_panel, theme.primary);
    let name_entity = {
        let existing = cx.default_global::<KeymapModalState>().name_input.clone();
        if let Some(ent) = existing {
            ent
        } else {
            let initial_name = draft.name.clone();
            let init_theme = *theme;
            let ent = cx.new(|cx| FluentTextInput::with_value(&initial_name, "自定义双拼", init_theme, cx));
            let st = cx.default_global::<KeymapModalState>();
            st.name_input = Some(ent.clone());
            st.synced_name = initial_name;
            st.synced_theme_sig = Some(theme_sig);
            ent
        }
    };
    if cx.default_global::<KeymapModalState>().synced_theme_sig != Some(theme_sig) {
        let next_theme = *theme;
        name_entity.update(cx, |i, cx| i.set_theme(next_theme, cx));
        cx.default_global::<KeymapModalState>().synced_theme_sig = Some(theme_sig);
    }
    if cx.default_global::<KeymapModalState>().synced_name != draft.name {
        let next_name = draft.name.clone();
        name_entity.update(cx, |i, cx| i.set_text(next_name.clone(), cx));
        cx.default_global::<KeymapModalState>().synced_name = next_name;
    }
    let active_sib = cx.default_global::<KeymapModalState>().active_sibilant;

    let missing: Vec<&str> = STANDARD_FINALS
        .iter()
        .copied()
        .filter(|f| draft.finals.get(*f).is_none_or(Vec::is_empty))
        .collect();
    let configured_count = draft.finals.values().filter(|v| !v.is_empty()).count();
    let sibilant_collision = draft.zh_key.eq_ignore_ascii_case(&draft.ch_key)
        || draft.zh_key.eq_ignore_ascii_case(&draft.sh_key)
        || draft.ch_key.eq_ignore_ascii_case(&draft.sh_key);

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
        SegmentOption::new("flypy_zrm", "小鹤 / 自然码"),
        SegmentOption::new("o_or_self_prefix", "微软 / 搜狗 / 加加"),
        SegmentOption::new("fixed_o", "智能 ABC / 紫光"),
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

    let mut body = div()
        .id(ElementId::Name("km-modal-scroll".into()))
        .w_full()
        .min_w_0()
        .max_h(px(480.0))
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(
            sunken_well(theme)
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(div().text_size(px(11.5)).font_weight(FontWeight::MEDIUM).text_color(theme.text_secondary).child("从内置双拼方案导入模板"))
                .child(templates),
        )
        .child(
            div()
                .w_full()
                .min_w_0()
                .grid()
                .grid_cols(2)
                .gap(px(12.0))
                .child(
                    div().min_w_0().flex().flex_col().gap(px(6.0))
                        .child(div().text_size(px(11.5)).font_weight(FontWeight::MEDIUM).text_color(theme.text_secondary).child("方案名称"))
                        .child(name_entity.clone()),
                )
                .child(
                    div().min_w_0().flex().flex_col().gap(px(6.0))
                        .child(div().text_size(px(11.5)).font_weight(FontWeight::MEDIUM).text_color(theme.text_secondary).child("零声母规则"))
                        .child(zero_control)
                        .child(div().text_size(px(11.0)).text_color(theme.text_muted).child(zero_mode_description(&draft.zero_initial_mode))),
                ),
        )
        .child(render_sibilant_picker(&draft, active_sib, sibilant_collision, theme, cx))
        .child(render_finals_matrix(&draft, &selected_final, configured_count, missing.is_empty(), theme, cx));

    if !missing.is_empty() {
        body = body.child(
            div()
                .w_full()
                .min_w_0()
                .px(px(12.0))
                .py(px(10.0))
                .rounded(theme.radius.sm)
                .border_1()
                .border_color(theme.warning.opacity(0.4))
                .bg(theme.warning_bg)
                .flex()
                .items_start()
                .gap(px(8.0))
                .child(icon(IconName::AlertTriangle, px(15.0), theme.warning))
                .child(
                    div().flex_1().min_w_0().text_size(px(12.0)).text_color(theme.warning).child(format!(
                        "尚有 {} 个常见韵母未映射：{}",
                        missing.len(),
                        missing.join(", ")
                    )),
                ),
        );
    }

    let blocking_error = if sibilant_collision {
        Some("zh、ch、sh 三个翘舌声母必须映射到不同的按键，请修改后再保存。")
    } else if configured_count < MIN_REQUIRED_FINALS {
        Some("已配置的韵母数量过少，请至少补全 15 个常用韵母映射后再保存。")
    } else {
        None
    };
    if let Some(err) = blocking_error {
        body = body.child(
            div()
                .w_full()
                .min_w_0()
                .px(px(12.0))
                .py(px(10.0))
                .rounded(theme.radius.sm)
                .border_1()
                .border_color(theme.error.opacity(0.4))
                .bg(theme.error_bg)
                .text_size(px(12.0))
                .text_color(theme.error)
                .child(err),
        );
    }

    let can_save = online && blocking_error.is_none();
    let draft_for_save = draft.clone();
    let name_for_save = name_entity.clone();
    let footer = div()
        .flex()
        .items_center()
        .gap(px(8.0))
        .child(
            button("km-cancel", "取消", ButtonVariant::Ghost, theme)
                .on_click(cx.listener(|this, _ev, _w, cx| this.close_custom_keymap_modal(cx))),
        )
        .child(
            button("km-save", "保存并启用自定义双拼", ButtonVariant::Primary, theme)
                .when(!can_save, |b| b.opacity(0.45))
                .on_click(cx.listener(move |this, _ev, _w, cx| {
                    if !can_save {
                        return;
                    }
                    let mut final_draft = draft_for_save.clone();
                    let typed_name = name_for_save.read(cx).text().trim().to_owned();
                    final_draft.name = if typed_name.is_empty() { "自定义双拼".to_owned() } else { typed_name };
                    mirror_ve_to_ue(&mut final_draft.finals);
                    this.controller().dispatch_ext(StudioActionExt::SaveFullCustomKeymap(final_draft));
                    this.close_custom_keymap_modal(cx);
                })),
        )
        .into_any_element();

    let entity = cx.entity().clone();
    lock_overlay_scroll(modal_dialog_with_options(
        "otoha-custom-keymap-modal",
        "编辑自定义双拼键位表",
        Some("保存位置：~/.config/otoha/custom_double_pinyin.json · 保存时自动镜像 ve 与 ue".into()),
        body.into_any_element(),
        Some(footer),
        ModalOptions::default().with_max_w(px(760.0)).with_close_button(true),
        theme,
        move |_w, cx| {
            entity.update(cx, |s, cx| s.close_custom_keymap_modal(cx));
        },
    ))
}
