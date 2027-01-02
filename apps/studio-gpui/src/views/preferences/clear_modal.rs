//! Otoha Studio 窗口与托盘行为分组（`TrayBehaviorSection.vue`）及 `ClearLearningModal` 弹窗。

use gpui::{
    Context, Div, ElementId, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder, px,
};
use otoha_fluent_widgets::{
    ButtonVariant, FluentTheme, IconName, ModalOptions, button, button_with_icon, icon,
    modal_dialog_with_options, settings_card, settings_group, sunken_well, toggle_switch,
};

use crate::data::StudioActionExt;
use crate::data::prefs::StudioUiPrefs;
use crate::shell::{StudioAppShell, lock_overlay_scroll};

use super::state::PreferencesViewState;

/// 渲染「Otoha Studio 窗口与托盘行为」分组（独立于守护进程在线态；自启联动托盘最小化）。
pub(super) fn render_tray_group(
    prefs: &StudioUiPrefs,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let minimize = prefs.minimize_to_tray;
    let autostart = prefs.autostart_tray;

    settings_group(
        "Otoha Studio 窗口与托盘行为",
        None,
        None,
        vec![
            settings_card(
                Some(IconName::Tray),
                "关闭窗口时最小化到系统托盘",
                Some(
                    "关闭此开关后，关闭 Otoha Studio 窗口会直接退出以释放内存（不影响后台输入法与定时更新）"
                        .into(),
                ),
                toggle_switch("pref-minimize-tray", minimize, false, theme)
                    .on_click(cx.listener(move |this, _ev, _w, cx| {
                        let next_minimize = !minimize;
                        this.controller().update_prefs(|p| {
                            p.minimize_to_tray = next_minimize;
                            if !next_minimize && p.autostart_tray {
                                p.autostart_tray = false;
                            }
                        });
                        cx.notify();
                    }))
                    .into_any_element(),
                None,
                theme,
            )
            .into_any_element(),
            settings_card(
                Some(IconName::RefreshCw),
                "开机自动最小化驻留托盘",
                Some("默认关闭；开启后系统登录时自动在托盘驻留 Studio 快捷菜单（同步开启最小化到托盘）".into()),
                toggle_switch("pref-autostart-tray", autostart, false, theme)
                    .on_click(cx.listener(move |this, _ev, _w, cx| {
                        let next_auto = !autostart;
                        this.controller().update_prefs(|p| {
                            p.autostart_tray = next_auto;
                            if next_auto {
                                p.minimize_to_tray = true;
                            }
                        });
                        cx.notify();
                    }))
                    .into_any_element(),
                None,
                theme,
            )
            .into_any_element(),
        ],
        theme,
    )
}

/// 渲染 1:1 `ClearLearningModal` 二次确认弹窗（含 `include_stats` 复选框）。
pub(super) fn render_clear_learning_modal(
    online: bool,
    include_stats: bool,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let checkbox = div()
        .id(ElementId::Name("pref-clear-include-stats".into()))
        .pt(px(4.0))
        .flex()
        .items_center()
        .gap(px(8.0))
        .cursor_pointer()
        .on_click(cx.listener(|_this, _ev, _w, cx| {
            let st = cx.global_mut::<PreferencesViewState>();
            st.clear_learning_include_stats = !st.clear_learning_include_stats;
            cx.notify();
        }))
        .child(
            div()
                .size(px(16.0))
                .rounded(theme.radius.xs)
                .border_1()
                .border_color(if include_stats { theme.primary } else { theme.border_strong })
                .bg(if include_stats { theme.primary } else { theme.bg_sunken })
                .flex()
                .items_center()
                .justify_center()
                .when(include_stats, |d| {
                    d.child(icon(IconName::Check, px(12.0), theme.text_on_color))
                }),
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
        .gap(px(10.0))
        .text_size(px(12.0))
        .text_color(theme.text_secondary)
        .child(div().child(
            "此操作将不可恢复地物理删除本机 user_learning.db（含 WAL / SHM 附属文件），并立即清零内存索引、会话上下文与预测缓存，包含全部自动学习的选词偏好、分段造词、上下文搭配、应用默认态统计与遗忘墓碑。",
        ))
        .child(
            sunken_well(theme)
                .text_size(px(11.5))
                .text_color(theme.text_muted)
                .child("您手动维护与导入的自定义短语（user_phrases.json）、手动固定应用偏好与输入方案设置将被完整保留。"),
        )
        .child(checkbox)
        .into_any_element();

    let footer = div()
        .flex()
        .items_center()
        .gap(px(8.0))
        .child(
            button("pref-clear-modal-cancel", "取消", ButtonVariant::Secondary, theme).on_click(
                cx.listener(|_this, _ev, _w, cx| {
                    cx.global_mut::<PreferencesViewState>().clear_learning_open = false;
                    cx.notify();
                }),
            ),
        )
        .child(
            button_with_icon(
                "pref-clear-modal-confirm",
                IconName::Trash,
                "确认彻底清除",
                ButtonVariant::Danger,
                theme,
            )
            .when(!online, |d| d.opacity(0.45))
            .when(online, |d| {
                d.on_click(cx.listener(move |this, _ev, _w, cx| {
                    this.controller()
                        .dispatch_ext(StudioActionExt::ClearLearning { include_stats });
                    cx.global_mut::<PreferencesViewState>().clear_learning_open = false;
                    cx.notify();
                }))
            }),
        )
        .into_any_element();

    let entity = cx.entity().clone();
    lock_overlay_scroll(modal_dialog_with_options(
        "pref-clear-learning-modal",
        "确认清除全部个人学习记录",
        None,
        body,
        Some(footer),
        ModalOptions::default().with_max_w(px(480.0)),
        theme,
        move |_w, cx| {
            entity.update(cx, |_s, cx| {
                cx.global_mut::<PreferencesViewState>().clear_learning_open = false;
                cx.notify();
            });
        },
    ))
}
