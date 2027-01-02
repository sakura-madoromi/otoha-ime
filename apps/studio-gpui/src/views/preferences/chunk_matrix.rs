//! 二维多粒度词组修订矩阵设置分组（`ChunkMatrixSection`）。

use gpui::{
    Context, Div, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled,
    div,
};
use otoha_fluent_widgets::{
    FluentTheme, IconName, SegmentOption, segmented_control, settings_card, settings_group,
    slider_row, toggle_switch,
};

use crate::data::{ExtendedConfigPatch, ExtendedConfigSummary, StudioActionExt};
use crate::shell::StudioAppShell;

/// 渲染二维词组修订矩阵设置分组。
pub(super) fn render_chunk_matrix_group(
    online: bool,
    ext: &ExtendedConfigSummary,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let enabled = ext.chunk_grid_enabled;
    let trigger = ext.chunk_grid_trigger_key.clone();
    let repredict = ext.chunk_repredict_mode.clone();
    let threshold_x100 = (ext.chunk_low_margin_threshold * 100.0).round() as u16;

    let trigger_opts = [
        SegmentOption::new("ctrl_down", "Ctrl+↓"),
        SegmentOption::new("tab", "Tab"),
        SegmentOption::new("down", "↓"),
        SegmentOption::new("shift_tab", "Shift+Tab"),
        SegmentOption::new("off", "关闭"),
    ];
    let repredict_opts = [
        SegmentOption::new("lock_left_auto", "锁左自动重推"),
        SegmentOption::new("explicit", "仅手动确认"),
    ];

    let shell_trigger = cx.entity().clone();
    let shell_repredict = cx.entity().clone();
    let shell_dec = cx.entity().clone();
    let shell_inc = cx.entity().clone();

    let ratio = (f32::from(threshold_x100) / 500.0).clamp(0.0, 1.0);

    settings_group(
        "二维词组修订矩阵",
        Some("长句打错局部词组时，无需退格整句重写即可按词块快速替换与重预测".into()),
        None,
        vec![
            settings_card(
                Some(IconName::Layers),
                "启用二维词组修订矩阵",
                Some("将长句切分为多粒度词块并允许键盘定位替换".into()),
                toggle_switch("pref-chunk-enabled", enabled, !online, theme)
                    .on_click(cx.listener(move |this, _ev, _w, cx| {
                        if online {
                            this.controller().dispatch_ext(StudioActionExt::PatchConfig(
                                ExtendedConfigPatch::ChunkGridEnabled(!enabled),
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
                "矩阵唤出热键",
                Some("选择进入词组修订网格的快捷键".into()),
                div()
                    .flex()
                    .flex_wrap()
                    .justify_end()
                    .child(segmented_control(
                        "pref-chunk-trigger",
                        &trigger_opts,
                        &trigger,
                        theme,
                        move |id: SharedString, _w, cx| {
                            if !online {
                                return;
                            }
                            shell_trigger.update(cx, |s, cx| {
                                s.controller().dispatch_ext(StudioActionExt::PatchConfig(
                                    ExtendedConfigPatch::ChunkGridTriggerKey(id.to_string()),
                                ));
                                cx.notify();
                            });
                        },
                    ))
                    .into_any_element(),
                None,
                theme,
            )
            .into_any_element(),
            settings_card(
                Some(IconName::GitBranch),
                "修订确认后重预测策略",
                Some("锁定左侧已改词块并自动重算右侧候选，或仅保留显式选择".into()),
                segmented_control(
                    "pref-chunk-repredict",
                    &repredict_opts,
                    &repredict,
                    theme,
                    move |id: SharedString, _w, cx| {
                        if !online {
                            return;
                        }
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
            .into_any_element(),
            settings_card(
                Some(IconName::Sliders),
                "低置信度高亮阈值",
                Some("候选分差低于该值时主动提示可修订词块（0.00–5.00）".into()),
                slider_row(
                    "pref-chunk-margin",
                    format!("{:.2}", f32::from(threshold_x100) / 100.0),
                    ratio,
                    online && threshold_x100 >= 5,
                    online && threshold_x100 < 500,
                    theme,
                    move |_w, cx| {
                        shell_dec.update(cx, |s, cx| {
                            s.controller().dispatch_ext(StudioActionExt::PatchConfig(
                                ExtendedConfigPatch::ChunkLowMarginThresholdX100(
                                    threshold_x100.saturating_sub(5),
                                ),
                            ));
                            cx.notify();
                        });
                    },
                    move |_w, cx| {
                        shell_inc.update(cx, |s, cx| {
                            s.controller().dispatch_ext(StudioActionExt::PatchConfig(
                                ExtendedConfigPatch::ChunkLowMarginThresholdX100(
                                    (threshold_x100 + 5).min(500),
                                ),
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
