//! 模态对话框与顶锚定命令面板浮层原语（并重导出 `toast` 模块的轻提示原语）。
//!
//! - [`modal_dialog`] / [`modal_dialog_with_options`]：支持可配置宽度（最高 `780px`）、
//!   右上角 `X` 关闭按钮、`dismissible` 门控、`-8px -> 0` Decelerate 入场与 `110ms` Accelerate 退场；
//! - [`command_palette_overlay`]：顶锚定（`pt(84px)` ≈ `12vh`）命令面板浮层外壳。

use std::rc::Rc;

use gpui::{
    AnimationExt, AnyElement, App, Div, ElementId, FontWeight, InteractiveElement, IntoElement,
    ParentElement, Pixels, SharedString, Stateful, StatefulInteractiveElement, Styled, Window, div,
    px,
};

use crate::foundation::icons::IconName;
use crate::foundation::motion::{accelerate_exit_animation, decelerate_animation};
use crate::foundation::theme::FluentTheme;
use crate::widgets::button::{ButtonVariant, icon_button};

pub use crate::widgets::toast::{ToastTone, toast_banner};

/// 模态对话框尺寸、关闭策略与入/退场动画配置。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ModalOptions {
    /// 弹窗最大宽度（推荐 `440px`～`780px`，默认 `480px`）。
    pub max_w: Pixels,
    /// 是否允许点击遮罩或右上角关闭按钮关闭（首次强授权等流程可设为 `false`）。
    pub dismissible: bool,
    /// 是否在标题栏右上角渲染 `X` 关闭图标按钮（仅在 `dismissible == true` 时显示）。
    pub show_close_button: bool,
    /// 是否正处于退场动画阶段（配合 `OverlayTransition::is_closing()`）。
    pub closing: bool,
    /// 当前开关代数（配合 `OverlayTransition::generation()` 区分每次入/退场动画）。
    pub generation: u64,
}

impl Default for ModalOptions {
    fn default() -> Self {
        Self {
            max_w: px(480.0),
            dismissible: true,
            show_close_button: true,
            closing: false,
            generation: 0,
        }
    }
}

impl ModalOptions {
    /// 覆盖弹窗最大宽度（自动上限夹紧至 `780px`）。
    pub fn with_max_w(mut self, max_w: Pixels) -> Self {
        self.max_w = max_w.min(px(780.0));
        self
    }

    /// 控制是否允许通过遮罩点击或右上角 `X` 关闭。
    pub fn with_dismissible(mut self, dismissible: bool) -> Self {
        self.dismissible = dismissible;
        self
    }

    /// 控制是否显示右上角 `X` 关闭按钮。
    pub fn with_close_button(mut self, show: bool) -> Self {
        self.show_close_button = show;
        self
    }

    /// 绑定 `OverlayTransition` 的退场状态与代数。
    pub fn with_transition(mut self, closing: bool, generation: u64) -> Self {
        self.closing = closing;
        self.generation = generation;
        self
    }
}

fn animate_overlay_panel(
    id: &ElementId,
    panel: Stateful<Div>,
    closing: bool,
    generation: u64,
    theme: &FluentTheme,
) -> AnyElement {
    if theme.reduced_motion {
        return panel.into_any_element();
    }
    if closing {
        panel
            .with_animation(
                ElementId::Name(format!("otoha-modal-exit-{id}-{generation}").into()),
                accelerate_exit_animation(theme.motion.exit_ms),
                |el, delta| el.opacity(1.0 - delta).mt(px(delta * -4.0)),
            )
            .into_any_element()
    } else {
        panel
            .with_animation(
                ElementId::Name(format!("otoha-modal-enter-{id}-{generation}").into()),
                decelerate_animation(theme.motion.enter_ms, theme.motion),
                |el, delta| el.opacity(delta).mt(px((1.0 - delta) * -8.0)),
            )
            .into_any_element()
    }
}

/// 为浮层最外层遮罩节点挂载全量遮挡（`.occlude()`）与冒泡阶段指针/滚轮事件阻断。
fn guard_overlay_root(mut root: Div) -> Div {
    root = root
        .occlude()
        .on_any_mouse_down(|_ev, _window, cx| cx.stop_propagation())
        .on_scroll(|_ev, _window, cx| cx.stop_propagation());
    root.interactivity().on_any_mouse_up(|_ev, _window, cx| cx.stop_propagation());
    root
}

/// 在弹窗主体卡片上阻断鼠标按下/抬起/点击事件向遮罩关闭回调冒泡（冒泡阶段执行，不影响内部控件）。
fn guard_panel_clicks(mut panel: Stateful<Div>) -> Stateful<Div> {
    panel = panel
        .on_any_mouse_down(|_ev, _window, cx| cx.stop_propagation())
        .on_click(|_ev, _window, cx| cx.stop_propagation());
    panel.interactivity().on_any_mouse_up(|_ev, _window, cx| cx.stop_propagation());
    panel
}

fn animate_overlay_backdrop(
    id: &ElementId,
    backdrop: Div,
    closing: bool,
    generation: u64,
    theme: &FluentTheme,
) -> Div {
    if theme.reduced_motion {
        return guard_overlay_root(backdrop);
    }
    let animated = if closing {
        backdrop
            .with_animation(
                ElementId::Name(format!("otoha-modal-bg-exit-{id}-{generation}").into()),
                accelerate_exit_animation(theme.motion.exit_ms),
                |el, delta| el.opacity(1.0 - delta),
            )
            .into_any_element()
    } else {
        backdrop
            .with_animation(
                ElementId::Name(format!("otoha-modal-bg-enter-{id}-{generation}").into()),
                decelerate_animation(160, theme.motion),
                |el, delta| el.opacity(delta),
            )
            .into_any_element()
    };
    guard_overlay_root(div().absolute().inset_0().child(animated))
}

/// 构造居中模态对话框浮层（`ModalDialog`，兼容既有签名）。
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
    modal_dialog_with_options(
        id, title, description, body, footer,
        ModalOptions { show_close_button: false, ..Default::default() },
        theme, on_backdrop_click,
    )
}

/// 构造支持自定义最大宽度（最高 `780px`）、右上角 `X` 按钮、`dismissible` 与入退场动画的模态对话框。
#[allow(clippy::too_many_arguments)]
pub fn modal_dialog_with_options<F>(
    id: impl Into<ElementId>,
    title: impl Into<SharedString>,
    description: Option<SharedString>,
    body: AnyElement,
    footer: Option<AnyElement>,
    opts: ModalOptions,
    theme: &FluentTheme,
    on_close: F,
) -> Div
where
    F: Fn(&mut Window, &mut App) + 'static,
{
    let id = id.into();
    let on_close = Rc::new(on_close);
    let max_w = opts.max_w.min(px(780.0));

    let mut title_col = div().flex_1().min_w_0().flex().flex_col().gap(px(4.0)).child(
        div()
            .text_size(px(16.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(theme.text)
            .child(title.into()),
    );
    if let Some(desc) = description {
        title_col = title_col.child(
            div().text_size(px(12.5)).text_color(theme.text_muted).child(desc),
        );
    }

    let mut header = div()
        .w_full()
        .min_w_0()
        .flex()
        .items_start()
        .justify_between()
        .gap(px(12.0))
        .child(title_col);

    if opts.dismissible && opts.show_close_button {
        let cb = Rc::clone(&on_close);
        let closing = opts.closing;
        header = header.child(
            icon_button(
                ElementId::Name(format!("otoha-modal-close-{id}").into()),
                IconName::X,
                ButtonVariant::Ghost,
                theme,
            )
            .on_click(move |_ev, window, cx| {
                if !closing {
                    cb(window, cx);
                }
            }),
        );
    }

    let mut panel = guard_panel_clicks(
        div()
            .id(ElementId::Name(format!("otoha-modal-panel-{id}").into()))
            .w_full()
            .max_w(max_w)
            .bg(theme.bg_panel)
            .rounded(theme.radius.lg)
            .border_1()
            .border_color(theme.border_strong)
            .shadow(theme.modal_shadows())
            .p(px(20.0))
            .flex()
            .flex_col()
            .gap(px(16.0)),
    )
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

    let animated_panel = animate_overlay_panel(&id, panel, opts.closing, opts.generation, theme);
    let cb_bg = Rc::clone(&on_close);
    let dismissible = opts.dismissible;
    let closing = opts.closing;

    let inner = div()
        .id(id.clone())
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .on_click(move |_ev, window, cx| {
            cx.stop_propagation();
            if dismissible && !closing {
                cb_bg(window, cx);
            }
        })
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

    animate_overlay_backdrop(&id, backdrop, opts.closing, opts.generation, theme)
}

/// 构造顶锚定快速命令面板浮层壳层（`pt(84px)` ≈ `12vh`，默认最大宽 `560px`）。
pub fn command_palette_overlay<F>(
    id: impl Into<ElementId>,
    max_w: Pixels,
    body: AnyElement,
    closing: bool,
    generation: u64,
    theme: &FluentTheme,
    on_backdrop_click: F,
) -> Div
where
    F: Fn(&mut Window, &mut App) + 'static,
{
    let id = id.into();
    let panel = guard_panel_clicks(
        div()
            .id(ElementId::Name(format!("otoha-palette-panel-{id}").into()))
            .w_full()
            .max_w(max_w.min(px(780.0)))
            .bg(theme.bg_panel)
            .rounded(theme.radius.lg)
            .border_1()
            .border_color(theme.border_strong)
            .shadow(theme.modal_shadows())
            .overflow_hidden(),
    )
    .child(body);

    let animated_panel = animate_overlay_panel(&id, panel, closing, generation, theme);
    let inner = div()
        .id(id.clone())
        .size_full()
        .flex()
        .items_start()
        .justify_center()
        .pt(px(84.0))
        .px(px(20.0))
        .on_click(move |_ev, window, cx| {
            cx.stop_propagation();
            if !closing {
                on_backdrop_click(window, cx);
            }
        })
        .child(animated_panel);

    let backdrop = div().absolute().inset_0().bg(theme.backdrop).child(inner);
    animate_overlay_backdrop(&id, backdrop, closing, generation, theme)
}
