//! Magpie 风格「手感与隐私」偏好设置视图（1:1 对齐 `PreferencesView.vue`）。
//!
//! 按旧版 Studio 顺序编排全部 7 个设置分区与配套弹窗：
//! - 隐私模式与习惯学习（`sections.rs` + 嵌入式 `app_modes.rs` + `clear_modal.rs`）；
//! - 常用输入手感（`typing.rs`：每页候选数、标点顶屏 + 8 芯片、繁体、双拼预编辑、整句轮换）；
//! - 词组展开修订矩阵与自动断句加标点预留组（`chunk_matrix.rs`）；
//! - 高级手感与隐私选项渐进披露折叠区（`advanced.rs` + `advanced_exempt.rs`，零卡片嵌套）；
//! - 高危开发者选项：OpenPGP 加密输入诊断语料采集（`trace_capture.rs` / `trace_keywords.rs` /
//!   `trace_modals.rs` / `trace_consent_modal.rs` / `trace_consent_steps.rs`）；
//! - 流畅动效候选框（`fluent_ui.rs`：5 项热同步，离线独立可调）；
//! - Otoha Studio 窗口与托盘行为（`clear_modal.rs`：自启联动托盘，离线独立可调）。

mod advanced;
mod advanced_exempt;
mod app_modes;
mod chunk_matrix;
mod clear_modal;
mod fluent_ui;
mod sections;
mod state;
mod trace_actions;
mod trace_capture;
mod trace_consent_modal;
mod trace_consent_steps;
mod trace_keywords;
mod trace_modals;
mod typing;

use gpui::{Context, Div, ParentElement, Styled, div, prelude::FluentBuilder, px};
use otoha_fluent_widgets::{FluentTheme, page_header, panel_surface};

use crate::shell::StudioAppShell;
use clear_modal::{render_clear_learning_modal, render_tray_group};
use sections::render_learning_group;
use state::{PreferencesViewState, ensure_state, viewport_overlay};

/// 渲染 Magpie 风格完整「手感与隐私」偏好设置页。
pub fn render(shell: &StudioAppShell, theme: &FluentTheme, cx: &mut Context<StudioAppShell>) -> Div {
    ensure_state(shell, theme, cx);
    let adv_expanded = shell.pref_ui_flags().0;

    let (
        prefs,
        online,
        cfg,
        learning_status,
        observed,
        trace_active_flag,
        trace_cfg,
        trace_status,
    ) = shell.controller().with_state(|s| {
        (
            s.prefs.clone(),
            s.snapshot.runtime_online,
            s.snapshot.config.clone(),
            s.snapshot.learning_status.clone(),
            s.snapshot.observed_app_modes.clone(),
            s.snapshot.trace_capture_active,
            s.snapshot.trace_capture.clone(),
            s.snapshot.trace_status.clone(),
        )
    });

    let (
        clear_learning_open,
        clear_learning_include_stats,
        trace_disable_open,
        trace_clear_open,
        consent_open,
    ) = {
        let st = cx.global::<PreferencesViewState>();
        (
            st.clear_learning_open,
            st.clear_learning_include_stats,
            st.trace_disable_modal_open,
            st.trace_clear_modal_open,
            st.consent_open,
        )
    };

    let mut page = div()
        .w_full()
        .max_w(px(920.0))
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(22.0))
        .child(page_header(
            "手感与隐私",
            Some("全部修改即时保存并生效，无需重启输入法".into()),
            None,
            None,
            theme,
        ));

    if !online {
        page = page.child(
            panel_surface(theme)
                .w_full()
                .px(px(16.0))
                .py(px(36.0))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(12.5))
                .text_color(theme.text_muted)
                .child("本地推理服务离线（下方流畅候选框与 Studio 窗口托盘偏好仍可独立调整）"),
        );
    } else {
        page = page
            .child(render_learning_group(
                shell,
                online,
                &cfg,
                learning_status.as_ref(),
                &observed,
                theme,
                cx,
            ))
            .child(typing::render_typing_group(online, &cfg, theme, cx))
            .child(chunk_matrix::render_chunk_matrix_group(online, &cfg.extended, theme, cx))
            .child(advanced::render_advanced_disclosure(
                shell,
                online,
                cfg.privacy_mode,
                &cfg.extended,
                adv_expanded,
                theme,
                cx,
            ))
            .child(trace_capture::render_trace_capture_section(
                online,
                cfg.privacy_mode,
                trace_active_flag,
                &trace_cfg,
                trace_status.as_ref(),
                theme,
                cx,
            ));
    }

    page = page
        .child(fluent_ui::render_fluent_ui_group(&prefs, theme, cx))
        .child(render_tray_group(&prefs, theme, cx))
        .when(clear_learning_open, |d| {
            d.child(viewport_overlay(render_clear_learning_modal(
                online,
                clear_learning_include_stats,
                theme,
                cx,
            )))
        })
        .when(trace_disable_open, |d| {
            d.child(viewport_overlay(trace_modals::render_trace_disable_modal(
                online,
                trace_status.as_ref(),
                theme,
                cx,
            )))
        })
        .when(trace_clear_open, |d| {
            d.child(viewport_overlay(trace_modals::render_trace_clear_modal(
                online,
                trace_status.as_ref(),
                theme,
                cx,
            )))
        })
        .when(consent_open, |d| {
            d.child(viewport_overlay(
                trace_consent_modal::render_trace_consent_modal(online, theme, cx),
            ))
        });

    page
}
