//! OpenPGP 诊断采集配套确认弹窗：关闭缓冲选择弹窗与一键彻底删除确认弹窗。
//!
//! 从 `trace_capture.rs` 独立拆分以保持单文件简洁（≤ 350 行）。

use gpui::{
    Context, Div, FontWeight, IntoElement, ParentElement, StatefulInteractiveElement, Styled, div,
    prelude::FluentBuilder, px,
};
use otoha_fluent_widgets::{
    ButtonVariant, FluentTheme, IconName, ModalOptions, button, button_with_icon, icon,
    modal_dialog_with_options, mono_text, sunken_well,
};

use crate::data::{StudioActionExt, TraceStatus, format_byte_size};
use crate::shell::{StudioAppShell, lock_overlay_scroll};

use super::state::PreferencesViewState;

/// 渲染「关闭加密输入诊断语料采集」缓冲选择三按钮弹窗。
pub(super) fn render_trace_disable_modal(
    online: bool,
    status: Option<&TraceStatus>,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let buffered_records = status.map(|s| s.buffered_records).unwrap_or(0);
    let buffered_kib = status.map(|s| s.buffered_bytes as f64 / 1024.0).unwrap_or(0.0);

    let body = div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .text_size(px(12.0))
        .text_color(theme.text_secondary)
        .child(div().child(format!(
            "当前内存中尚有 {buffered_records} 条未落盘的诊断记录（约 {buffered_kib:.1} KiB）。请选择关闭前如何处理这部分缓冲："
        )))
        .child(
            div()
                .text_size(px(11.5))
                .text_color(theme.text_muted)
                .child("已写入磁盘的历史 .jsonl.pgp 密文不会被自动删除；如需清理，请使用「一键彻底删除全部密文」。"),
        )
        .into_any_element();

    let footer = div()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_end()
        .gap(px(8.0))
        .child(
            button("trace-disable-cancel", "取消", ButtonVariant::Secondary, theme).on_click(
                cx.listener(|_this, _ev, _w, cx| {
                    cx.global_mut::<PreferencesViewState>().trace_disable_modal_open = false;
                    cx.notify();
                }),
            ),
        )
        .child(
            button(
                "trace-disable-discard",
                "丢弃未落盘缓冲并停止",
                ButtonVariant::Danger,
                theme,
            )
            .when(!online, |b| b.opacity(0.45))
            .when(online, |b| {
                b.on_click(cx.listener(|this, _ev, _w, cx| {
                    this.controller().dispatch_ext(StudioActionExt::DisableTraceCapture {
                        discard_buffer: true,
                    });
                    cx.global_mut::<PreferencesViewState>().trace_disable_modal_open = false;
                    cx.notify();
                }))
            }),
        )
        .child(
            button(
                "trace-disable-flush",
                "加密落盘后停止",
                ButtonVariant::Primary,
                theme,
            )
            .when(!online, |b| b.opacity(0.45))
            .when(online, |b| {
                b.on_click(cx.listener(|this, _ev, _w, cx| {
                    this.controller().dispatch_ext(StudioActionExt::DisableTraceCapture {
                        discard_buffer: false,
                    });
                    cx.global_mut::<PreferencesViewState>().trace_disable_modal_open = false;
                    cx.notify();
                }))
            }),
        )
        .into_any_element();

    let entity = cx.entity().clone();
    lock_overlay_scroll(modal_dialog_with_options(
        "pref-trace-disable-modal",
        "关闭加密输入诊断语料采集",
        None,
        body,
        Some(footer),
        ModalOptions::default().with_max_w(px(500.0)),
        theme,
        move |_w, cx| {
            entity.update(cx, |_s, cx| {
                cx.global_mut::<PreferencesViewState>().trace_disable_modal_open = false;
                cx.notify();
            });
        },
    ))
}

/// 渲染「确认一键彻底删除全部加密密文」二次确认弹窗。
pub(super) fn render_trace_clear_modal(
    online: bool,
    status: Option<&TraceStatus>,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let buffered_records = status.map(|s| s.buffered_records).unwrap_or(0);
    let disk_files = status.map(|s| s.disk_files).unwrap_or(0);
    let disk_bytes = status.map(|s| s.disk_bytes).unwrap_or(0);
    let storage_dir = status
        .map(|s| s.storage_dir.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("本地私有数据目录/traces");

    let body = div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .text_size(px(12.0))
        .text_color(theme.text_secondary)
        .child(
            div()
                .flex()
                .items_start()
                .gap(px(8.0))
                .child(icon(IconName::AlertTriangle, px(16.0), theme.error))
                .child(
                    div().flex_1().min_w_0().child(format!(
                        "此操作将立即清零内存中待落盘缓冲（{buffered_records} 条），并不可恢复地物理删除密文目录内全部 {disk_files} 个密文文件 · {}。",
                        format_byte_size(disk_bytes)
                    )),
                ),
        )
        .child(
            sunken_well(theme)
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .text_size(px(11.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.text_muted)
                        .child("密文目录路径："),
                )
                .child(
                    mono_text(theme)
                        .text_size(px(11.0))
                        .text_color(theme.text)
                        .child(storage_dir.to_owned()),
                ),
        )
        .into_any_element();

    let footer = div()
        .flex()
        .items_center()
        .gap(px(8.0))
        .child(
            button("trace-clear-cancel", "取消", ButtonVariant::Secondary, theme).on_click(
                cx.listener(|_this, _ev, _w, cx| {
                    cx.global_mut::<PreferencesViewState>().trace_clear_modal_open = false;
                    cx.notify();
                }),
            ),
        )
        .child(
            button_with_icon(
                "trace-clear-confirm",
                IconName::Trash,
                "确认彻底删除",
                ButtonVariant::Danger,
                theme,
            )
            .when(!online, |b| b.opacity(0.45))
            .when(online, |b| {
                b.on_click(cx.listener(|this, _ev, _w, cx| {
                    this.controller().dispatch_ext(StudioActionExt::ClearTraceData);
                    cx.global_mut::<PreferencesViewState>().trace_clear_modal_open = false;
                    cx.notify();
                }))
            }),
        )
        .into_any_element();

    let entity = cx.entity().clone();
    lock_overlay_scroll(modal_dialog_with_options(
        "pref-trace-clear-modal",
        "确认一键彻底删除全部加密密文",
        None,
        body,
        Some(footer),
        ModalOptions::default().with_max_w(px(480.0)),
        theme,
        move |_w, cx| {
            entity.update(cx, |_s, cx| {
                cx.global_mut::<PreferencesViewState>().trace_clear_modal_open = false;
                cx.notify();
            });
        },
    ))
}
