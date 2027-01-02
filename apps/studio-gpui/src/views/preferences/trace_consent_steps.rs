//! OpenPGP 授权弹窗子块：可折叠 2 条 GPG 密钥生成参考命令与第 2 步清单/警示/双复选框。

use std::time::Duration;

use gpui::{
    AnyElement, ClipboardItem, Context, Div, ElementId, FontWeight, InteractiveElement,
    IntoElement, ParentElement, StatefulInteractiveElement, Styled, div, prelude::FluentBuilder,
    px,
};
use otoha_fluent_widgets::{
    ButtonVariant, FluentTheme, IconName, button_with_icon, icon, mono_text, sunken_well,
};

use crate::data::{TraceKeyInfo, format_fingerprint_grouped};
use crate::shell::StudioAppShell;

use super::state::PreferencesViewState;

const GPG_KEYGEN_SNIPPET: &str = "# 1. 使用系统本机 GPG 生成专属密钥对（请妥善保存私钥与口令）\n\
gpg --quick-generate-key \"Otoha Trace <you@example.com>\" default default never\n\n\
# 2. 仅导出 ASCII Armored 公钥（切勿导出私钥）\n\
gpg --armor --export \"Otoha Trace\" > otoha-trace-pub.asc";

const COLLECTION_MANIFEST: &[&str] = &[
    "输入时间戳（毫秒）、会话编号与回合序号",
    "当前焦点应用程序标识（如窗口进程名 / Bundle ID）",
    "原始拼音或双拼编码、已锁定前缀与预编辑文本",
    "宿主应用周边文本（SurroundingText 光标左侧与右侧窗口，若宿主支持）",
    "前端环形前文缓冲（RingText）仲裁前后内容、草稿状态与仲裁规则",
    "送入模型因果上下文编码器的截取文本、Token 序列与状态复用信息",
    "模型生成的候选列表、神经打分、推理耗时及当前模型与后端标识",
    "用户最终上屏文字、选词下标、Tab 轮换与退格或中止轨迹",
];

const PRIVACY_BOUNDARIES: &[&str] = &[
    "密码框及敏感输入框、隐私直通应用与排除统计应用、纯英文直通输入态绝不采集。",
    "开启「隐私模式（严格无痕 ZDR）」将立即暂停采集并清零内存中未落盘的缓冲数据。",
    "可配置隐私敏感词拦截列表：只要单轮可落盘文本的任意人类可读字段包含任一敏感词，整条记录将被立即丢弃且绝不写入磁盘。",
    "所有操作完全在零网络的本地 otoha-runtime 进程内完成，绝不上传至任何服务器。",
];

/// 渲染第 1 步底部可折叠 GPG 生成与导出参考命令卡片。
pub(super) fn render_gpg_keygen_guide(
    open: bool,
    copied: bool,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    div()
        .w_full().rounded(theme.radius.sm).border_1().border_color(theme.border).bg(theme.bg_sunken)
        .flex().flex_col()
        .child(
            div()
                .id(ElementId::Name("consent-gpg-guide-toggle".into()))
                .px(px(12.0)).py(px(8.0)).flex().items_center().gap(px(6.0)).cursor_pointer()
                .on_click(cx.listener(|_this, _ev, _w, cx| {
                    let st = cx.global_mut::<PreferencesViewState>();
                    st.consent_gpg_guide_open = !st.consent_gpg_guide_open;
                    cx.notify();
                }))
                .child(icon(if open { IconName::ChevronDown } else { IconName::Terminal }, px(14.0), theme.text_secondary))
                .child(div().text_size(px(11.5)).font_weight(FontWeight::MEDIUM).text_color(theme.text_secondary)
                    .child("还没有 OpenPGP 公钥？查看本机 GPG 生成与导出参考命令")),
        )
        .when(open, |d| {
            d.child(
                div().p(px(12.0)).border_t_1().border_color(theme.border_subtle).flex().flex_col().gap(px(8.0))
                    .child(
                        div().flex().items_center().justify_between().gap(px(8.0))
                            .child(div().text_size(px(11.0)).text_color(theme.text_muted)
                                .child("请在系统终端自行生成密钥对，Otoha 不会触碰私钥："))
                            .child(
                                button_with_icon(
                                    "consent-copy-gpg",
                                    if copied { IconName::Check } else { IconName::Copy },
                                    if copied { "已复制" } else { "复制命令" },
                                    ButtonVariant::Secondary,
                                    theme,
                                )
                                .h(px(26.0))
                                .text_size(px(11.0))
                                .on_click(cx.listener(|_this, _ev, _w, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(GPG_KEYGEN_SNIPPET.to_owned()));
                                    let seq = {
                                        let st = cx.global_mut::<PreferencesViewState>();
                                        st.consent_copied_gpg = true;
                                        st.consent_copy_seq = st.consent_copy_seq.wrapping_add(1);
                                        st.consent_copy_seq
                                    };
                                    let task = cx.spawn(async move |this, cx| {
                                        cx.background_executor().timer(Duration::from_millis(1800)).await;
                                        let _ = this.update(cx, |_s, cx| {
                                            let st = cx.global_mut::<PreferencesViewState>();
                                            if st.consent_copy_seq == seq {
                                                st.consent_copied_gpg = false;
                                                cx.notify();
                                            }
                                        });
                                    });
                                    cx.global_mut::<PreferencesViewState>().consent_copy_task = Some(task);
                                    cx.notify();
                                })),
                            ),
                    )
                    .child(
                        div().p(px(10.0)).rounded(theme.radius.xs).bg(theme.bg_panel)
                            .border_1().border_color(theme.border)
                            .child(mono_text(theme).text_size(px(11.0)).text_color(theme.text).child(GPG_KEYGEN_SNIPPET)),
                    ),
            )
        })
}

/// 渲染第 2 步：8 项采集清单、4 条硬隐私边界、红框私钥警示与双复选框。
pub(super) fn render_step2_body(
    validated_key: Option<&TraceKeyInfo>,
    checked_manifest: bool,
    checked_private_key: bool,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> AnyElement {
    let fp = validated_key.map(|k| format_fingerprint_grouped(&k.fingerprint)).unwrap_or_default();
    let uid = validated_key
        .map(|k| k.primary_uid.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("无 UID");

    let mut manifest_list = div().flex().flex_col().gap(px(4.0));
    for (idx, item) in COLLECTION_MANIFEST.iter().enumerate() {
        manifest_list = manifest_list.child(
            div().text_size(px(11.5)).text_color(theme.text_secondary).child(format!("{}. {item}", idx + 1)),
        );
    }

    let mut boundary_list = div().flex().flex_col().gap(px(4.0));
    for item in PRIVACY_BOUNDARIES {
        boundary_list = boundary_list.child(
            div().text_size(px(11.5)).text_color(theme.text_secondary).child(format!("- {item}")),
        );
    }

    div()
        .id(ElementId::Name("consent-step2-scroll".into()))
        .w_full().min_w_0().max_h(px(430.0)).overflow_y_scroll().flex().flex_col().gap(px(12.0))
        .child(
            sunken_well(theme).flex().flex_col().gap(px(6.0))
                .child(div().text_size(px(12.0)).font_weight(FontWeight::SEMIBOLD).text_color(theme.text).child("一、开启后将被加密采集的数据清单（共 8 项）"))
                .child(manifest_list),
        )
        .child(
            div().p(px(12.0)).rounded(theme.radius.sm).bg(theme.bg_panel).border_1().border_color(theme.border)
                .flex().flex_col().gap(px(6.0))
                .child(div().text_size(px(12.0)).font_weight(FontWeight::SEMIBOLD).text_color(theme.text).child("二、硬隐私边界与敏感词拦截"))
                .child(boundary_list),
        )
        .child(
            div().p(px(12.0)).rounded(theme.radius.sm).bg(theme.error_bg).border_1().border_color(theme.error.opacity(0.45))
                .flex().flex_col().gap(px(6.0))
                .child(
                    div().flex().items_center().gap(px(6.0))
                        .child(icon(IconName::AlertTriangle, px(15.0), theme.error))
                        .child(div().text_size(px(12.0)).font_weight(FontWeight::SEMIBOLD).text_color(theme.error).child("三、请务必妥善保管您的 OpenPGP 私钥")),
                )
                .child(div().text_size(px(11.5)).text_color(theme.text_secondary).child(format!(
                    "所有落盘文件将使用指纹 {fp}（{uid}）加密。Otoha 绝不保存或接触您的私钥，仅您本人持有的私钥能够解开这些密文。私钥一旦丢失，所有历史密文将永久无法恢复；私钥若发生泄露，持有者可还原您的历史输入内容。"
                ))),
        )
        .child(consent_checkbox(
            "consent-chk-manifest",
            checked_manifest,
            "我已逐条阅读并充分理解上述 8 项将被采集并加密落盘的隐私数据及排除边界",
            theme,
            cx,
            |st| st.consent_checked_manifest = !st.consent_checked_manifest,
        ))
        .child(consent_checkbox(
            "consent-chk-privkey",
            checked_private_key,
            "我确认已持有该公钥对应的私钥且知晓 Otoha 不保存私钥，将自行妥善保管私钥",
            theme,
            cx,
            |st| st.consent_checked_private_key = !st.consent_checked_private_key,
        ))
        .into_any_element()
}

fn consent_checkbox(
    id: &'static str,
    checked: bool,
    label: &'static str,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
    toggle: fn(&mut PreferencesViewState),
) -> impl IntoElement {
    div()
        .id(ElementId::Name(id.into()))
        .flex().items_start().gap(px(8.0)).cursor_pointer()
        .on_click(cx.listener(move |_this, _ev, _w, cx| {
            toggle(cx.global_mut::<PreferencesViewState>());
            cx.notify();
        }))
        .child(
            div()
                .mt(px(1.0)).size(px(16.0)).flex_shrink_0().rounded(theme.radius.xs)
                .border_1()
                .border_color(if checked { theme.primary } else { theme.border_strong })
                .bg(if checked { theme.primary } else { theme.bg_sunken })
                .flex().items_center().justify_center()
                .when(checked, |d| d.child(icon(IconName::Check, px(12.0), theme.text_on_color))),
        )
        .child(div().flex_1().min_w_0().text_size(px(12.0)).text_color(theme.text).child(label))
}
