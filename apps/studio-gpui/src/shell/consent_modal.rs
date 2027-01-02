//! 首次启动联网与匿名活跃度统计显式授权弹窗（`ConsentDialog`）。
//!
//! 1:1 对齐旧版 `ConsentDialog.vue`：
//! - 严格遵循「先显式授权、后联网」隐私边界（不可通过遮罩或 `Esc` 绕过）；
//! - 提供 3 项开关（检查更新与官方公告 / 自动更新推荐模型 / 匿名活跃统计）联动门控；
//! - 支持折叠展开查看匿名心跳严格 6 字段 JSON 载荷，并以 `SubmitUpdateConsentFull` 提交。

use gpui::{
    Context, Div, FontWeight, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, px,
};
use otoha_fluent_widgets::{
    ButtonVariant, FluentTheme, IconName, ModalOptions, button, icon, modal_dialog_with_options,
    mono_text, sunken_well, toggle_switch,
};

use crate::data::StudioActionExt;
use crate::shell::{StudioAppShell, lock_overlay_scroll};

/// 首次联网授权弹窗草稿状态。
#[derive(Debug, Clone, Copy)]
pub(super) struct ConsentDraft {
    pub(super) allow_updates: bool,
    pub(super) auto_update_model: bool,
    pub(super) allow_telemetry: bool,
    pub(super) show_fields: bool,
}

impl Default for ConsentDraft {
    fn default() -> Self {
        Self {
            allow_updates: true,
            auto_update_model: true,
            allow_telemetry: false,
            show_fields: false,
        }
    }
}

/// 渲染首次运行显式联网授权弹窗。
pub(super) fn render(
    shell: &StudioAppShell,
    theme: &FluentTheme,
    cx: &mut Context<StudioAppShell>,
) -> Div {
    let draft = shell.consent_draft();
    let closing = shell.consent_transition().is_closing();
    let generation = shell.consent_transition().generation();
    let busy = shell.controller().is_busy();
    let (can_auto_update_app, model_ready) = shell.controller().with_state(|s| {
        (s.snapshot.updater_ext.can_auto_update_app, s.snapshot.model_ready)
    });

    let update_desc = if can_auto_update_app {
        "获取经签名校验的新版程序与模型目录，零设备标识"
    } else {
        "仅提醒新版程序与模型目录，不修改系统包，零设备标识"
    };

    let mut body = div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(
            div()
                .w_full()
                .px(px(12.0))
                .py(px(10.0))
                .rounded(theme.radius.md)
                .bg(theme.signal_bg)
                .border_1()
                .border_color(theme.signal.opacity(0.28))
                .text_size(px(12.0))
                .text_color(theme.text)
                .child("核心打字推理库与输入法前端本身永不联网，也不会采集任何输入的文字。以下开关仅控制守护进程内独立隔离的更新模块（otoha-updater）的更新检测与可选统计。"),
        );

    if !model_ready {
        body = body.child(
            div()
                .w_full()
                .px(px(12.0))
                .py(px(10.0))
                .rounded(theme.radius.md)
                .bg(theme.primary_bg)
                .border_1()
                .border_color(theme.primary.opacity(0.28))
                .text_size(px(12.0))
                .text_color(theme.text)
                .child("检测到本地尚未安装神经模型包（.omp）。保持前两项开启并点击确认，将立即从签名官方源下载并激活推荐模型；若选择完全离线，稍后也可导入本地模型文件。"),
        );
    }

    let toggles_box = sunken_well(theme)
        .w_full()
        .p(px(0.0))
        .flex()
        .flex_col()
        .overflow_hidden()
        .child(consent_toggle_row(
            "consent-updates-sw",
            "检查更新与官方公告",
            update_desc,
            draft.allow_updates,
            busy,
            false,
            theme,
            cx.listener(|this, _ev, _w, cx| this.toggle_consent_updates(cx)),
        ))
        .child(consent_toggle_row(
            "consent-auto-model-sw",
            "自动更新推荐模型",
            "发现兼容新版模型后后台下载校验并切换，旧版保留可一键回滚",
            draft.auto_update_model,
            busy || !draft.allow_updates,
            true,
            theme,
            cx.listener(|this, _ev, _w, cx| this.toggle_consent_auto_model(cx)),
        ))
        .child(consent_toggle_row(
            "consent-telemetry-sw",
            "匿名活跃统计（可选）",
            "每日至多上报 1 次可重置随机 ID 与版本信息，不记录 IP",
            draft.allow_telemetry,
            busy || !draft.allow_updates,
            true,
            theme,
            cx.listener(|this, _ev, _w, cx| this.toggle_consent_telemetry(cx)),
        ));

    body = body.child(toggles_box);

    let hover_fg = theme.primary;
    let fields_trigger = div()
        .id("consent-toggle-fields")
        .flex()
        .items_center()
        .gap(px(6.0))
        .cursor_pointer()
        .text_size(px(12.0))
        .text_color(theme.text_muted)
        .hover(move |s| s.text_color(hover_fg))
        .on_click(cx.listener(|this, _ev, _w, cx| this.toggle_consent_fields(cx)))
        .child(icon(IconName::ChevronDown, px(13.0), theme.text_muted))
        .child("查看匿名统计仅上报的 6 项字段");

    body = body.child(fields_trigger);

    if draft.show_fields {
        let preview = format!(
            "{{\n  \"client_id\": \"<本地可重置随机 UUID>\",\n  \"os\": \"linux\",\n  \"arch\": \"x86_64 | aarch64\",\n  \"app_version\": \"{}\",\n  \"model_id\": \"otoha-v2-flash-1217-w4dec-i8\",\n  \"channel\": \"stable\"\n}}",
            env!("OTOHA_BUILD_VERSION")
        );
        body = body.child(
            sunken_well(theme)
                .w_full()
                .p(px(10.0))
                .child(mono_text(theme).text_size(px(11.0)).text_color(theme.text_secondary).child(preview)),
        );
    }

    let footer = div()
        .flex()
        .items_center()
        .gap(px(8.0))
        .child(
            button("consent-offline-btn", "保持完全离线", ButtonVariant::Secondary, theme)
                .on_click(cx.listener(move |this, _ev, _w, cx| {
                    if !busy {
                        this.submit_consent_choice(false, false, false, cx);
                    }
                })),
        )
        .child(
            button(
                "consent-confirm-btn",
                if busy { "保存中…" } else { "确认" },
                ButtonVariant::Primary,
                theme,
            )
            .on_click(cx.listener(move |this, _ev, _w, cx| {
                if !busy {
                    let d = this.consent_draft();
                    this.submit_consent_choice(
                        d.allow_updates,
                        d.allow_updates && d.allow_telemetry,
                        d.allow_updates && d.auto_update_model,
                        cx,
                    );
                }
            })),
        )
        .into_any_element();

    let opts = ModalOptions::default()
        .with_max_w(px(480.0))
        .with_dismissible(false)
        .with_close_button(false)
        .with_transition(closing, generation);

    lock_overlay_scroll(modal_dialog_with_options(
        "otoha-consent-dialog",
        "选择联网与更新偏好",
        Some("随时可在「更新与公告」中修改或切回完全离线模式".into()),
        body.into_any_element(),
        Some(footer),
        opts,
        theme,
        |_w, _cx| {},
    ))
}

#[allow(clippy::too_many_arguments)]
fn consent_toggle_row(
    sw_id: &'static str,
    title: &'static str,
    desc: &'static str,
    checked: bool,
    disabled: bool,
    top_border: bool,
    theme: &FluentTheme,
    on_click: impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static,
) -> Div {
    let mut row = div()
        .w_full()
        .px(px(14.0))
        .py(px(10.0))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .text_size(px(12.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.text)
                        .child(title),
                )
                .child(div().text_size(px(11.0)).text_color(theme.text_muted).child(desc)),
        )
        .child(
            toggle_switch(sw_id, checked, disabled, theme).on_click(move |ev, w, cx| {
                if !disabled {
                    on_click(ev, w, cx);
                }
            }),
        );
    if top_border {
        row = row.border_t_1().border_color(theme.border_subtle);
    }
    row
}

pub(super) fn consent_action(
    allow_updates: bool,
    allow_telemetry: bool,
    auto_update_model: bool,
) -> StudioActionExt {
    StudioActionExt::SubmitUpdateConsentFull {
        allow_updates,
        allow_telemetry,
        auto_update_model,
    }
}
