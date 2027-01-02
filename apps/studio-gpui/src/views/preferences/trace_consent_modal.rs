//! 高危加密输入诊断语料采集两步 10 秒倒计时授权弹窗（1:1 对齐 `TraceCaptureConsentModal.vue`）。
//!
//! 本文件负责弹窗外壳、两步页脚状态机及第 1 步公钥粘贴/本地导入与校验结果卡；
//! GPG 生成参考指引与第 2 步清单/红危警示/双复选框位于 `trace_consent_steps.rs`。

use gpui::{
    AnyElement, Context, Div, ElementId, Entity, FocusHandle, FontWeight, InteractiveElement,
    IntoElement, KeyDownEvent, ParentElement, StatefulInteractiveElement, Styled, div,
    prelude::FluentBuilder, px,
};
use otoha_fluent_widgets::{
    ButtonVariant, FluentTextInput, FluentTheme, IconName, ModalOptions, button, button_with_icon,
    icon, modal_dialog_with_options, mono_text, sunken_well,
};

use crate::data::{
    StudioActionExt, TRACE_CONSENT_MANIFEST_VERSION, TraceKeyInfo, format_fingerprint_grouped,
};
use crate::shell::{StudioAppShell, lock_overlay_scroll};

use super::state::PreferencesViewState;
use super::trace_actions::{
    now_rfc3339_utc, start_consent_countdown, stop_consent_countdown, validate_key_file,
    validate_pasted_key,
};
use super::trace_consent_steps::{render_gpg_keygen_guide, render_step2_body};

/// 渲染 `TraceCaptureConsentModal` 两步 10 秒授权弹窗。
pub(super) fn render_trace_consent_modal(
    online: bool,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let (
        step, key_raw, validating, key_error, validated_key, gpg_guide_open, copied_gpg, remaining,
        checked_manifest, checked_private_key, saving, keyfile_input, key_focus,
    ) = {
        let st = cx.global::<PreferencesViewState>();
        (
            st.consent_step,
            st.consent_key_raw.clone(),
            st.consent_validating,
            st.consent_key_error.clone(),
            st.consent_validated_key.clone(),
            st.consent_gpg_guide_open,
            st.consent_copied_gpg,
            st.consent_remaining_secs,
            st.consent_checked_manifest,
            st.consent_checked_private_key,
            st.consent_saving,
            st.trace_keyfile_input.clone(),
            st.trace_key_focus.clone(),
        )
    };

    let subtitle = if step == 1 {
        "第 1 / 2 步：导入并校验您的 OpenPGP 公钥（Otoha 绝不接触私钥）"
    } else {
        "第 2 / 2 步：逐条阅读采集数据清单与私钥保管警告，并等待 10 秒确认"
    };

    let body: AnyElement = if step == 1 {
        render_step1_body(
            online,
            &key_raw,
            validating,
            &key_error,
            validated_key.as_ref(),
            gpg_guide_open,
            copied_gpg,
            keyfile_input,
            key_focus,
            theme,
            cx,
        )
    } else {
        render_step2_body(validated_key.as_ref(), checked_manifest, checked_private_key, theme, cx)
    };

    let can_next = step == 1 && validated_key.is_some() && !validating;
    let can_confirm = step == 2
        && online
        && validated_key.is_some()
        && remaining == 0
        && checked_manifest
        && checked_private_key
        && !saving;
    let key_for_confirm = validated_key.clone();

    let status_hint = if step == 2 && remaining > 0 {
        div().text_size(px(11.5)).font_weight(FontWeight::SEMIBOLD).text_color(theme.error)
            .child(format!("高危确认倒计时：请继续阅读 {remaining} 秒…"))
    } else if step == 2 {
        div().text_size(px(11.5)).text_color(theme.text_secondary)
            .child("倒计时已完成，勾选两项确认后即可启用")
    } else {
        div().text_size(px(11.5)).text_color(theme.text_muted)
            .child("仅验证公钥指纹与加密能力，绝不写入私钥")
    };

    let confirm_label = if saving {
        "正在启用…".to_owned()
    } else if remaining > 0 {
        format!("请阅读并等待 ({remaining}s)")
    } else {
        "确认启用加密采集".to_owned()
    };

    let footer = div()
        .w_full().flex().flex_wrap().items_center().justify_between().gap(px(10.0))
        .child(status_hint)
        .child(
            div().flex().items_center().gap(px(8.0))
                .when(step == 2, |d| {
                    d.child(
                        button("consent-back-step1", "返回修改公钥", ButtonVariant::Secondary, theme)
                            .when(saving, |b| b.opacity(0.45))
                            .when(!saving, |b| b.on_click(cx.listener(|_this, _ev, _w, cx| {
                                stop_consent_countdown(cx);
                                let st = cx.global_mut::<PreferencesViewState>();
                                st.consent_step = 1;
                                st.consent_checked_manifest = false;
                                st.consent_checked_private_key = false;
                                cx.notify();
                            }))),
                    )
                })
                .child(
                    button("consent-cancel", "取消", ButtonVariant::Secondary, theme)
                        .when(saving, |b| b.opacity(0.45))
                        .when(!saving, |b| b.on_click(cx.listener(|_this, _ev, _w, cx| {
                            stop_consent_countdown(cx);
                            cx.global_mut::<PreferencesViewState>().consent_open = false;
                            cx.notify();
                        }))),
                )
                .when(step == 1, |d| {
                    d.child(
                        button("consent-next-step2", "下一步：阅读采集清单", ButtonVariant::Primary, theme)
                            .when(!can_next, |b| b.opacity(0.45))
                            .when(can_next, |b| b.on_click(cx.listener(|_this, _ev, _w, cx| {
                                {
                                    let st = cx.global_mut::<PreferencesViewState>();
                                    st.consent_step = 2;
                                    st.consent_checked_manifest = false;
                                    st.consent_checked_private_key = false;
                                }
                                start_consent_countdown(cx);
                                cx.notify();
                            }))),
                    )
                })
                .when(step == 2, |d| {
                    d.child(
                        button("consent-confirm-enable", confirm_label, ButtonVariant::Danger, theme)
                            .when(!can_confirm, |b| b.opacity(0.45))
                            .when(can_confirm, |b| b.on_click(cx.listener(move |this, _ev, _w, cx| {
                                let Some(info) = key_for_confirm.as_ref() else { return; };
                                cx.global_mut::<PreferencesViewState>().consent_saving = true;
                                this.controller().dispatch_ext(StudioActionExt::EnableTraceCapture {
                                    recipient_public_key: info.armored_public_key.clone(),
                                    consented_at: now_rfc3339_utc(),
                                    consent_manifest_version: TRACE_CONSENT_MANIFEST_VERSION,
                                });
                                stop_consent_countdown(cx);
                                let st = cx.global_mut::<PreferencesViewState>();
                                st.consent_saving = false;
                                st.consent_open = false;
                                st.trace_expanded = Some(true);
                                cx.notify();
                            }))),
                    )
                }),
        )
        .into_any_element();

    let entity = cx.entity().clone();
    lock_overlay_scroll(modal_dialog_with_options(
        "pref-trace-consent-modal",
        "高危开发者功能：开启本地 OpenPGP 加密输入诊断语料采集",
        Some(subtitle.into()),
        body,
        Some(footer),
        ModalOptions::default()
            .with_max_w(px(640.0))
            .with_dismissible(!saving)
            .with_close_button(!saving),
        theme,
        move |_w, cx| {
            entity.update(cx, |_s, cx| {
                if !cx.global::<PreferencesViewState>().consent_saving {
                    stop_consent_countdown(cx);
                    cx.global_mut::<PreferencesViewState>().consent_open = false;
                    cx.notify();
                }
            });
        },
    ))
}

#[allow(clippy::too_many_arguments)]
fn render_step1_body(
    online: bool,
    key_raw: &str,
    validating: bool,
    key_error: &str,
    validated_key: Option<&TraceKeyInfo>,
    gpg_guide_open: bool,
    copied_gpg: bool,
    keyfile_input: Entity<FluentTextInput>,
    key_focus: FocusHandle,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> AnyElement {
    let has_key_text = !key_raw.trim().is_empty();
    let has_file_path = !keyfile_input.read(cx).text().trim().is_empty();
    let key_preview = if has_key_text {
        key_raw.to_owned()
    } else {
        "-----BEGIN PGP PUBLIC KEY BLOCK-----\n点击此处后按 Ctrl+V，或点击上方「从剪贴板粘贴」\n-----END PGP PUBLIC KEY BLOCK-----".to_owned()
    };

    let focus_click = key_focus.clone();
    let key_box = div()
        .id(ElementId::Name("consent-key-paste-box".into()))
        .track_focus(&key_focus)
        .w_full().min_w_0().h(px(116.0)).overflow_y_scroll().p(px(10.0))
        .rounded(theme.radius.sm).bg(theme.bg_sunken).border_1().border_color(theme.border_strong)
        .cursor_text()
        .on_click(cx.listener(move |_this, _ev, window, cx| window.focus(&focus_click, cx)))
        .on_key_down(cx.listener(|_this, ev: &KeyDownEvent, _w, cx| {
            let mods = ev.keystroke.modifiers;
            if (mods.control || mods.platform)
                && ev.keystroke.key.as_str() == "v"
                && let Some(text) = cx.read_from_clipboard().and_then(|c| c.text())
            {
                let st = cx.global_mut::<PreferencesViewState>();
                st.consent_key_raw = text;
                st.consent_validated_key = None;
                st.consent_key_error.clear();
                cx.notify();
            }
        }))
        .child(mono_text(theme).text_size(px(11.0)).text_color(if has_key_text { theme.text } else { theme.text_muted }).child(key_preview));

    let verified_card = validated_key.map(|info| {
        div()
            .w_full().p(px(12.0)).rounded(theme.radius.sm).bg(theme.primary_bg)
            .border_1().border_color(theme.primary.opacity(0.4)).flex().flex_col().gap(px(5.0))
            .child(
                div().flex().items_center().gap(px(6.0))
                    .child(icon(IconName::Check, px(14.0), theme.primary))
                    .child(div().text_size(px(12.0)).font_weight(FontWeight::SEMIBOLD).text_color(theme.primary).child("公钥校验通过（可用于加密）")),
            )
            .child(kv_line("指纹：", format_fingerprint_grouped(&info.fingerprint), true, theme))
            .child(kv_line("User ID：", if info.primary_uid.is_empty() { "（无 UID）".to_owned() } else { info.primary_uid.clone() }, false, theme))
            .child(kv_line("加密子钥：", info.encryption_subkey_alg.clone(), true, theme))
            .child(kv_line("到期时间：", info.expires_at.clone().unwrap_or_else(|| "无固定到期时间".to_owned()), false, theme))
    });

    div()
        .id(ElementId::Name("consent-step1-scroll".into()))
        .w_full().min_w_0().max_h(px(430.0)).overflow_y_scroll().flex().flex_col().gap(px(12.0))
        .child(sunken_well(theme).text_size(px(12.0)).text_color(theme.text).child(
            "所有诊断记录仅在内存中暂存，落盘前使用您提供的 OpenPGP 公钥实时加密为 .jsonl.pgp 文件。Otoha 全栈不生成、不保存也不接触您的私钥，切勿粘贴私钥块。",
        ))
        .child(
            div().w_full().flex().flex_wrap().items_center().justify_between().gap(px(8.0))
                .child(div().text_size(px(12.0)).font_weight(FontWeight::SEMIBOLD).text_color(theme.text).child("OpenPGP 公钥（ASCII Armored 或本地路径导入）"))
                .child(
                    div().flex().items_center().gap(px(6.0))
                        .child(
                            button_with_icon("consent-paste-key", IconName::Copy, "从剪贴板粘贴", ButtonVariant::Secondary, theme)
                                .h(px(28.0)).text_size(px(11.5))
                                .on_click(cx.listener(|_this, _ev, _w, cx| {
                                    if let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()) {
                                        let st = cx.global_mut::<PreferencesViewState>();
                                        st.consent_key_raw = text;
                                        st.consent_validated_key = None;
                                        st.consent_key_error.clear();
                                        cx.notify();
                                    }
                                })),
                        )
                        .when(has_key_text, |d| {
                            d.child(
                                button("consent-clear-key", "清空", ButtonVariant::Ghost, theme)
                                    .h(px(28.0)).text_size(px(11.5))
                                    .on_click(cx.listener(|_this, _ev, _w, cx| {
                                        let st = cx.global_mut::<PreferencesViewState>();
                                        st.consent_key_raw.clear();
                                        st.consent_validated_key = None;
                                        st.consent_key_error.clear();
                                        cx.notify();
                                    })),
                            )
                        })
                        .child(
                            button_with_icon("consent-validate-key", IconName::Lock, if validating { "校验中…" } else { "校验公钥" }, ButtonVariant::Primary, theme)
                                .h(px(28.0)).text_size(px(11.5))
                                .when(!online || validating || !has_key_text, |b| b.opacity(0.45))
                                .when(online && !validating && has_key_text, |b| b.on_click(cx.listener(|this, _ev, _w, cx| validate_pasted_key(this, cx)))),
                        ),
                ),
        )
        .child(key_box)
        .child(
            div().w_full().flex().items_center().gap(px(8.0))
                .child(div().flex_1().min_w(px(200.0)).child(keyfile_input))
                .child(
                    button("consent-import-file", "导入 .asc/.pub/.gpg", ButtonVariant::Secondary, theme)
                        .h(px(30.0)).text_size(px(11.5))
                        .when(!online || validating || !has_file_path, |b| b.opacity(0.45))
                        .when(online && !validating && has_file_path, |b| b.on_click(cx.listener(|this, _ev, _w, cx| validate_key_file(this, cx)))),
                ),
        )
        .when(!key_error.is_empty(), |d| {
            d.child(
                div().w_full().p(px(10.0)).rounded(theme.radius.sm).bg(theme.error_bg)
                    .border_1().border_color(theme.error.opacity(0.45)).flex().items_start().gap(px(8.0))
                    .child(icon(IconName::AlertTriangle, px(14.0), theme.error))
                    .child(div().flex_1().min_w_0().text_size(px(11.5)).text_color(theme.error).child(key_error.to_owned())),
            )
        })
        .when_some(verified_card, |d, card| d.child(card))
        .child(render_gpg_keygen_guide(gpg_guide_open, copied_gpg, theme, cx))
        .into_any_element()
}

fn kv_line(label: &'static str, value: String, mono: bool, theme: &FluentTheme) -> Div {
    let val_el = if mono {
        mono_text(theme).flex_1().min_w_0().text_size(px(11.0)).font_weight(FontWeight::SEMIBOLD).text_color(theme.text).child(value)
    } else {
        div().flex_1().min_w_0().text_size(px(11.0)).text_color(theme.text).child(value)
    };
    div().w_full().flex().items_start().gap(px(6.0))
        .child(div().w(px(68.0)).flex_shrink_0().text_size(px(11.0)).text_color(theme.text_muted).child(label))
        .child(val_el)
}
