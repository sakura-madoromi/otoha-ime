//! 推理引擎 7 项高级解码超参折叠区（对齐 `ModelsView.vue` 与无嵌套卡片规范）。
//!
//! 完整覆盖 `beam_width`（`0..=8`，`0` 显示 `自动(N)`）、`tab_beam_width`（`0..=16`，`0` 显示 `关闭`）、
//! `beam_prune_gap`（`0..=10` 步进 `0.5`）、`max_segmentation_paths`（V2.1 DAG 门控）、
//! `second_sentence_margin`（`0..=3` 步进 `0.05`）、`max_word_candidates`（`0..=8`）与 `partial_completion_enabled`。

use gpui::{
    AnyElement, Context, Div, FontWeight, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, px,
};
use otoha_fluent_widgets::{
    BadgeTone, CardTone, FluentTheme, IconName, disclosure_section_toned, slider_row, status_badge,
    toggle_switch,
};

use super::ModelsViewState;
use crate::data::{ExtendedConfigPatch, StudioAction, StudioActionExt, StudioConfigSummary};
use crate::shell::StudioAppShell;

pub(super) fn render_decoding_section(
    online: bool,
    supports_dag: bool,
    cfg: &StudioConfigSummary,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let expanded = cx.default_global::<ModelsViewState>().decoding_expanded;
    let ext = &cfg.extended;

    let beam = cfg.beam_width.min(8);
    let rec_beam = if ext.model_recommended_beam_width > 0 { ext.model_recommended_beam_width } else { 5 };
    let eff_beam = if ext.effective_beam_width > 0 { ext.effective_beam_width } else { rec_beam };
    let beam_label = if beam == 0 { format!("自动({eff_beam})") } else { beam.to_string() };
    let tab_beam = ext.tab_beam_width.min(16);
    let tab_beam_label = if tab_beam == 0 { "关闭".to_owned() } else { tab_beam.to_string() };

    let prune_x100 = (ext.effective_beam_prune_gap.clamp(0.0, 10.0) * 100.0).round() as u16;
    let prune_label = if prune_x100 == 0 { "关闭".to_owned() } else { format!("{:.1}", f32::from(prune_x100) / 100.0) };
    let max_seg = ext.max_segmentation_paths.clamp(1, 4);
    let margin_x100 = (ext.effective_second_sentence_margin.clamp(0.0, 3.0) * 100.0).round() as u16;
    let margin_label = format!("{:.2}", f32::from(margin_x100) / 100.0);
    let max_words = ext.max_word_candidates.min(8);
    let partial_enabled = cfg.partial_completion_enabled;

    let (sh_b_dec, sh_b_inc) = (cx.entity().clone(), cx.entity().clone());
    let (sh_tb_dec, sh_tb_inc) = (cx.entity().clone(), cx.entity().clone());
    let (sh_p_dec, sh_p_inc) = (cx.entity().clone(), cx.entity().clone());
    let (sh_s_dec, sh_s_inc) = (cx.entity().clone(), cx.entity().clone());
    let (sh_m_dec, sh_m_inc) = (cx.entity().clone(), cx.entity().clone());
    let (sh_w_dec, sh_w_inc) = (cx.entity().clone(), cx.entity().clone());

    let row_beam = param_row(
        false, false,
        title_text("束搜索宽度", theme),
        format!("0 为跟随模型推荐（当前推荐 {rec_beam}）"),
        slider_row(
            "dec-beam", beam_label, f32::from(beam) / 8.0, online && beam > 0, online && beam < 8, theme,
            move |_w, cx| sh_b_dec.update(cx, |s, cx| { s.controller().dispatch(StudioAction::SetBeamWidth(beam.saturating_sub(1))); cx.notify(); }),
            move |_w, cx| sh_b_inc.update(cx, |s, cx| { s.controller().dispatch(StudioAction::SetBeamWidth(beam.saturating_add(1).min(8))); cx.notify(); }),
        ).into_any_element(),
        theme,
    );

    let row_tab_beam = param_row(
        true, false,
        title_text("Tab 轮换深搜束宽", theme),
        "首次按 Tab 轮换整句时临时扩大束宽并放宽剪枝（0 为关闭，默认 10）".to_owned(),
        slider_row(
            "dec-tab-beam", tab_beam_label, f32::from(tab_beam) / 16.0, online && tab_beam > 0, online && tab_beam < 16, theme,
            move |_w, cx| sh_tb_dec.update(cx, |s, cx| {
                s.controller().dispatch_ext(StudioActionExt::PatchConfig(ExtendedConfigPatch::TabBeamWidth(tab_beam.saturating_sub(1))));
                cx.notify();
            }),
            move |_w, cx| sh_tb_inc.update(cx, |s, cx| {
                s.controller().dispatch_ext(StudioActionExt::PatchConfig(ExtendedConfigPatch::TabBeamWidth(tab_beam.saturating_add(1).min(16))));
                cx.notify();
            }),
        ).into_any_element(),
        theme,
    );

    let mut prune_title = div().flex().items_center().gap(px(8.0)).child(title_text("自适应剪枝阈值", theme));
    if !ext.beam_prune_gap_auto {
        prune_title = prune_title.child(restore_link("dec-prune-restore", online, theme, cx.listener(move |this, _ev, _w, cx| {
            if online {
                this.controller().dispatch_ext(StudioActionExt::PatchConfig(ExtendedConfigPatch::BeamPruneGapAuto(true)));
                cx.notify();
            }
        })));
    }
    let row_prune = param_row(
        true, false, prune_title,
        "候选分差超过阈值时自动剪枝（0 为关闭）".to_owned(),
        slider_row(
            "dec-prune", prune_label, f32::from(prune_x100) / 1000.0, online && prune_x100 >= 50, online && prune_x100 <= 950, theme,
            move |_w, cx| sh_p_dec.update(cx, |s, cx| { s.controller().dispatch_ext(StudioActionExt::PatchConfig(ExtendedConfigPatch::BeamPruneGapX100(prune_x100.saturating_sub(50)))); cx.notify(); }),
            move |_w, cx| sh_p_inc.update(cx, |s, cx| { s.controller().dispatch_ext(StudioActionExt::PatchConfig(ExtendedConfigPatch::BeamPruneGapX100(prune_x100.saturating_add(50).min(1000)))); cx.notify(); }),
        ).into_any_element(),
        theme,
    );

    let mut seg_title = div().flex().items_center().gap(px(8.0)).child(title_text("多路径切分上限", theme));
    if supports_dag {
        seg_title = seg_title.child(status_badge("仅 V2 生效", BadgeTone::Neutral, false, theme));
    }
    let seg_desc = if supports_dag {
        "当前为 V2.1 DAG 模型，单次联合推理自动消歧（此项仅对 V2 模型生效）"
    } else {
        "遇到切分歧义（如 xian / xi'an）时并行评估的路径数"
    };
    let row_seg = param_row(
        true, supports_dag, seg_title, seg_desc.to_owned(),
        slider_row(
            "dec-seg", max_seg.to_string(), (f32::from(max_seg) - 1.0) / 3.0,
            online && !supports_dag && max_seg > 1, online && !supports_dag && max_seg < 4, theme,
            move |_w, cx| sh_s_dec.update(cx, |s, cx| { s.controller().dispatch_ext(StudioActionExt::PatchConfig(ExtendedConfigPatch::MaxSegmentationPaths(max_seg.saturating_sub(1).max(1)))); cx.notify(); }),
            move |_w, cx| sh_s_inc.update(cx, |s, cx| { s.controller().dispatch_ext(StudioActionExt::PatchConfig(ExtendedConfigPatch::MaxSegmentationPaths(max_seg.saturating_add(1).min(4)))); cx.notify(); }),
        ).into_any_element(),
        theme,
    );

    let mut margin_title = div().flex().items_center().gap(px(8.0)).child(title_text("第二整句展示分差上限", theme));
    if !ext.second_sentence_margin_auto {
        margin_title = margin_title.child(restore_link("dec-margin-restore", online, theme, cx.listener(move |this, _ev, _w, cx| {
            if online {
                this.controller().dispatch_ext(StudioActionExt::PatchConfig(ExtendedConfigPatch::SecondSentenceMarginAuto(true)));
                cx.notify();
            }
        })));
    }
    let row_margin = param_row(
        true, false, margin_title,
        "次优整句与首选差距小于该阈值时直接紧随展示".to_owned(),
        slider_row(
            "dec-margin", margin_label, f32::from(margin_x100) / 300.0, online && margin_x100 >= 5, online && margin_x100 <= 295, theme,
            move |_w, cx| sh_m_dec.update(cx, |s, cx| { s.controller().dispatch_ext(StudioActionExt::PatchConfig(ExtendedConfigPatch::SecondSentenceMarginX100(margin_x100.saturating_sub(5)))); cx.notify(); }),
            move |_w, cx| sh_m_inc.update(cx, |s, cx| { s.controller().dispatch_ext(StudioActionExt::PatchConfig(ExtendedConfigPatch::SecondSentenceMarginX100(margin_x100.saturating_add(5).min(300)))); cx.notify(); }),
        ).into_any_element(),
        theme,
    );

    let row_words = param_row(
        true, false,
        title_text("神经前缀短词数量上限", theme),
        "从整句候选提炼并展示的前缀短词条数".to_owned(),
        slider_row(
            "dec-words", max_words.to_string(), f32::from(max_words) / 8.0, online && max_words > 0, online && max_words < 8, theme,
            move |_w, cx| sh_w_dec.update(cx, |s, cx| { s.controller().dispatch_ext(StudioActionExt::PatchConfig(ExtendedConfigPatch::MaxWordCandidates(max_words.saturating_sub(1)))); cx.notify(); }),
            move |_w, cx| sh_w_inc.update(cx, |s, cx| { s.controller().dispatch_ext(StudioActionExt::PatchConfig(ExtendedConfigPatch::MaxWordCandidates(max_words.saturating_add(1).min(8)))); cx.notify(); }),
        ).into_any_element(),
        theme,
    );

    let row_partial = param_row(
        true, false,
        title_text("未完尾音节前缀补全", theme),
        "最后一个字仅敲下声母时结合词库实时预测尾字".to_owned(),
        toggle_switch("dec-partial-completion", partial_enabled, !online, theme)
            .on_click(cx.listener(move |this, _ev, _w, cx| {
                if online {
                    this.controller().dispatch(StudioAction::SetPartialCompletion(!partial_enabled));
                    cx.notify();
                }
            }))
            .into_any_element(),
        theme,
    );

    let rows = div().w_full().min_w_0().flex().flex_col()
        .child(row_beam).child(row_tab_beam).child(row_prune).child(row_seg)
        .child(row_margin).child(row_words).child(row_partial);

    div().w_full().min_w_0().child(disclosure_section_toned(
        "models-decoding-fold",
        Some(IconName::Sliders),
        "高级解码参数",
        Some("7 项算法调优 · 默认配置已适配绝大多数场景".into()),
        None,
        CardTone::Default,
        expanded,
        theme,
        |_w, cx| {
            let st = cx.default_global::<ModelsViewState>();
            st.decoding_expanded = !st.decoding_expanded;
        },
        rows.into_any_element(),
    ))
}

fn title_text(label: &str, theme: &FluentTheme) -> Div {
    div().text_size(px(13.0)).font_weight(FontWeight::MEDIUM).text_color(theme.text).child(label.to_owned())
}

fn param_row(
    top_border: bool,
    dimmed: bool,
    title_el: Div,
    desc: String,
    control: AnyElement,
    theme: &FluentTheme,
) -> Div {
    let mut row = div()
        .w_full().min_w_0().py(px(10.0))
        .flex().flex_wrap().items_center().justify_between().gap(px(12.0))
        .child(
            div().flex_1().min_w_0().flex().flex_col().gap(px(2.0))
                .child(title_el)
                .child(div().text_size(px(11.5)).text_color(theme.text_muted).child(desc)),
        )
        .child(div().flex_shrink_0().child(control));
    if top_border { row = row.border_t_1().border_color(theme.border_subtle); }
    if dimmed { row = row.opacity(0.65); }
    row
}

fn restore_link(
    id: &'static str,
    online: bool,
    theme: &FluentTheme,
    on_click: impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static,
) -> Div {
    let mut btn = div().id(id).text_size(px(11.5)).text_color(theme.primary).cursor_pointer().child("恢复推荐");
    if !online { btn = btn.opacity(0.45); } else { btn = btn.on_click(on_click); }
    div().child(btn)
}
