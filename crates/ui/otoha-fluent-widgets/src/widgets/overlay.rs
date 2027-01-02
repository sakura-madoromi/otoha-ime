//! 模态对话框与轻提示浮层原语。
//!
//! 承载需要遮罩或悬浮在工作区之上的交互反馈原语：
//! - `modal_dialog`：带 `160ms` 淡入遮罩与 `200ms` Decelerate 轻落入动画的居中模态框；
//! - `ToastTone` 与 `toast_banner`：矢量语义图标 + 弹簧上浮淡入轻提示横幅。

use gpui::{
    AnimationExt, AnyElement, App, Div, ElementId, FontWeight, Hsla, InteractiveElement,
    IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window, div, px,
};

use crate::foundation::icons::{IconName, icon};
use crate::foundation::motion::{decelerate_animation, spring_from_to, toast_spring};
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

/// 构造居中模态对话框浮层（`ModalDialog`）。
///
/// 覆盖整个视口并渲染半透明遮罩；点击遮罩区域调用 `on_backdrop_click`，
/// 对话框主体拦截点击冒泡以避免误关，并遵循 `theme.reduced_motion` 门控。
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
    let id = id.into();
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
        .id(ElementId::Name(format!("otoha-modal-panel-{id}").into()))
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

    let animated_panel = if theme.reduced_motion {
        panel.into_any_element()
    } else {
        panel
            .with_animation(
                ElementId::Name(format!("otoha-modal-enter-{id}").into()),
                decelerate_animation(theme.motion.enter_ms, theme.motion),
                |el, delta| el.opacity(delta).mt(px((1.0 - delta) * 12.0)),
            )
            .into_any_element()
    };

    let inner = div()
        .id(id.clone())
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .on_click(move |_ev, window, cx| on_backdrop_click(window, cx))
        .child(animated_panel);

    let backdrop = div()
        .absolute()
        .inset_0()
        .bg(theme.backdrop)
        .flex()
        .items_center()
        .justify_center()
        .p(px(24.0))
        .child(inner);

    if theme.reduced_motion {
        backdrop
    } else {
        div().absolute().inset_0().child(
            backdrop.with_animation(
                ElementId::Name(format!("otoha-modal-fade-{id}").into()),
                decelerate_animation(160, theme.motion),
                |el, delta| el.opacity(delta),
            ),
        )
    }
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
///
/// 采用矢量语义图标 + 柔和底色 + 细边框呈现，挂载时以物理弹簧轻微上浮淡入，
/// 并遵循 `theme.reduced_motion` 门控。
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
