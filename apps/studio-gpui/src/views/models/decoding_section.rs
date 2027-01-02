//! 推理引擎 6 项高级解码超参折叠区。

use gpui::{Context, Div, FontWeight, IntoElement, ParentElement, StatefulInteractiveElement, Styled, div, px};
use otoha_fluent_widgets::{
    FluentTheme, IconName, disclosure_section, settings_card, slider_row, status_badge,
    BadgeTone, toggle_switch,
};

use super::ModelsViewState;
use crate::data::{ExtendedConfigPatch, StudioAction, StudioActionExt, StudioConfigSummary};
use crate::shell::StudioAppShell;

pub(super) fn render_decoding_section(
    online: bool,
    cfg: &StudioConfigSummary,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let expanded = cx.default_global::<ModelsViewState>().decoding_expanded;
    let ext = &cfg.extended;

    let beam = cfg.beam_width;
    let prune_x100 = (ext.beam_prune_gap * 100.0).round().clamp(0.0, 1200.0) as u16;
    let prune_auto = ext.beam_prune_gap_auto;
    let max_seg = ext.max_segmentation_paths;
    let margin_x100 = (ext.second_sentence_margin * 100.0).round().clamp(0.0, 300.0) as u16;
    let margin_auto = ext.second_sentence_margin_auto;
    let max_words = ext.max_word_candidates;

    let sh_dec = cx.entity().clone();
    let sh_inc = cx.entity().clone();
    let sh_p_dec = cx.entity().clone();
    let sh_p_inc = cx.entity().clone();
    let sh_s_dec = cx.entity().clone();
    let sh_s_inc = cx.entity().clone();
    let sh_m_dec = cx.entity().clone();
    let sh_m_inc = cx.entity().clone();
    let sh_w_dec = cx.entity().clone();
    let sh_w_inc = cx.entity().clone();

    let rows = div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(settings_card(
            Some(IconName::GitBranch),
            "束搜索宽度 (beam_width)",
            Some(format!("当前生效 {} · 模型推荐 {}", ext.effective_beam_width, ext.model_recommended_beam_width).into()),
            slider_row(
                "dec-beam",
                format!("{beam}"),
                (f32::from(beam) - 2.0) / 6.0,
                online && beam > 2,
                online && beam < 8,
                theme,
                move |_w, cx| {
                    sh_dec.update(cx, |s, cx| {
                        s.controller().dispatch(StudioAction::SetBeamWidth(beam.saturating_sub(1)));
                        cx.notify();
                    });
                },
                move |_w, cx| {
                    sh_inc.update(cx, |s, cx| {
                        s.controller().dispatch(StudioAction::SetBeamWidth(beam.saturating_add(1)));
                        cx.notify();
                    });
                },
            )
            .into_any_element(),
            None,
            theme,
        ))
        .child(settings_card(
            Some(IconName::Sliders),
            "自适应剪枝阈值 (beam_prune_gap)",
            Some(format!("当前生效 {:.2} nats（0 关闭）", ext.effective_beam_prune_gap).into()),
            slider_row(
                "dec-prune",
                format!("{:.2}", ext.beam_prune_gap),
                f32::from(prune_x100) / 1200.0,
                online && prune_x100 >= 25,
                online && prune_x100 <= 1175,
                theme,
                move |_w, cx| {
                    sh_p_dec.update(cx, |s, cx| {
                        s.controller().dispatch(StudioAction::Ext(Box::new(
                            StudioActionExt::PatchConfig(ExtendedConfigPatch::BeamPruneGapX100(prune_x100.saturating_sub(25))),
                        )));
                        cx.notify();
                    });
                },
                move |_w, cx| {
                    sh_p_inc.update(cx, |s, cx| {
                        s.controller().dispatch(StudioAction::Ext(Box::new(
                            StudioActionExt::PatchConfig(ExtendedConfigPatch::BeamPruneGapX100(prune_x100.saturating_add(25).min(1200))),
                        )));
                        cx.notify();
                    });
                },
            )
            .into_any_element(),
            None,
            theme,
        ))
        .child(settings_card(
            Some(IconName::Sparkles),
            "剪枝阈值跟随模型推荐",
            Some("开启后自动采用模型清单声明的最佳剪枝值".into()),
            toggle_switch("dec-prune-auto", prune_auto, !online, theme)
                .on_click(cx.listener(move |this, _ev, _w, cx| {
                    if online {
                        this.controller().dispatch(StudioAction::Ext(Box::new(
                            StudioActionExt::PatchConfig(ExtendedConfigPatch::BeamPruneGapAuto(!prune_auto)),
                        )));
                        cx.notify();
                    }
                }))
                .into_any_element(),
            None,
            theme,
        ))
        .child(settings_card(
            Some(IconName::Layers),
            "最大切分路径数 (max_segmentation_paths)",
            Some("多路径并行切分上限（1..=4）".into()),
            slider_row(
                "dec-seg",
                format!("{max_seg}"),
                (f32::from(max_seg) - 1.0) / 3.0,
                online && max_seg > 1,
                online && max_seg < 4,
                theme,
                move |_w, cx| {
                    sh_s_dec.update(cx, |s, cx| {
                        s.controller().dispatch(StudioAction::Ext(Box::new(
                            StudioActionExt::PatchConfig(ExtendedConfigPatch::MaxSegmentationPaths(max_seg.saturating_sub(1))),
                        )));
                        cx.notify();
                    });
                },
                move |_w, cx| {
                    sh_s_inc.update(cx, |s, cx| {
                        s.controller().dispatch(StudioAction::Ext(Box::new(
                            StudioActionExt::PatchConfig(ExtendedConfigPatch::MaxSegmentationPaths(max_seg.saturating_add(1))),
                        )));
                        cx.notify();
                    });
                },
            )
            .into_any_element(),
            None,
            theme,
        ))
        .child(settings_card(
            Some(IconName::ArrowLeftRight),
            "第二整句分差上限 (second_sentence_margin)",
            Some(format!("当前生效 {:.2} · {}", ext.effective_second_sentence_margin, if margin_auto { "跟随推荐" } else { "手动覆盖" }).into()),
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(slider_row(
                    "dec-margin",
                    format!("{:.2}", ext.second_sentence_margin),
                    f32::from(margin_x100) / 300.0,
                    online && margin_x100 >= 10,
                    online && margin_x100 <= 290,
                    theme,
                    move |_w, cx| {
                        sh_m_dec.update(cx, |s, cx| {
                            s.controller().dispatch(StudioAction::Ext(Box::new(
                                StudioActionExt::PatchConfig(ExtendedConfigPatch::SecondSentenceMarginX100(margin_x100.saturating_sub(10))),
                            )));
                            cx.notify();
                        });
                    },
                    move |_w, cx| {
                        sh_m_inc.update(cx, |s, cx| {
                            s.controller().dispatch(StudioAction::Ext(Box::new(
                                StudioActionExt::PatchConfig(ExtendedConfigPatch::SecondSentenceMarginX100(margin_x100.saturating_add(10).min(300))),
                            )));
                            cx.notify();
                        });
                    },
                ))
                .child(toggle_switch("dec-margin-auto", margin_auto, !online, theme).on_click(
                    cx.listener(move |this, _ev, _w, cx| {
                        if online {
                            this.controller().dispatch(StudioAction::Ext(Box::new(
                                StudioActionExt::PatchConfig(ExtendedConfigPatch::SecondSentenceMarginAuto(!margin_auto)),
                            )));
                            cx.notify();
                        }
                    }),
                ))
                .into_any_element(),
            None,
            theme,
        ))
        .child(settings_card(
            Some(IconName::Hash),
            "最大词候选数 (max_word_candidates)",
            Some("整句候选后附带的补充词候选上限（0..=8）".into()),
            slider_row(
                "dec-words",
                format!("{max_words}"),
                f32::from(max_words) / 8.0,
                online && max_words > 0,
                online && max_words < 8,
                theme,
                move |_w, cx| {
                    sh_w_dec.update(cx, |s, cx| {
                        s.controller().dispatch(StudioAction::Ext(Box::new(
                            StudioActionExt::PatchConfig(ExtendedConfigPatch::MaxWordCandidates(max_words.saturating_sub(1))),
                        )));
                        cx.notify();
                    });
                },
                move |_w, cx| {
                    sh_w_inc.update(cx, |s, cx| {
                        s.controller().dispatch(StudioAction::Ext(Box::new(
                            StudioActionExt::PatchConfig(ExtendedConfigPatch::MaxWordCandidates(max_words.saturating_add(1))),
                        )));
                        cx.notify();
                    });
                },
            )
            .into_any_element(),
            None,
            theme,
        ));

    div()
        .w_full()
        .min_w_0()
        .child(disclosure_section(
            "models-decoding-fold",
            "高级解码超参数",
            Some("微调束宽、剪枝阈值、切分路径与词候选数量".into()),
            Some(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        div()
                            .font_family(theme.font_mono)
                            .text_size(px(11.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.text_muted)
                            .child(format!("beam={beam}")),
                    )
                    .child(status_badge("6 项参数", BadgeTone::Neutral, false, theme))
                    .into_any_element(),
            ),
            expanded,
            theme,
            |_w, cx| {
                let st = cx.default_global::<ModelsViewState>();
                st.decoding_expanded = !st.decoding_expanded;
            },
            rows.into_any_element(),
        ))
}
