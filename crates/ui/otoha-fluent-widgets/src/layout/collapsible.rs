//! 渐进披露折叠容器（Magpie `SettingsExpander`）与真实固有高度弹簧体（`CollapsibleBody`）。
//!
//! 通过 `flex_shrink_0()` 子容器配合 `window.layout_bounds(child_lid)` 在 `prepaint` 阶段
//! 测量并缓存子内容真实固有高度，彻底消除固定 `max_h(560px)` 带来的短内容空转与长内容裁剪问题：
//! - 展开与收起动画严格按 `measured_h * p` 平滑过渡并同步裁切与淡入淡出；
//! - 展开落位后（`p >= 0.998`）切换为 `Length::Auto`，动态增高内容永不裁剪；
//! - 完全收起时直接跳过子元素布局与绘制，零额外开销。

use std::time::Instant;

use gpui::{
    AnimationExt, AnyElement, App, Bounds, ContentMask, Display, Div, Element, ElementId,
    FlexDirection, FontWeight, GlobalElementId, InspectorElementId, InteractiveElement,
    IntoElement, LayoutId, Length, Overflow, ParentElement, Pixels, Point, SharedString,
    SpringState, StatefulInteractiveElement, Style, Styled, Window, div, px, relative, size,
};

use crate::foundation::icons::{IconName, icon, icon_rotated};
use crate::foundation::motion::{disclosure_spring, spring_to};
use crate::foundation::theme::FluentTheme;
use crate::layout::settings::{CardTone, card_tone_colors};
use crate::layout::surface::panel_surface;

struct CollapsibleState {
    spring: SpringState,
    measured_h: f32,
    updated_at: Instant,
}

struct CollapsibleBody {
    id: ElementId,
    expanded: bool,
    reduced_motion: bool,
    child: Option<AnyElement>,
}

struct CollapsibleLayout {
    child: Option<(LayoutId, AnyElement)>,
}

impl CollapsibleBody {
    fn new(id: ElementId, expanded: bool, reduced_motion: bool, child: AnyElement) -> Self {
        Self { id, expanded, reduced_motion, child: Some(child) }
    }
}

impl Element for CollapsibleBody {
    type RequestLayoutState = CollapsibleLayout;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let target = if self.expanded { 1.0_f32 } else { 0.0_f32 };
        let reduced = self.reduced_motion || cx.reduce_motion();
        let mut child_opt = self.child.take();

        window.with_element_state::<CollapsibleState, _>(global_id.unwrap(), |prev, window| {
            let now = Instant::now();
            let mut st = prev.unwrap_or(CollapsibleState {
                spring: SpringState { position: target, velocity: 0.0 },
                measured_h: 0.0,
                updated_at: now,
            });
            let cfg = disclosure_spring();
            let dt = now.duration_since(st.updated_at).as_secs_f32().min(0.05);
            st.updated_at = now;

            let settled = if reduced {
                st.spring = SpringState { position: target, velocity: 0.0 };
                true
            } else {
                st.spring = cfg.step(st.spring, target, dt);
                let done = cfg.is_settled(st.spring, target, 0.004);
                if done {
                    st.spring = SpringState { position: target, velocity: 0.0 };
                }
                done
            };
            let p = st.spring.position.clamp(0.0, 1.0);

            if !self.expanded && p <= 0.002 {
                let style = Style {
                    size: size(relative(1.0).into(), px(0.0).into()),
                    ..Default::default()
                };
                let lid = window.request_layout(style, [], cx);
                return ((lid, CollapsibleLayout { child: None }), st);
            }

            let mut wrapped = div()
                .w_full()
                .min_w_0()
                .flex_shrink_0()
                .opacity(p)
                .child(child_opt.take().expect("collapsible child already taken"))
                .into_any_element();
            let child_lid = wrapped.request_layout(window, cx);

            let height = if self.expanded && settled {
                Length::Auto
            } else {
                px(st.measured_h * p).into()
            };
            let outer = Style {
                display: Display::Flex,
                flex_direction: FlexDirection::Column,
                overflow: Point { x: Overflow::Hidden, y: Overflow::Hidden },
                size: size(relative(1.0).into(), height),
                ..Default::default()
            };

            if !settled || (self.expanded && st.measured_h <= 0.5) {
                window.request_animation_frame();
            }
            let lid = window.request_layout(outer, [child_lid], cx);
            ((lid, CollapsibleLayout { child: Some((child_lid, wrapped)) }), st)
        })
    }

    fn prepaint(
        &mut self,
        global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some((child_lid, child)) = layout.child.as_mut() {
            let h = f32::from(window.layout_bounds(*child_lid).size.height);
            window.with_element_state::<CollapsibleState, _>(global_id.unwrap(), |prev, _w| {
                let mut st = prev.unwrap_or(CollapsibleState {
                    spring: SpringState::default(),
                    measured_h: h,
                    updated_at: Instant::now(),
                });
                if h > 0.5 {
                    st.measured_h = h;
                }
                ((), st)
            });
            child.prepaint(window, cx);
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        layout: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some((_, child)) = layout.child.as_mut() {
            window.with_content_mask(Some(ContentMask { bounds }), |window| {
                child.paint(window, cx);
            });
        }
    }
}

/// 构造默认中性渐进披露折叠容器（Magpie `SettingsExpander`）。
///
/// 采用真实固有高度测量弹簧展开，短内容无空转延迟、超长内容永不裁剪。
#[allow(clippy::too_many_arguments)]
pub fn disclosure_section<F>(
    id: impl Into<ElementId>,
    title: impl Into<SharedString>,
    summary: Option<SharedString>,
    badge: Option<AnyElement>,
    expanded: bool,
    theme: &FluentTheme,
    on_toggle: F,
    content: AnyElement,
) -> Div
where
    F: Fn(&mut Window, &mut App) + 'static,
{
    disclosure_section_toned(
        id,
        None,
        title,
        summary,
        badge,
        CardTone::Default,
        expanded,
        theme,
        on_toggle,
        content,
    )
}

/// 构造支持前置图标与 `CardTone` 语义着重的渐进披露折叠容器。
#[allow(clippy::too_many_arguments)]
pub fn disclosure_section_toned<F>(
    id: impl Into<ElementId>,
    icon_name: Option<IconName>,
    title: impl Into<SharedString>,
    summary: Option<SharedString>,
    badge: Option<AnyElement>,
    tone: CardTone,
    expanded: bool,
    theme: &FluentTheme,
    on_toggle: F,
    content: AnyElement,
) -> Div
where
    F: Fn(&mut Window, &mut App) + 'static,
{
    let id = id.into();
    let (border_override, bg_override, title_color, icon_color) = card_tone_colors(tone, theme);
    let hover_bg = if tone == CardTone::Danger {
        theme.error_bg.opacity(0.65)
    } else {
        theme.hover_tint
    };
    let chev_color = if tone == CardTone::Danger { theme.error } else { theme.text_muted };
    let target = if expanded { 1.0_f32 } else { 0.0_f32 };
    let chev_spring_id = ElementId::Name(format!("otoha-disc-chev-{id}").into());
    let body_id = ElementId::Name(format!("otoha-disc-body-{id}").into());

    let mut title_block = div().flex_1().min_w_0().flex().flex_col().gap(px(2.0)).child(
        div()
            .text_size(px(13.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(title_color)
            .child(title.into()),
    );
    if let Some(desc) = summary {
        title_block = title_block.child(
            div().text_size(px(11.5)).text_color(theme.text_muted).child(desc),
        );
    }

    let mut left = div().flex_1().min_w_0().flex().items_center().gap(px(12.0));
    if let Some(name) = icon_name {
        left = left.child(
            div()
                .flex_shrink_0()
                .w(px(20.0))
                .flex()
                .items_center()
                .justify_center()
                .child(icon(name, px(16.0), icon_color)),
        );
    }
    left = left.child(title_block);

    let chevron = div()
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .with_spring(
            chev_spring_id,
            spring_to(target, disclosure_spring(), theme.reduced_motion),
            move |el, p| {
                let rad = p.clamp(0.0, 1.0) * std::f32::consts::PI;
                el.child(icon_rotated(IconName::ChevronDown, px(15.0), chev_color, rad))
            },
        );

    let mut right_meta = div().flex_shrink_0().flex().items_center().gap(px(10.0));
    if let Some(badge_el) = badge {
        right_meta = right_meta.child(badge_el);
    }
    right_meta = right_meta.child(chevron);

    let trigger = div()
        .id(id)
        .w_full()
        .px(px(16.0))
        .py(px(12.0))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .cursor_pointer()
        .hover(move |s| s.bg(hover_bg))
        .on_click(move |_ev, window, cx| on_toggle(window, cx))
        .child(left)
        .child(right_meta);

    let inner_body = div()
        .w_full()
        .min_w_0()
        .px(px(16.0))
        .py(px(12.0))
        .bg(theme.bg_sunken)
        .border_t_1()
        .border_color(theme.border_subtle)
        .child(content)
        .into_any_element();

    let mut card = panel_surface(theme)
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .overflow_hidden();
    if let Some(border_col) = border_override {
        card = card.border_color(border_col);
    }
    if let Some(bg_col) = bg_override {
        card = card.bg(bg_col);
    }

    card.child(trigger)
        .child(CollapsibleBody::new(body_id, expanded, theme.reduced_motion, inner_body))
}
