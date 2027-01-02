//! 浮层轻提示横幅原语（`ToastTone` 与 `toast_banner`）。
//!
//! 采用矢量语义图标 + 柔和底色 + 细边框呈现，挂载时以物理弹簧轻微上浮淡入，
//! 并遵循 `theme.reduced_motion` 门控。

use gpui::{
    AnimationExt, AnyElement, Div, ElementId, Hsla, ParentElement, SharedString, Styled, div, px,
};

use crate::foundation::icons::{IconName, icon};
use crate::foundation::motion::{spring_from_to, toast_spring};
use crate::foundation::theme::FluentTheme;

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

fn toast_style(tone: ToastTone, theme: &FluentTheme) -> (Hsla, Hsla, IconName) {
    match tone {
        ToastTone::Info => (theme.info, theme.info_bg, IconName::Info),
        ToastTone::Signal => (theme.signal, theme.signal_bg, IconName::CheckCircle),
        ToastTone::Warning => (theme.warning, theme.warning_bg, IconName::AlertTriangle),
        ToastTone::Error => (theme.error, theme.error_bg, IconName::XCircle),
    }
}

/// 构造浮层轻提示横幅（`ToastBanner`）。
pub fn toast_banner(
    message: impl Into<SharedString>,
    tone: ToastTone,
    action: Option<AnyElement>,
    theme: &FluentTheme,
) -> Div {
    let msg: SharedString = message.into();
    let (accent, tint, glyph) = toast_style(tone, theme);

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
                .flex_shrink_0()
                .w(px(24.0))
                .h(px(24.0))
                .rounded(px(999.0))
                .bg(tint)
                .flex()
                .items_center()
                .justify_center()
                .child(icon(glyph, px(14.0), accent)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(13.0))
                .text_color(theme.text)
                .child(msg.clone()),
        );

    if let Some(action_el) = action {
        banner = banner.child(div().flex_shrink_0().child(action_el));
    }

    if theme.reduced_motion {
        return banner;
    }

    div().child(
        div()
            .with_spring(
                ElementId::Name(format!("otoha-toast-spring-{msg}").into()),
                spring_from_to(14.0, 0.0, toast_spring(), false),
                |el, offset| {
                    let opacity = (1.0 - (offset / 14.0).clamp(0.0, 1.0)).clamp(0.0, 1.0);
                    el.mt(px(offset)).opacity(opacity)
                },
            )
            .child(banner),
    )
}
