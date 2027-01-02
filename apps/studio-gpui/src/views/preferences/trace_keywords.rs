//! OpenPGP 诊断采集的隐私敏感词掩码编辑器与本地 GPG 批量解密参考命令面板。

use std::time::Duration;

use gpui::{
    ClipboardItem, Context, Div, ElementId, Entity, FontWeight, InteractiveElement, ParentElement,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder, px,
};
use otoha_fluent_widgets::{
    ButtonVariant, FluentTextInput, FluentTheme, IconName, button_with_icon, icon, icon_button,
    mono_text, sunken_well,
};

use crate::data::{StudioActionExt, TraceCaptureConfigPatch, mask_keyword};
use crate::shell::StudioAppShell;

use super::state::PreferencesViewState;
use super::trace_actions::submit_trace_keyword;

/// 渲染隐私敏感词掩码列表编辑器（`FluentTextInput::with_masked` + 掩码芯片 + 校验反馈）。
pub(super) fn render_keywords_editor(
    online: bool,
    keywords: &[String],
    show_plaintext: bool,
    kw_input: Entity<FluentTextInput>,
    kw_error: &str,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let can_add = online && !kw_input.read(cx).text().trim().is_empty();
    let input_for_toggle = kw_input.clone();

    let mut chips = div().w_full().min_w_0().flex().flex_wrap().gap(px(6.0));
    for (idx, kw) in keywords.iter().enumerate() {
        let mut next = keywords.to_vec();
        next.remove(idx);
        let label = if show_plaintext { kw.clone() } else { mask_keyword(kw) };
        chips = chips.child(
            div()
                .h(px(26.0))
                .pl(px(10.0))
                .pr(px(4.0))
                .rounded(px(999.0))
                .bg(theme.bg_panel)
                .border_1()
                .border_color(theme.border)
                .flex()
                .items_center()
                .gap(px(4.0))
                .child(mono_text(theme).text_size(px(11.5)).text_color(theme.text).child(label))
                .child(
                    icon_button(format!("trace-kw-rm-{idx}"), IconName::X, ButtonVariant::Ghost, theme)
                        .size(px(20.0))
                        .when(!online, |b| b.opacity(0.45))
                        .when(online, |b| {
                            b.on_click(cx.listener(move |this, _ev, _w, cx| {
                                this.controller().dispatch_ext(StudioActionExt::PatchTraceCapture(
                                    TraceCaptureConfigPatch {
                                        blocked_keywords: Some(next.clone()),
                                        ..Default::default()
                                    },
                                ));
                                cx.notify();
                            }))
                        }),
                ),
        );
    }

    div()
        .w_full().min_w_0().py(px(12.0)).border_t_1().border_color(theme.border_subtle)
        .flex().flex_col().gap(px(8.0))
        .child(
            div().w_full().flex().flex_wrap().items_center().justify_between().gap(px(8.0))
                .child(
                    div().flex_1().min_w(px(220.0)).flex().flex_col().gap(px(2.0))
                        .child(div().text_size(px(13.0)).font_weight(FontWeight::MEDIUM).text_color(theme.text)
                            .child(format!("隐私敏感词拦截列表（{} / 256）", keywords.len())))
                        .child(div().text_size(px(11.5)).text_color(theme.text_muted).child(
                            "只要单轮即将落盘数据中的任意人类可读字段包含任一敏感词，整条记录将被立即丢弃且绝不写入磁盘（中文精确包含，英文忽略大小写）",
                        )),
                )
                .child(
                    button_with_icon(
                        "trace-toggle-plaintext",
                        if show_plaintext { IconName::EyeOff } else { IconName::Info },
                        if show_plaintext { "隐藏明文" } else { "显示明文" },
                        ButtonVariant::Secondary,
                        theme,
                    )
                    .h(px(28.0))
                    .text_size(px(11.5))
                    .on_click(cx.listener(move |_this, _ev, _w, cx| {
                        let next = {
                            let st = cx.global_mut::<PreferencesViewState>();
                            st.trace_show_plaintext = !st.trace_show_plaintext;
                            st.trace_show_plaintext
                        };
                        input_for_toggle.update(cx, |i, cx| i.set_masked(!next, cx));
                        cx.notify();
                    })),
                ),
        )
        .when(!keywords.is_empty(), |d| d.child(chips))
        .child(
            div().w_full().max_w(px(480.0)).flex().items_center().gap(px(8.0))
                .child(div().flex_1().min_w(px(200.0)).child(kw_input))
                .child(
                    button_with_icon("trace-add-kw", IconName::Plus, "添加拦截词", ButtonVariant::Secondary, theme)
                        .h(px(30.0))
                        .when(!can_add, |b| b.opacity(0.45))
                        .when(can_add, |b| b.on_click(cx.listener(|this, _ev, _w, cx| {
                            submit_trace_keyword(this, cx);
                        }))),
                ),
        )
        .when(!kw_error.is_empty(), |d| {
            d.child(div().text_size(px(11.5)).text_color(theme.error).child(kw_error.to_owned()))
        })
}

/// 渲染可折叠本地 GPG 批量解密参考命令与一键复制按钮。
pub(super) fn render_decrypt_guide(
    open: bool,
    copied: bool,
    decrypt_cmd: String,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let cmd_for_copy = decrypt_cmd.clone();
    div()
        .w_full().min_w_0().pt(px(10.0)).border_t_1().border_color(theme.border_subtle)
        .flex().flex_col().gap(px(8.0))
        .child(
            div()
                .id(ElementId::Name("trace-decrypt-guide-toggle".into()))
                .w_full().flex().items_center().justify_between().gap(px(8.0)).cursor_pointer()
                .on_click(cx.listener(|_this, _ev, _w, cx| {
                    let st = cx.global_mut::<PreferencesViewState>();
                    st.trace_decrypt_guide_open = !st.trace_decrypt_guide_open;
                    cx.notify();
                }))
                .child(
                    div().flex().items_center().gap(px(6.0))
                        .child(icon(if open { IconName::ChevronDown } else { IconName::Terminal }, px(14.0), theme.text_secondary))
                        .child(div().text_size(px(12.0)).font_weight(FontWeight::MEDIUM).text_color(theme.text_secondary)
                            .child("本地 GPG 批量解密参考命令（Otoha 绝不提供解密功能，请仅在可信环境使用您的私钥解密）")),
                ),
        )
        .when(open, |d| {
            d.child(
                sunken_well(theme)
                    .w_full().flex().flex_col().gap(px(8.0))
                    .child(
                        div().w_full().flex().flex_wrap().items_center().justify_between().gap(px(8.0))
                            .child(div().text_size(px(11.0)).text_color(theme.text_muted)
                                .child("请妥善保管您的私钥；私钥丢失将无法解开任何已加密的 .jsonl.pgp 文件。"))
                            .child(
                                button_with_icon(
                                    "trace-copy-decrypt-cmd",
                                    if copied { IconName::Check } else { IconName::Copy },
                                    if copied { "已复制" } else { "复制命令" },
                                    ButtonVariant::Secondary,
                                    theme,
                                )
                                .h(px(26.0))
                                .text_size(px(11.0))
                                .on_click(cx.listener(move |_this, _ev, _w, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(cmd_for_copy.clone()));
                                    let seq = {
                                        let st = cx.global_mut::<PreferencesViewState>();
                                        st.trace_copied_decrypt = true;
                                        st.trace_copy_seq = st.trace_copy_seq.wrapping_add(1);
                                        st.trace_copy_seq
                                    };
                                    let task = cx.spawn(async move |this, cx| {
                                        cx.background_executor().timer(Duration::from_millis(1800)).await;
                                        let _ = this.update(cx, |_s, cx| {
                                            let st = cx.global_mut::<PreferencesViewState>();
                                            if st.trace_copy_seq == seq {
                                                st.trace_copied_decrypt = false;
                                                cx.notify();
                                            }
                                        });
                                    });
                                    cx.global_mut::<PreferencesViewState>().trace_copy_task = Some(task);
                                    cx.notify();
                                })),
                            ),
                    )
                    .child(
                        div().w_full().p(px(10.0)).rounded(theme.radius.xs).bg(theme.bg_panel)
                            .border_1().border_color(theme.border)
                            .child(mono_text(theme).text_size(px(11.0)).text_color(theme.text).child(decrypt_cmd)),
                    ),
            )
        })
}
