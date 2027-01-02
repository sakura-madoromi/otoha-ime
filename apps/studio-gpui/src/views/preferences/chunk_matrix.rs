//! 词组展开修订矩阵（锁左刷右）与自动断句加标点上屏预留分组（1:1 对齐 `ChunkMatrixSection.vue`）。
//!
//! 包含：
//! - 词组展开修订矩阵：总开关、展开触发快捷键（含与整句轮换 `Tab` 冲突提醒）、重预测策略，
//!   主开关关闭时联动禁用并降透明度；
//! - 自动断句加标点上屏（`auto_punct_v1`）：按 `model_supports_auto_punct` 门控并展示能力胶囊、
//!   总开关、触发热键与幽灵标点预览。

use gpui::{
    Context, Div, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled,
    div, prelude::FluentBuilder, px,
};
use otoha_fluent_widgets::{
    BadgeTone, FluentTheme, IconName, SegmentOption, segmented_control_disabled, settings_card,
    settings_group, status_badge, toggle_switch,
};

use crate::data::{ExtendedConfigPatch, ExtendedConfigSummary, StudioActionExt};
use crate::shell::StudioAppShell;

/// 渲染「词组展开修订矩阵」与「自动断句加标点上屏」双设置分组。
pub(super) fn render_chunk_matrix_group(
    online: bool,
    ext: &ExtendedConfigSummary,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let grid_enabled = ext.chunk_grid_enabled;
    let trigger = ext.chunk_grid_trigger_key.clone();
    let repredict = ext.chunk_repredict_mode.clone();
    let grid_sub_disabled = !online || !grid_enabled;
    let tab_conflict =
        grid_enabled && trigger == "tab" && ext.sentence_cycle_key == "tab";

    let trigger_opts = [
        SegmentOption::new("ctrl_down", "Ctrl + Down"),
        SegmentOption::new("tab", "Tab"),
        SegmentOption::new("down", "Down"),
        SegmentOption::new("shift_tab", "Shift + Tab"),
        SegmentOption::new("off", "关闭"),
    ];
    let repredict_opts = [
        SegmentOption::new("lock_left_auto", "锁左刷右（自动重预测右侧）"),
        SegmentOption::new("explicit", "仅静态替换（不自动重预测）"),
    ];

    let shell_trigger = cx.entity().clone();
    let shell_repredict = cx.entity().clone();

    let conflict_footer = tab_conflict.then(|| {
        div()
            .text_size(px(11.5))
            .text_color(theme.warning)
            .child("当前「整句备选轮换快捷键」也设为 Tab，建议修改其中一项以免按键冲突。")
            .into_any_element()
    });

    let matrix_group = settings_group(
        "词组展开修订矩阵",
        None,
        None,
        vec![
            settings_card(
                Some(IconName::Layers),
                "启用二维词组修订矩阵",
                Some("组句态展开二维多粒度修订矩阵，方向键选择、Enter 锁左刷右重预测".into()),
                toggle_switch("pref-chunk-enabled", grid_enabled, !online, theme)
                    .on_click(cx.listener(move |this, _ev, _w, cx| {
                        if online {
                            this.controller().dispatch_ext(StudioActionExt::PatchConfig(
                                ExtendedConfigPatch::ChunkGridEnabled(!grid_enabled),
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
                Some(IconName::Keyboard),
                "展开触发快捷键",
                Some(
                    "在单行组句态按下此键展开矩阵（Esc 或 Ctrl + Up 收起回单行候选，Space 选定当前高亮词并整句上屏）"
                        .into(),
                ),
                div()
                    .flex()
                    .flex_wrap()
                    .justify_end()
                    .child(segmented_control_disabled(
                        "pref-chunk-trigger",
                        &trigger_opts,
                        &trigger,
                        grid_sub_disabled,
                        theme,
                        move |id: SharedString, _w, cx| {
                            shell_trigger.update(cx, |s, cx| {
                                s.controller().dispatch_ext(StudioActionExt::PatchConfig(
                                    ExtendedConfigPatch::ChunkGridTriggerKey(id.to_string()),
                                ));
                                cx.notify();
                            });
                        },
                    ))
                    .into_any_element(),
                conflict_footer,
                theme,
            )
            .when(!grid_enabled, |d| d.opacity(0.6))
            .into_any_element(),
            settings_card(
                Some(IconName::Lock),
                "重预测策略",
                Some("确认单元格后的约束解码方式；矩阵内仍可按 Shift + Enter 临时仅静态替换当前格".into()),
                segmented_control_disabled(
                    "pref-chunk-repredict",
                    &repredict_opts,
                    &repredict,
                    grid_sub_disabled,
                    theme,
                    move |id: SharedString, _w, cx| {
                        shell_repredict.update(cx, |s, cx| {
                            s.controller().dispatch_ext(StudioActionExt::PatchConfig(
                                ExtendedConfigPatch::ChunkRepredictMode(id.to_string()),
                            ));
                            cx.notify();
                        });
                    },
                )
                .into_any_element(),
                None,
                theme,
            )
            .when(!grid_enabled, |d| d.opacity(0.6))
            .into_any_element(),
        ],
        theme,
    );

    let auto_punct_supported = ext.model_supports_auto_punct;
    let auto_punct_enabled = ext.auto_punct_enabled;
    let auto_punct_key = ext.auto_punct_commit_key.clone();
    let auto_punct_ghost = ext.auto_punct_ghost_preview;
    let auto_punct_master_disabled = !online || !auto_punct_supported;
    let auto_punct_sub_disabled = auto_punct_master_disabled || !auto_punct_enabled;

    let auto_punct_key_opts = [
        SegmentOption::new("ctrl_enter", "Ctrl + Enter"),
        SegmentOption::new("shift_space", "Shift + Space"),
        SegmentOption::new("off", "关闭"),
    ];
    let shell_ap_key = cx.entity().clone();

    let ap_badge = if auto_punct_supported {
        status_badge("当前模型已支持", BadgeTone::Signal, true, theme)
    } else {
        status_badge("预留特性 · 待加载标点模型", BadgeTone::Neutral, true, theme)
    };
    let ap_desc = if auto_punct_supported {
        "使用当前模型内置的标点预测头在整句上屏时自动断句并补全中文标点"
    } else {
        "当前活跃模型包尚未包含 punct.safetensors 标点权重，加载具备 auto_punct_v1 能力的模型后自动解锁"
    };

    let auto_punct_group = settings_group(
        "自动断句加标点上屏",
        None,
        Some(ap_badge.into_any_element()),
        vec![
            settings_card(
                Some(IconName::Sparkles),
                "启用自动断句加标点上屏",
                Some(ap_desc.into()),
                toggle_switch(
                    "pref-auto-punct-enabled",
                    auto_punct_enabled,
                    auto_punct_master_disabled,
                    theme,
                )
                .on_click(cx.listener(move |this, _ev, _w, cx| {
                    if !auto_punct_master_disabled {
                        this.controller().dispatch_ext(StudioActionExt::PatchConfig(
                            ExtendedConfigPatch::AutoPunctEnabled(!auto_punct_enabled),
                        ));
                        cx.notify();
                    }
                }))
                .into_any_element(),
                None,
                theme,
            )
            .when(!auto_punct_supported, |d| d.opacity(0.65))
            .into_any_element(),
            settings_card(
                Some(IconName::Keyboard),
                "标点上屏触发热键",
                Some(
                    "默认使用 Ctrl + Enter 以避开 Fcitx5 全局全角切换常用的 Shift + Space；未开启时透传给当前应用"
                        .into(),
                ),
                segmented_control_disabled(
                    "pref-auto-punct-key",
                    &auto_punct_key_opts,
                    &auto_punct_key,
                    auto_punct_sub_disabled,
                    theme,
                    move |id: SharedString, _w, cx| {
                        shell_ap_key.update(cx, |s, cx| {
                            s.controller().dispatch_ext(StudioActionExt::PatchConfig(
                                ExtendedConfigPatch::AutoPunctCommitKey(id.to_string()),
                            ));
                            cx.notify();
                        });
                    },
                )
                .into_any_element(),
                None,
                theme,
            )
            .when(!auto_punct_supported || !auto_punct_enabled, |d| d.opacity(0.6))
            .into_any_element(),
            settings_card(
                Some(IconName::Info),
                "幽灵标点预览",
                Some("自动标点激活时，在候选窗内以半透明窄体样式预显待补全标点位置".into()),
                toggle_switch(
                    "pref-auto-punct-ghost",
                    auto_punct_ghost,
                    auto_punct_sub_disabled,
                    theme,
                )
                .on_click(cx.listener(move |this, _ev, _w, cx| {
                    if !auto_punct_sub_disabled {
                        this.controller().dispatch_ext(StudioActionExt::PatchConfig(
                            ExtendedConfigPatch::AutoPunctGhostPreview(!auto_punct_ghost),
                        ));
                        cx.notify();
                    }
                }))
                .into_any_element(),
                None,
                theme,
            )
            .when(!auto_punct_supported || !auto_punct_enabled, |d| d.opacity(0.6))
            .into_any_element(),
        ],
        theme,
    );

    div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(22.0))
        .child(matrix_group)
        .child(auto_punct_group)
}
