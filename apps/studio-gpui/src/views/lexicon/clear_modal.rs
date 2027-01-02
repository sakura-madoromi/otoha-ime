//! 清除全部个人学习记录二次确认弹窗（1:1 对齐 `ClearLearningModal.vue`）。
//!
//! 明确告知不可恢复删除 `user_learning.db`（WAL/SHM）与保留 `user_phrases.json`，
//! 并提供「同时清空本地零明文打字统计（`stats.sqlite3`）」复选框（`ClearLearning { include_stats }`）。

use gpui::{
    Context, Div, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement,
    Styled, div, px,
};
use otoha_fluent_widgets::{
    ButtonVariant, FluentTheme, IconName, ModalOptions, button, button_with_icon, icon,
    modal_dialog_with_options,
};

use super::LexiconViewState;
use crate::data::StudioActionExt;
use crate::shell::{StudioAppShell, lock_overlay_scroll};

pub(super) fn render_clear_learning_modal(
    online: bool,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let include_stats = cx.default_global::<LexiconViewState>().clear_include_stats;

    let checkbox = div()
        .id("clear-learning-include-stats")
        .pt(px(4.0))
        .cursor_pointer()
        .flex()
        .items_center()
        .gap(px(8.0))
        .on_click(cx.listener(|_this, _ev, _w, cx| {
            let st = cx.default_global::<LexiconViewState>();
            st.clear_include_stats = !st.clear_include_stats;
            cx.notify();
        }))
        .child(
            div()
                .size(px(15.0))
                .rounded(px(3.0))
                .border_1()
                .border_color(if include_stats { theme.primary } else { theme.border_strong })
                .bg(if include_stats { theme.primary } else { theme.bg_panel })
                .flex()
                .items_center()
                .justify_center()
                .child(icon(
                    IconName::Check,
                    px(10.5),
                    if include_stats { theme.text_on_color } else { theme.bg_panel.opacity(0.0) },
                )),
        )
        .child(
            div()
                .text_size(px(12.0))
                .text_color(theme.text)
                .child("同时清空本地零明文打字统计（stats.sqlite3）"),
        );

    let body = div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(
            div()
                .flex()
                .items_start()
                .gap(px(8.0))
                .child(div().pt(px(2.0)).child(icon(IconName::AlertTriangle, px(15.0), theme.error)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(12.5))
                        .text_color(theme.text_secondary)
                        .child("此操作将不可恢复地物理删除本机 user_learning.db（含 WAL / SHM 附属文件），并立即清零内存索引、会话上下文与预测缓存，包含全部自动学习的选词偏好、分段造词、上下文搭配、应用默认态统计与遗忘墓碑。"),
                ),
        )
        .child(
            div()
                .rounded(theme.radius.md)
                .border_1()
                .border_color(theme.border)
                .bg(theme.bg_sunken.opacity(0.7))
                .px(px(12.0))
                .py(px(10.0))
                .text_size(px(12.0))
                .text_color(theme.text_muted)
                .child("您手动维护与导入的自定义短语（user_phrases.json）、手动固定应用偏好与输入方案设置将被完整保留。"),
        )
        .child(checkbox)
        .into_any_element();

    let mut confirm_btn = button_with_icon(
        "clear-learning-confirm",
        IconName::Trash,
        "确认彻底清除",
        ButtonVariant::Danger,
        theme,
    )
    .h(px(30.0));
    if !online {
        confirm_btn = confirm_btn.opacity(0.45);
    } else {
        confirm_btn = confirm_btn.on_click(cx.listener(move |this, _ev, _w, cx| {
            let inc = cx.default_global::<LexiconViewState>().clear_include_stats;
            this.run_action_ext_async(StudioActionExt::ClearLearning { include_stats: inc }, cx);
            cx.default_global::<LexiconViewState>().clear_modal_open = false;
        }));
    }

    let footer = div()
        .flex()
        .items_center()
        .gap(px(8.0))
        .child(
            button("clear-learning-cancel", "取消", ButtonVariant::Secondary, theme)
                .h(px(30.0))
                .on_click(cx.listener(|_this, _ev, _w, cx| {
                    cx.default_global::<LexiconViewState>().clear_modal_open = false;
                    cx.notify();
                })),
        )
        .child(confirm_btn)
        .into_any_element();

    let shell_close = cx.entity().clone();
    lock_overlay_scroll(modal_dialog_with_options(
        "lex-clear-learning-modal",
        "确认清除全部个人学习记录",
        None,
        body,
        Some(footer),
        ModalOptions::default().with_max_w(px(480.0)).with_close_button(true),
        theme,
        move |_w, cx| {
            cx.default_global::<LexiconViewState>().clear_modal_open = false;
            shell_close.update(cx, |_s, cx| cx.notify());
        },
    ))
}
