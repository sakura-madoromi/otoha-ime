//! 高危开发者选项：本地 OpenPGP 加密输入诊断语料采集分区（1:1 对齐 `TraceCaptureSection.vue`）。
//!
//! 敏感词掩码编辑器与本地 GPG 批量解密指引拆至 `trace_keywords.rs`，确认弹窗拆至 `trace_modals.rs`。

use gpui::{
    Context, Div, FontWeight, IntoElement, ParentElement, StatefulInteractiveElement, Styled, div,
    prelude::FluentBuilder, px,
};
use otoha_fluent_widgets::{
    BadgeTone, ButtonVariant, CardTone, FluentTheme, IconName, button_with_icon,
    disclosure_section_toned, icon, mono_text, slider_row, status_badge, toggle_switch,
};

use crate::data::{
    StudioActionExt, TraceCaptureConfig, TraceCaptureConfigPatch, TraceStatus, format_byte_size,
    format_fingerprint_grouped, gpg_batch_decrypt_command,
};
use crate::shell::StudioAppShell;

use super::state::PreferencesViewState;
use super::trace_actions::open_consent_modal;
use super::trace_keywords::{render_decrypt_guide, render_keywords_editor};

const DEFAULT_LINUX_TRACE_DIR: &str = "$HOME/.local/share/otoha/traces";

/// 渲染「高危开发者选项：加密输入诊断语料采集（OpenPGP）」折叠分区。
pub(super) fn render_trace_capture_section(
    online: bool,
    privacy_mode: bool,
    trace_active_flag: bool,
    cfg: &TraceCaptureConfig,
    status: Option<&TraceStatus>,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let trace_enabled = cfg.enabled;
    let trace_paused =
        status.is_some_and(|s| s.paused_by_privacy) || (trace_enabled && privacy_mode);
    let trace_active = !privacy_mode
        && (status.is_some_and(|s| s.active) || trace_active_flag || (trace_enabled && online));

    let (expanded, show_plaintext, kw_input, kw_error, decrypt_open, copied_decrypt) = {
        let st = cx.global::<PreferencesViewState>();
        (
            st.trace_expanded.unwrap_or(trace_enabled),
            st.trace_show_plaintext,
            st.trace_keyword_input.clone(),
            st.trace_keyword_error.clone(),
            st.trace_decrypt_guide_open,
            st.trace_copied_decrypt,
        )
    };

    let (badge_label, badge_tone) = if trace_active {
        ("采集中（仅本机密文）", BadgeTone::Error)
    } else if trace_paused {
        ("已由隐私模式暂停", BadgeTone::Warning)
    } else if trace_enabled {
        ("已配置（服务离线）", BadgeTone::Neutral)
    } else {
        ("默认关闭", BadgeTone::Neutral)
    };

    let raw_fp = status
        .map(|s| s.recipient_fingerprint.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(cfg.recipient_fingerprint.as_str());
    let fp_display = {
        let g = format_fingerprint_grouped(raw_fp);
        if g.is_empty() { "未配置".to_owned() } else { g }
    };
    let uid_display = status
        .map(|s| s.recipient_uid.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(cfg.recipient_uid.as_str());
    let alg_display = status
        .map(|s| s.recipient_key_alg.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(cfg.recipient_key_alg.as_str());
    let disk_files = status.map(|s| s.disk_files).unwrap_or(0);
    let disk_bytes = status.map(|s| s.disk_bytes).unwrap_or(0);
    let buf_records = status.map(|s| s.buffered_records).unwrap_or(0);
    let buf_kib = status.map(|s| s.buffered_bytes as f64 / 1024.0).unwrap_or(0.0);
    let blocked_total = status.map(|s| s.blocked_by_keyword_total).unwrap_or(0);
    let last_error = status.and_then(|s| s.last_error.clone()).filter(|s| !s.is_empty());
    let storage_dir = status
        .map(|s| s.storage_dir.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(DEFAULT_LINUX_TRACE_DIR);
    let decrypt_cmd = gpg_batch_decrypt_command(storage_dir);

    let key_for_switch = cfg.recipient_public_key.clone();
    let key_for_btn = cfg.recipient_public_key.clone();

    let master_row = div()
        .w_full().min_w_0().pb(px(12.0)).flex().flex_wrap().items_center().justify_between().gap(px(12.0))
        .child(
            div().flex_1().min_w(px(220.0)).flex().flex_col().gap(px(4.0))
                .child(
                    div().flex().flex_wrap().items_center().gap(px(8.0))
                        .child(icon(IconName::Shield, px(15.0), theme.error))
                        .child(div().text_size(px(13.0)).font_weight(FontWeight::SEMIBOLD).text_color(theme.text).child("启用本地 OpenPGP 加密输入诊断语料采集"))
                        .child(status_badge(badge_label, badge_tone, trace_active, theme)),
                )
                .child(div().text_size(px(11.5)).text_color(theme.text_muted).child(
                    "记录输入时间、焦点应用、拼音与预编辑、SurroundingText、RingText、因果上下文编码器输入、模型候选及最终上屏结果。开启前须校验公钥、阅读完整清单并等待 10 秒；落盘前一律使用您的公钥加密，Otoha 绝不接触私钥。",
                )),
        )
        .child(
            toggle_switch("trace-master-toggle", trace_enabled, !online, theme).on_click(
                cx.listener(move |this, _ev, _w, cx| {
                    if !online {
                        return;
                    }
                    if trace_enabled {
                        cx.global_mut::<PreferencesViewState>().trace_disable_modal_open = true;
                        cx.notify();
                    } else {
                        open_consent_modal(this, &key_for_switch, online, cx);
                    }
                }),
            ),
        );

    let key_btn_label = if cfg.recipient_fingerprint.is_empty() { "配置公钥并开启" } else { "更换 / 查验公钥" };
    let status_block = div()
        .w_full().min_w_0().py(px(12.0)).border_t_1().border_color(theme.border_subtle)
        .flex().flex_col().gap(px(10.0))
        .child(
            div().w_full().flex().flex_wrap().items_center().justify_between().gap(px(8.0))
                .child(div().text_size(px(12.0)).font_weight(FontWeight::SEMIBOLD).text_color(theme.text_secondary).child("加密目标公钥与采集状态"))
                .child(
                    div().flex().items_center().gap(px(8.0))
                        .child(
                            button_with_icon("trace-edit-key", IconName::Lock, key_btn_label, ButtonVariant::Secondary, theme)
                                .h(px(28.0)).text_size(px(11.5))
                                .when(!online, |b| b.opacity(0.45))
                                .when(online, |b| b.on_click(cx.listener(move |this, _ev, _w, cx| {
                                    open_consent_modal(this, &key_for_btn, online, cx);
                                }))),
                        )
                        .child(
                            button_with_icon("trace-refresh-status", IconName::RefreshCw, "刷新状态", ButtonVariant::Secondary, theme)
                                .h(px(28.0)).text_size(px(11.5))
                                .when(!online, |b| b.opacity(0.45))
                                .when(online, |b| b.on_click(cx.listener(|this, _ev, _w, cx| {
                                    this.controller().dispatch_ext(StudioActionExt::RefreshTraceStatus);
                                    cx.notify();
                                }))),
                        ),
                ),
        )
        .child(
            div().w_full().min_w_0().p(px(12.0)).rounded(theme.radius.sm).bg(theme.bg_panel)
                .border_1().border_color(theme.border).flex().flex_wrap().gap(px(16.0))
                .child(
                    div().flex_1().min_w(px(240.0)).flex().flex_col().gap(px(4.0))
                        .child(div().text_size(px(11.0)).text_color(theme.text_muted).child("OpenPGP 公钥指纹"))
                        .child(mono_text(theme).text_size(px(11.5)).font_weight(FontWeight::SEMIBOLD).text_color(theme.text).child(fp_display))
                        .when(!uid_display.is_empty(), |d| {
                            let line = if alg_display.is_empty() {
                                format!("UID：{uid_display}")
                            } else {
                                format!("UID：{uid_display}（{alg_display}）")
                            };
                            d.child(div().text_size(px(11.0)).text_color(theme.text_muted).child(line))
                        }),
                )
                .child(
                    div().flex_1().min_w(px(220.0)).flex().flex_col().gap(px(4.0))
                        .child(div().text_size(px(11.0)).text_color(theme.text_muted).child("磁盘密文与内存缓冲"))
                        .child(mono_text(theme).text_size(px(12.0)).font_weight(FontWeight::SEMIBOLD).text_color(theme.text)
                            .child(format!("{disk_files} 个密文文件 · {}", format_byte_size(disk_bytes))))
                        .child(div().text_size(px(11.0)).text_color(theme.text_muted).child(format!(
                            "内存待落盘 {buf_records} 条（{buf_kib:.1} KiB） · 敏感词已拦截 {blocked_total} 条"
                        ))),
                ),
        )
        .when_some(last_error, |d, err| {
            d.child(
                div().w_full().p(px(10.0)).rounded(theme.radius.sm).bg(theme.error_bg)
                    .border_1().border_color(theme.error.opacity(0.4)).flex().items_start().gap(px(8.0))
                    .child(icon(IconName::AlertTriangle, px(14.0), theme.error))
                    .child(div().flex_1().min_w_0().text_size(px(11.5)).text_color(theme.error).child(format!("最近加密或写入异常：{err}"))),
            )
        });

    let max_mib = cfg.max_disk_mib.clamp(16, 4096);
    let (sh_dec_mib, sh_inc_mib) = (cx.entity().clone(), cx.entity().clone());
    let quota_row = div()
        .w_full().min_w_0().py(px(12.0)).border_t_1().border_color(theme.border_subtle)
        .flex().flex_wrap().items_center().justify_between().gap(px(12.0))
        .child(
            div().flex_1().min_w(px(220.0)).flex().flex_col().gap(px(2.0))
                .child(div().text_size(px(13.0)).font_weight(FontWeight::MEDIUM).text_color(theme.text).child("密文目录磁盘配额上限"))
                .child(div().text_size(px(11.5)).text_color(theme.text_muted).child("达到配额后自动按时间先后淘汰最早的 .jsonl.pgp 分片（范围 16–4096 MiB，步进 16）")),
        )
        .child(slider_row(
            "trace-max-disk",
            format!("{max_mib} MiB"),
            ((max_mib.saturating_sub(16)) as f32 / (4096.0 - 16.0)).clamp(0.0, 1.0),
            online && max_mib > 16,
            online && max_mib < 4096,
            theme,
            move |_w, cx| sh_dec_mib.update(cx, |s, cx| {
                s.controller().dispatch_ext(StudioActionExt::PatchTraceCapture(TraceCaptureConfigPatch {
                    max_disk_mib: Some(max_mib.saturating_sub(16).max(16)),
                    ..Default::default()
                }));
                cx.notify();
            }),
            move |_w, cx| sh_inc_mib.update(cx, |s, cx| {
                s.controller().dispatch_ext(StudioActionExt::PatchTraceCapture(TraceCaptureConfigPatch {
                    max_disk_mib: Some((max_mib + 16).min(4096)),
                    ..Default::default()
                }));
                cx.notify();
            }),
        ));

    let record_mid = cfg.record_intermediate_composes;
    let intermediate_row = div()
        .w_full().min_w_0().py(px(12.0)).border_t_1().border_color(theme.border_subtle)
        .flex().items_center().justify_between().gap(px(12.0))
        .child(
            div().flex_1().min_w_0().flex().flex_col().gap(px(2.0))
                .child(div().text_size(px(13.0)).font_weight(FontWeight::MEDIUM).text_color(theme.text).child("记录每击键中间候选快照"))
                .child(div().text_size(px(11.5)).text_color(theme.text_muted).child("默认关闭，仅记录每轮提交或中止时的完整上下文与候选；开启后会额外保存中间击键步骤（密文体积将显著增大）")),
        )
        .child(
            toggle_switch("trace-record-intermediate", record_mid, !online, theme).on_click(
                cx.listener(move |this, _ev, _w, cx| {
                    if online {
                        this.controller().dispatch_ext(StudioActionExt::PatchTraceCapture(
                            TraceCaptureConfigPatch {
                                record_intermediate_composes: Some(!record_mid),
                                ..Default::default()
                            },
                        ));
                        cx.notify();
                    }
                }),
            ),
        );

    let actions_row = div()
        .w_full().min_w_0().py(px(12.0)).border_t_1().border_color(theme.border_subtle)
        .flex().flex_wrap().items_center().justify_between().gap(px(10.0))
        .child(
            div().flex().flex_wrap().items_center().gap(px(8.0))
                .child(
                    button_with_icon("trace-flush-now", IconName::Zap, "立即加密落盘", ButtonVariant::Secondary, theme)
                        .h(px(30.0)).text_size(px(12.0))
                        .when(!online || !trace_active, |b| b.opacity(0.45))
                        .when(online && trace_active, |b| b.on_click(cx.listener(|this, _ev, _w, cx| {
                            this.controller().dispatch_ext(StudioActionExt::FlushTraceNow);
                            cx.notify();
                        }))),
                )
                .child(
                    button_with_icon("trace-open-dir", IconName::AppWindow, "打开密文目录", ButtonVariant::Secondary, theme)
                        .h(px(30.0)).text_size(px(12.0))
                        .when(!online, |b| b.opacity(0.45))
                        .when(online, |b| b.on_click(cx.listener(|this, _ev, _w, cx| {
                            this.controller().dispatch_ext(StudioActionExt::OpenTraceDir);
                            cx.notify();
                        }))),
                ),
        )
        .child(
            button_with_icon("trace-clear-all", IconName::Trash, "一键彻底删除全部密文", ButtonVariant::Danger, theme)
                .h(px(30.0)).text_size(px(12.0))
                .when(!online, |b| b.opacity(0.45))
                .when(online, |b| b.on_click(cx.listener(|_this, _ev, _w, cx| {
                    cx.global_mut::<PreferencesViewState>().trace_clear_modal_open = true;
                    cx.notify();
                }))),
        );

    let content = div()
        .w_full().min_w_0().flex().flex_col()
        .child(master_row)
        .child(status_block)
        .child(render_keywords_editor(online, &cfg.blocked_keywords, show_plaintext, kw_input, &kw_error, theme, cx))
        .child(quota_row)
        .child(intermediate_row)
        .child(actions_row)
        .child(render_decrypt_guide(decrypt_open, copied_decrypt, decrypt_cmd, theme, cx));

    let tone = if trace_active {
        CardTone::Danger
    } else if trace_paused {
        CardTone::Warning
    } else {
        CardTone::Default
    };
    let shell_toggle = cx.entity().clone();
    disclosure_section_toned(
        "pref-trace-capture-disclosure",
        Some(IconName::Shield),
        "高危开发者选项：加密输入诊断语料采集（OpenPGP）",
        Some("默认关闭 · 仅本地 OpenPGP 公钥加密落盘 · 支持敏感词拦截与一键彻底删除".into()),
        Some(status_badge(badge_label, badge_tone, trace_active, theme).into_any_element()),
        tone,
        expanded,
        theme,
        move |_w, cx| {
            shell_toggle.update(cx, |_s, cx| {
                let st = cx.global_mut::<PreferencesViewState>();
                let next = !st.trace_expanded.unwrap_or(trace_enabled);
                st.trace_expanded = Some(next);
                cx.notify();
            });
        },
        content.into_any_element(),
    )
}
