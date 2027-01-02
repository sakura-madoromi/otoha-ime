//! 偏好设置页的解码参数与习惯学习/语境消歧分组渲染子模块。

use gpui::{Context, Div, IntoElement, StatefulInteractiveElement};
use otoha_fluent_widgets::{
    FluentTheme, IconName, settings_card, settings_group, slider_row, toggle_switch,
};

use crate::data::{ExtendedConfigPatch, StudioAction, StudioActionExt, StudioConfigSummary};
use crate::shell::StudioAppShell;

pub(super) fn render_decoding_group(
    online: bool,
    cfg: &StudioConfigSummary,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let enabled = cfg.enabled;
    let partial = cfg.partial_completion_enabled;
    let traditional = cfg.traditional_chinese;
    let page_size = cfg.candidate_page_size;
    let beam_width = cfg.beam_width;
    let learning = cfg.extended.learning_enabled;
    let ctx_disambig = cfg.extended.context_disambiguation_enabled;
    let stats_on = cfg.extended.stats_enabled;

    let shell_dec_page = cx.entity().clone();
    let shell_inc_page = cx.entity().clone();
    let shell_dec_beam = cx.entity().clone();
    let shell_inc_beam = cx.entity().clone();

    settings_group(
        "解码、习惯学习与统计",
        Some("调整本地离线神经推理、语境消歧与零明文统计行为".into()),
        None,
        vec![
            settings_card(
                Some(IconName::Sparkles),
                "启用神经整句推理",
                Some("关闭后退回基础拼音候选，暂停本地模型前向计算".into()),
                toggle_switch("pref-neural-enabled", enabled, !online, theme)
                    .on_click(cx.listener(move |this, _ev, _w, cx| {
                        if online {
                            this.controller().dispatch(StudioAction::SetEnabled(!enabled));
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
                "未完音节续写预览",
                Some("拼音尚未输完时实时补全高频词组与整句预览".into()),
                toggle_switch("pref-partial-completion", partial, !online, theme)
                    .on_click(cx.listener(move |this, _ev, _w, cx| {
                        if online {
                            this.controller()
                                .dispatch(StudioAction::SetPartialCompletion(!partial));
                            cx.notify();
                        }
                    }))
                    .into_any_element(),
                None,
                theme,
            )
            .into_any_element(),
            settings_card(
                Some(IconName::Languages),
                "繁体中文输出",
                Some("将神经推理候选实时转换为繁体中文输出".into()),
                toggle_switch("pref-traditional", traditional, !online, theme)
                    .on_click(cx.listener(move |this, _ev, _w, cx| {
                        if online {
                            this.controller()
                                .dispatch(StudioAction::SetTraditional(!traditional));
                            cx.notify();
                        }
                    }))
                    .into_any_element(),
                None,
                theme,
            )
            .into_any_element(),
            settings_card(
                Some(IconName::BookOpen),
                "本地习惯学习",
                Some("自动记录高频选词偏好（仅存本机 SQLite，隐私模式下暂停）".into()),
                toggle_switch("pref-learning-enabled", learning, !online, theme)
                    .on_click(cx.listener(move |this, _ev, _w, cx| {
                        if online {
                            this.controller().dispatch_ext(StudioActionExt::PatchConfig(
                                ExtendedConfigPatch::LearningEnabled(!learning),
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
                Some(IconName::Layers),
                "前文语境消歧（纯内存）",
                Some("利用当前窗口短前文提升同音词准确度，绝不落盘".into()),
                toggle_switch("pref-ctx-disambig", ctx_disambig, !online, theme)
                    .on_click(cx.listener(move |this, _ev, _w, cx| {
                        if online {
                            this.controller().dispatch_ext(StudioActionExt::PatchConfig(
                                ExtendedConfigPatch::ContextDisambiguationEnabled(!ctx_disambig),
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
                Some(IconName::BarChart),
                "本地零明文打字统计",
                Some("仅累计字数、击键率与延迟分位数，绝不存储输入文本".into()),
                toggle_switch("pref-stats-enabled", stats_on, !online, theme)
                    .on_click(cx.listener(move |this, _ev, _w, cx| {
                        if online {
                            this.controller().dispatch_ext(StudioActionExt::PatchConfig(
                                ExtendedConfigPatch::StatsEnabled(!stats_on),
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
                Some(IconName::Hash),
                "每页候选词数量",
                Some("控制候选栏单页展示条数（范围 3–9）".into()),
                slider_row(
                    "pref-page-size",
                    format!("{page_size} 项"),
                    f32::from(page_size.saturating_sub(3)) / 6.0,
                    online && page_size > 3,
                    online && page_size < 9,
                    theme,
                    move |_w, cx| {
                        shell_dec_page.update(cx, |s, cx| {
                            s.controller()
                                .dispatch(StudioAction::SetCandidatePageSize(page_size - 1));
                            cx.notify();
                        });
                    },
                    move |_w, cx| {
                        shell_inc_page.update(cx, |s, cx| {
                            s.controller()
                                .dispatch(StudioAction::SetCandidatePageSize(page_size + 1));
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
                Some(IconName::GitBranch),
                "神经解码束宽（Beam Width）",
                Some("越大候选质量越高但单步计算量相应增加（范围 2–8）".into()),
                slider_row(
                    "pref-beam-width",
                    format!("{beam_width}"),
                    f32::from(beam_width.saturating_sub(2)) / 6.0,
                    online && beam_width > 2,
                    online && beam_width < 8,
                    theme,
                    move |_w, cx| {
                        shell_dec_beam.update(cx, |s, cx| {
                            s.controller().dispatch(StudioAction::SetBeamWidth(beam_width - 1));
                            cx.notify();
                        });
                    },
                    move |_w, cx| {
                        shell_inc_beam.update(cx, |s, cx| {
                            s.controller().dispatch(StudioAction::SetBeamWidth(beam_width + 1));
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
