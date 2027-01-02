//! 真实测量可变宽度双弹簧分段选择器原语（`segmented_control`）。
//!
//! 通过 `Div::on_children_prepainted` 测量每个选项卡的实际渲染坐标与自然宽度，
//! 并由内部 `SegmentedTrack` 元素以双物理弹簧同步驱动滑块 `left` 与 `width`：
//! - 不同长度文案（如「全拼」与「自定义双拼」）各自占据自然宽度，不再浪费空间；
//! - 首次挂载或窗口缩放时直接贴合，切换选项时保持物理速度平滑滑动；
//! - 支持可选语义色点 `dot`、整体 `disabled` 禁用态及 CJK 垂直光学居中。

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

use gpui::{
    AnyElement, App, Bounds, Div, Element, ElementId, FontWeight, GlobalElementId, Hsla,
    InspectorElementId, InteractiveElement, IntoElement, LayoutId, ParentElement, Pixels,
    SharedString, SpringState, StatefulInteractiveElement, Styled, Window, div,
    prelude::FluentBuilder, px, relative,
};

use crate::foundation::motion::indicator_spring;
use crate::foundation::theme::FluentTheme;

const TRACK_PAD: f32 = 3.0;
const TAB_GAP: f32 = 2.0;

/// 分段控制器的单个选项定义。
#[derive(Debug, Clone)]
pub struct SegmentOption {
    /// 选项唯一键值。
    pub id: SharedString,
    /// 选项显示文案。
    pub label: SharedString,
    /// 可选左侧 `7px` 状态圆点着色（用于主题色、通道标识等场景）。
    pub dot: Option<Hsla>,
}

impl SegmentOption {
    /// 构造不带色点的分段选项。
    pub fn new(id: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        Self { id: id.into(), label: label.into(), dot: None }
    }

    /// 为分段选项附加左侧语义色点。
    pub fn with_dot(mut self, color: Hsla) -> Self {
        self.dot = Some(color);
        self
    }
}

struct SegmentedTrackState {
    rects: Rc<RefCell<Vec<(f32, f32)>>>,
    last_selected: usize,
    spring_x: SpringState,
    spring_w: SpringState,
    initialized: bool,
    updated_at: Instant,
}

struct SegmentedTrack {
    id: ElementId,
    selected_idx: usize,
    disabled: bool,
    theme: FluentTheme,
    tabs: Vec<AnyElement>,
}

impl Element for SegmentedTrack {
    type RequestLayoutState = AnyElement;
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
    ) -> (LayoutId, AnyElement) {
        let selected = self.selected_idx;
        let disabled = self.disabled;
        let theme = self.theme;
        let tabs = std::mem::take(&mut self.tabs);
        let reduced = theme.reduced_motion || cx.reduce_motion();

        window.with_element_state::<SegmentedTrackState, _>(global_id.unwrap(), |prev, window| {
            let now = Instant::now();
            let mut st = prev.unwrap_or_else(|| SegmentedTrackState {
                rects: Rc::new(RefCell::new(Vec::new())),
                last_selected: selected,
                spring_x: SpringState::default(),
                spring_w: SpringState::default(),
                initialized: false,
                updated_at: now,
            });

            let measured = st.rects.borrow().get(selected).copied();
            let cfg = indicator_spring();
            let mut needs_frame = false;

            if let Some((tx, tw)) = measured {
                if !st.initialized || reduced {
                    st.spring_x = SpringState { position: tx, velocity: 0.0 };
                    st.spring_w = SpringState { position: tw, velocity: 0.0 };
                    st.initialized = true;
                } else if st.last_selected == selected
                    && cfg.is_settled(st.spring_x, tx, 0.25)
                    && cfg.is_settled(st.spring_w, tw, 0.25)
                {
                    st.spring_x = SpringState { position: tx, velocity: 0.0 };
                    st.spring_w = SpringState { position: tw, velocity: 0.0 };
                } else {
                    let dt = now.duration_since(st.updated_at).as_secs_f32().min(0.05);
                    st.spring_x = cfg.step(st.spring_x, tx, dt);
                    st.spring_w = cfg.step(st.spring_w, tw, dt);
                    if cfg.is_settled(st.spring_x, tx, 0.15)
                        && cfg.is_settled(st.spring_w, tw, 0.15)
                    {
                        st.spring_x = SpringState { position: tx, velocity: 0.0 };
                        st.spring_w = SpringState { position: tw, velocity: 0.0 };
                    } else {
                        needs_frame = true;
                    }
                }
            } else if !tabs.is_empty() {
                needs_frame = true;
            }

            st.last_selected = selected;
            st.updated_at = now;

            let rects_ref = Rc::clone(&st.rects);
            let mut items = div()
                .relative()
                .flex()
                .items_center()
                .gap(px(TAB_GAP))
                .on_children_prepainted(move |bounds_list: Vec<Bounds<Pixels>>, window, _cx| {
                    if let Some(first) = bounds_list.first() {
                        let base_x = f32::from(first.origin.x) - TRACK_PAD;
                        let next: Vec<(f32, f32)> = bounds_list
                            .iter()
                            .map(|b| (f32::from(b.origin.x) - base_x, f32::from(b.size.width)))
                            .collect();
                        let changed = *rects_ref.borrow() != next;
                        *rects_ref.borrow_mut() = next;
                        if changed {
                            window.request_animation_frame();
                        }
                    }
                });
            for tab in tabs {
                items = items.child(tab);
            }

            let mut track = div()
                .relative()
                .flex_shrink_0()
                .bg(theme.bg_sunken)
                .rounded(theme.radius.md)
                .border_1()
                .border_color(theme.border_subtle)
                .p(px(TRACK_PAD))
                .when(disabled, |d| d.opacity(0.50));

            if st.initialized && st.spring_w.position > 1.0 {
                track = track.child(
                    div()
                        .absolute()
                        .top(px(TRACK_PAD))
                        .left(px(st.spring_x.position))
                        .w(px(st.spring_w.position))
                        .h(px(26.0))
                        .rounded(theme.radius.sm)
                        .bg(theme.bg_elevated)
                        .shadow(theme.segment_shadows()),
                );
            }

            let mut el = track.child(items).into_any_element();
            if needs_frame {
                window.request_animation_frame();
            }
            let lid = el.request_layout(window, cx);
            ((lid, el), st)
        })
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        el: &mut AnyElement,
        window: &mut Window,
        cx: &mut App,
    ) {
        el.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        el: &mut AnyElement,
        _prepaint: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        el.paint(window, cx);
    }
}

/// 构造多选项分段选择器（自然可变宽度 + 双物理弹簧滑动胶囊，兼容既有签名）。
pub fn segmented_control<F>(
    id_prefix: impl Into<SharedString>,
    options: &[SegmentOption],
    selected_id: &str,
    theme: &FluentTheme,
    on_select: F,
) -> Div
where
    F: Fn(SharedString, &mut Window, &mut App) + 'static,
{
    segmented_control_disabled(id_prefix, options, selected_id, false, theme, on_select)
}

/// 构造支持 `disabled` 禁用态的多选项可变宽度分段选择器。
pub fn segmented_control_disabled<F>(
    id_prefix: impl Into<SharedString>,
    options: &[SegmentOption],
    selected_id: &str,
    disabled: bool,
    theme: &FluentTheme,
    on_select: F,
) -> Div
where
    F: Fn(SharedString, &mut Window, &mut App) + 'static,
{
    let prefix = id_prefix.into();
    let on_select = Rc::new(on_select);
    let selected_idx = options
        .iter()
        .position(|opt| opt.id.as_ref() == selected_id)
        .unwrap_or(0);

    let mut tabs = Vec::with_capacity(options.len());
    for opt in options {
        let is_selected = opt.id.as_ref() == selected_id;
        let opt_id = opt.id.clone();
        let cb = Rc::clone(&on_select);
        let hover_text = theme.text;
        let active_tint = theme.hover_tint;

        let tab = div()
            .id(ElementId::Name(format!("{prefix}-{}", opt.id).into()))
            .flex_shrink_0()
            .h(px(26.0))
            .px(px(12.0))
            .rounded(theme.radius.sm)
            .flex()
            .items_center()
            .justify_center()
            .gap(px(6.0))
            .whitespace_nowrap()
            .text_size(px(12.5))
            .line_height(relative(1.0))
            .when(!disabled, |d| d.cursor_pointer())
            .when(is_selected, |d| {
                d.text_color(theme.text).font_weight(FontWeight::MEDIUM)
            })
            .when(!is_selected, |d| {
                d.text_color(theme.text_secondary)
                    .when(!disabled, |d| {
                        d.hover(move |s| s.text_color(hover_text))
                            .active(move |s| s.bg(active_tint).text_color(hover_text))
                    })
            })
            .when(!disabled, |d| {
                d.on_click(move |_ev, window, cx| {
                    cb(opt_id.clone(), window, cx);
                })
            })
            .when_some(opt.dot, |d, color| {
                d.child(div().w(px(7.0)).h(px(7.0)).rounded(px(999.0)).bg(color))
            })
            .child(div().pb(px(1.0)).line_height(relative(1.0)).child(opt.label.clone()))
            .into_any_element();

        tabs.push(tab);
    }

    div().flex_shrink_0().child(SegmentedTrack {
        id: ElementId::Name(format!("{prefix}-track").into()),
        selected_idx,
        disabled,
        theme: *theme,
        tabs,
    })
}
