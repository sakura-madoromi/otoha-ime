//! 隐私模式与习惯学习分组（1:1 对齐 `LearningSection.vue`）。
//!
//! 关键修复：
//! - 移除虚假无操作的 `auto_privacy_on_password` 开关；
//! - 隐私模式激活时高亮 ZDR 卡片（`CardTone::Primary`）、展示「严格无痕（ZDR）」角标，
//!   并在「本地用户输入习惯学习」「模型前文语境消歧」上加锁禁用与「已由隐私模式暂停」提示；
//! - 展示实时 `learning_status` 数据库条数与体积；
//! - 补齐「清除全部个人学习记录」危险卡（含跳转词库自学习页与 `ClearLearningModal` 入口）。

use gpui::{
    Context, Div, IntoElement, ParentElement, StatefulInteractiveElement, Styled, div,
    prelude::FluentBuilder, px,
};
use otoha_fluent_widgets::{
    BadgeTone, ButtonVariant, CardTone, FluentTheme, IconName, button, button_with_icon,
    panel_surface, settings_card, settings_card_toned, settings_group, status_badge, toggle_switch,
};

use crate::data::{
    AppModeEntrySummary, ExtendedConfigPatch, LearningStatusSummary, LexiconTab, Route,
    StudioAction, StudioActionExt, StudioConfigSummary, format_byte_size,
};
use crate::shell::StudioAppShell;

use super::app_modes::render_app_modes_panel;
use super::state::PreferencesViewState;

fn learning_summary_text(privacy_mode: bool, st: Option<&LearningStatusSummary>) -> String {
    if privacy_mode {
        return "当前已由隐私模式暂停，退出隐私模式后自动恢复既有学习记录".to_owned();
    }
    match st {
        Some(info) if info.db_exists => format!(
            "已生效 {} 条 · 待确认观察态 {} 条 · 占用 {}",
            info.active_count,
            info.observing_count,
            format_byte_size(info.db_bytes)
        ),
        _ => "本机尚无自动学习库，首次发生选词偏好或造词后将按需创建（0600 权限）".to_owned(),
    }
}

/// 渲染「隐私模式与习惯学习」完整分组（含嵌入式 `AppModeSection` 与清除危险卡）。
pub(super) fn render_learning_group(
    shell: &StudioAppShell,
    online: bool,
    cfg: &StudioConfigSummary,
    learning_status: Option<&LearningStatusSummary>,
    observed: &[AppModeEntrySummary],
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let confirm_reset_apps = shell.pref_ui_flags().1;
    let privacy_mode = cfg.privacy_mode;
    let learning_on = cfg.extended.learning_enabled;
    let ctx_on = cfg.extended.context_disambiguation_enabled;

    let header_badge = privacy_mode
        .then(|| status_badge("严格无痕（ZDR）", BadgeTone::Primary, true, theme).into_any_element());

    let zdr_card = settings_card_toned(
        Some(IconName::EyeOff),
        "隐私模式（严格无痕 ZDR）",
        Some(
            "开启后正常使用中文神经网络输入，但不读不写本地习惯库、暂停统计采集并绕过跨会话缓存；关闭后恢复既有学习记录"
                .into(),
        ),
        if privacy_mode { CardTone::Primary } else { CardTone::Default },
        toggle_switch("pref-privacy-zdr", privacy_mode, !online, theme)
            .on_click(cx.listener(move |this, _ev, _w, cx| {
                if online {
                    this.controller().dispatch(StudioAction::SetPrivacyMode(!privacy_mode));
                    cx.notify();
                }
            }))
            .into_any_element(),
        None,
        theme,
    );

    let learning_meta = div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(8.0))
        .child(
            div()
                .text_size(px(11.5))
                .text_color(theme.text_secondary)
                .child(learning_summary_text(privacy_mode, learning_status)),
        )
        .when(privacy_mode, |d| {
            d.child(status_badge("已由隐私模式暂停", BadgeTone::Neutral, false, theme))
        })
        .into_any_element();

    let learning_card = settings_card(
        Some(IconName::BookOpen),
        "本地用户输入习惯学习",
        Some(
            "仅在模型出错时学习词库外新词（2 次确认生效）与冷门专名（3 次确认生效），不收录单字与常见词，连续犯错自动遗忘（绝不联网）"
                .into(),
        ),
        toggle_switch("pref-learning-enabled", learning_on, !online || privacy_mode, theme)
            .on_click(cx.listener(move |this, _ev, _w, cx| {
                if online && !privacy_mode {
                    this.controller().dispatch_ext(StudioActionExt::PatchConfig(
                        ExtendedConfigPatch::LearningEnabled(!learning_on),
                    ));
                    cx.notify();
                }
            }))
            .into_any_element(),
        Some(learning_meta),
        theme,
    );

    let ctx_footer = privacy_mode.then(|| {
        status_badge("已由隐私模式暂停", BadgeTone::Neutral, false, theme).into_any_element()
    });
    let ctx_card = settings_card(
        Some(IconName::Layers),
        "模型前文语境消歧",
        Some(
            "结合当前窗口最近上屏或光标左侧前文辅助同音词消歧（仅驻留内存，关闭后退回零前文单句解码）"
                .into(),
        ),
        toggle_switch("pref-ctx-disambig", ctx_on, !online || privacy_mode, theme)
            .on_click(cx.listener(move |this, _ev, _w, cx| {
                if online && !privacy_mode {
                    this.controller().dispatch_ext(StudioActionExt::PatchConfig(
                        ExtendedConfigPatch::ContextDisambiguationEnabled(!ctx_on),
                    ));
                    cx.notify();
                }
            }))
            .into_any_element(),
        ctx_footer,
        theme,
    );

    let app_modes_card = panel_surface(theme)
        .w_full()
        .min_w_0()
        .overflow_hidden()
        .child(render_app_modes_panel(shell, online, cfg, observed, confirm_reset_apps, theme, cx));

    let clear_actions = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(8.0))
        .child(
            button("pref-open-learned-tab", "管理已学词条", ButtonVariant::Secondary, theme)
                .h(px(30.0))
                .text_size(px(12.0))
                .on_click(cx.listener(|this, _ev, _w, cx| {
                    this.controller().set_lexicon_tab(LexiconTab::LearnedPhrases);
                    this.open_route(Route::Lexicon, cx);
                })),
        )
        .child(
            button_with_icon(
                "pref-open-clear-learning",
                IconName::Trash,
                "清除全部学习记录",
                ButtonVariant::Danger,
                theme,
            )
            .h(px(30.0))
            .text_size(px(12.0))
            .when(!online, |d| d.opacity(0.45))
            .when(online, |d| {
                d.on_click(cx.listener(|_this, _ev, _w, cx| {
                    let st = cx.global_mut::<PreferencesViewState>();
                    st.clear_learning_open = true;
                    st.clear_learning_include_stats = false;
                    cx.notify();
                }))
            }),
        );

    let clear_card = settings_card_toned(
        Some(IconName::Trash),
        "清除全部个人学习记录",
        Some(
            "物理删除自动学习数据库及 WAL 附属文件并清零内存缓存；您手动维护的自定义短语与手动固定应用偏好不会受影响"
                .into(),
        ),
        CardTone::Danger,
        clear_actions.into_any_element(),
        None,
        theme,
    );

    settings_group(
        "隐私模式与习惯学习",
        None,
        header_badge,
        vec![
            zdr_card.into_any_element(),
            learning_card.into_any_element(),
            ctx_card.into_any_element(),
            app_modes_card.into_any_element(),
            clear_card.into_any_element(),
        ],
        theme,
    )
}
