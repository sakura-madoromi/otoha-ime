//! 模态对话框与轻提示浮层原语。
//!
//! 从 `settings` 模块拆出的浮层渲染子模块，并由 `settings` 原样重导出：
//! - `modal_dialog`：带半透明遮罩与方向性深投影的居中模态框；
//! - `ToastTone` 与 `toast_banner`：语义圆点 + 高对比度轻提示横幅。

use gpui::{
    AnyElement, App, Div, ElementId, FontWeight, Hsla, InteractiveElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, Window, div, px,
};

use crate::theme::FluentTheme;

/// 轻提示横幅语义色板。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ToastTone {
    /// 常规信息通知。
    #[default]
    Info,
    /// 操作成功通知。
    Signal,
    /// 警示提醒。
    Warning,
    /// 错误或失败反馈。
    Error,
}

/// 构造居中模态对话框浮层（`ModalDialog`）。
///
/// 覆盖整个视口并渲染半透明遮罩；点击遮罩区域调用 `on_backdrop_click`，
/// 对话框主体拦截点击冒泡以避免误关。
pub fn modal_dialog<F>(
    id: impl Into<ElementId>,
    title: impl Into<SharedString>,
    description: Option<SharedString>,
    body: AnyElement,
    footer: Option<AnyElement>,
    theme: &FluentTheme,
    on_backdrop_click: F,
) -> Div
where
    F: Fn(&mut Window, &mut App) + 'static,
{
    let mut header = div().flex().flex_col().gap(px(4.0)).child(
        div()
            .text_size(px(16.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(theme.text)
            .child(title.into()),
    );

    if let Some(desc) = description {
        header = header.child(
            div()
                .text_size(px(12.5))
                .text_color(theme.text_muted)
                .child(desc),
        );
    }

    let mut panel = div()
        .id(ElementId::Name("otoha-modal-panel".into()))
        .w(px(480.0))
        .max_w(px(560.0))
        .bg(theme.bg_panel)
        .rounded(theme.radius.lg)
        .border_1()
        .border_color(theme.border_strong)
        .shadow(theme.modal_shadows())
        .p(px(20.0))
        .flex()
        .flex_col()
        .gap(px(16.0))
        .on_click(|_ev, _window, _cx| {})
        .child(header)
        .child(body);

    if let Some(footer_el) = footer {
        panel = panel.child(
            div()
                .pt(px(12.0))
                .border_t_1()
                .border_color(theme.border_subtle)
                .flex()
                .items_center()
                .justify_end()
                .gap(px(8.0))
                .child(footer_el),
        );
    }

    div()
        .absolute()
        .inset_0()
        .bg(theme.backdrop)
        .flex()
        .items_center()
        .justify_center()
        .p(px(24.0))
        .child(
            div()
                .id(id.into())
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .on_click(move |_ev, window, cx| on_backdrop_click(window, cx))
                .child(panel),
        )
}

fn toast_colors(tone: ToastTone, theme: &FluentTheme) -> (Hsla, Hsla) {
    match tone {
        ToastTone::Info => (theme.info, theme.info_bg),
        ToastTone::Signal => (theme.signal, theme.signal_bg),
        ToastTone::Warning => (theme.warning, theme.warning_bg),
        ToastTone::Error => (theme.error, theme.error_bg),
    }
}

/// 构造浮层轻提示横幅（`ToastBanner`）。
///
/// 采用语义圆点 + 柔和高对比底色 + 细边框呈现，不使用粗彩条竖线。
pub fn toast_banner(
    message: impl Into<SharedString>,
    tone: ToastTone,
    action: Option<AnyElement>,
    theme: &FluentTheme,
) -> Div {
    let (accent, tint) = toast_colors(tone, theme);

    let mut banner = div()
        .px(px(14.0))
        .py(px(10.0))
        .rounded(theme.radius.md)
        .bg(theme.bg_panel)
        .border_1()
        .border_color(theme.border_strong)
        .shadow(theme.card_shadows())
        .flex()
        .items_center()
        .gap(px(10.0))
        .child(
            div()
                .w(px(20.0))
                .h(px(20.0))
                .rounded(px(999.0))
                .bg(tint)
                .flex()
                .items_center()
                .justify_center()
                .child(div().w(px(7.0)).h(px(7.0)).rounded(px(999.0)).bg(accent)),
        )
        .child(
            div()
                .flex_1()
                .text_size(px(13.0))
                .text_color(theme.text)
                .child(message.into()),
        );

    if let Some(action_el) = action {
        banner = banner.child(action_el);
    }

    banner
}
