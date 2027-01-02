//! 物理弹簧滑动分段选择器原语（`segmented_control`）。
//!
//! 使用下沉轨道与单一持久抬升胶囊由 `with_spring` 驱动水平滑动，
//! 各选项卡显式设置 `.line_height(relative(1.0))` 保证 CJK 文本垂直光学居中。

use std::rc::Rc;

use gpui::{
    AnimationExt, App, Div, ElementId, FontWeight, InteractiveElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px, relative,
};

use crate::foundation::motion::{indicator_spring, spring_to};
use crate::foundation::theme::FluentTheme;

/// 分段控制器的单个选项定义。
#[derive(Debug, Clone)]
pub struct SegmentOption {
    /// 选项唯一键值。
    pub id: SharedString,
    /// 选项显示文案。
    pub label: SharedString,
}

impl SegmentOption {
    /// 构造分段选项。
    pub fn new(id: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        Self { id: id.into(), label: label.into() }
    }
}

/// 粗略估算选项文案像素宽度（CJK 按 `13px`、ASCII 按 `7.5px`，外加 `22px` 内边距）。
fn estimate_segment_width(options: &[SegmentOption]) -> f32 {
    let max_text = options
        .iter()
        .map(|opt| {
            opt.label
                .chars()
                .map(|ch| if ch as u32 >= 0x2000 { 13.0 } else { 7.5 })
                .sum::<f32>()
        })
        .fold(0.0_f32, f32::max);
    (max_text + 22.0).max(58.0)
}

/// 构造多选项分段选择器（下沉轨道 + `with_spring` 单一持久抬升滑动胶囊）。
///
/// 选项采用均衡槽宽使胶囊位移确定且零抖动；点击任一项后回调 `on_select(option_id, window, cx)`。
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
    let prefix = id_prefix.into();
    let on_select = Rc::new(on_select);
    let slot_w = estimate_segment_width(options);
    let gap = 2.0_f32;
    let pad = 3.0_f32;

    let selected_idx = options
        .iter()
        .position(|opt| opt.id.as_ref() == selected_id)
        .unwrap_or(0);
    let target_x = pad + selected_idx as f32 * (slot_w + gap);

    let pill = div()
        .absolute()
        .top(px(pad))
        .left(px(target_x))
        .w(px(slot_w))
        .h(px(26.0))
        .rounded(theme.radius.sm)
        .bg(theme.bg_elevated)
        .shadow(theme.segment_shadows())
        .with_spring(
            ElementId::Name(format!("{prefix}-pill").into()),
            spring_to(target_x, indicator_spring(), theme.reduced_motion),
            |el, x| el.left(px(x)),
        );

    let mut items = div().relative().flex().items_center().gap(px(gap));

    for opt in options {
        let is_selected = opt.id.as_ref() == selected_id;
        let opt_id = opt.id.clone();
        let cb = Rc::clone(&on_select);
        let hover_text = theme.text;

        let item = div()
            .id(ElementId::Name(format!("{prefix}-{}", opt.id).into()))
            .flex_shrink_0()
            .w(px(slot_w))
            .h(px(26.0))
            .px(px(8.0))
            .rounded(theme.radius.sm)
            .flex()
            .items_center()
            .justify_center()
            .whitespace_nowrap()
            .cursor_pointer()
            .text_size(px(12.5))
            .line_height(relative(1.0))
            .when(is_selected, |d| {
                d.text_color(theme.text).font_weight(FontWeight::MEDIUM)
            })
            .when(!is_selected, |d| {
                d.text_color(theme.text_secondary)
                    .hover(move |s| s.text_color(hover_text))
            })
            .on_click(move |_ev, window, cx| {
                cb(opt_id.clone(), window, cx);
            })
            .child(opt.label.clone());

        items = items.child(item);
    }

    let mut track = div()
        .relative()
        .flex_shrink_0()
        .bg(theme.bg_sunken)
        .rounded(theme.radius.md)
        .border_1()
        .border_color(theme.border_subtle)
        .p(px(pad));

    if !options.is_empty() {
        track = track.child(pill);
    }
    track.child(items)
}
