//! 物理弹簧驱动的开关与分段控制器原语。
//!
//! 从 `controls` 拆出以保持单文件精炼清晰，并由 `controls` 原样重导出：
//! - `toggle_switch`：绝对定位滑块 + `with_spring` 水平滑动、悬停微放与按压横向弹性拉伸；
//! - `segmented_control`：`.relative()` 下沉轨道 + 单一持久抬升胶囊由 `with_spring` 平滑滑动。

use std::rc::Rc;

use gpui::{
    App, Div, ElementId, FontWeight, InteractiveElement, ParentElement, SharedString, Stateful,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
};

use crate::motion::{indicator_spring, spring_to, toggle_spring};
use crate::theme::FluentTheme;
use gpui::AnimationExt;

/// 构造 WinUI 3 风格胶囊开关（`40px × 22px`）。
///
/// 使用绝对定位滑块与 `with_spring` 驱动平滑滑动，悬停态微放至 `15px`、
/// 按压态横向弹性拉伸至 `18px`，并遵循 `theme.reduced_motion` 门控。
pub fn toggle_switch(
    id: impl Into<ElementId>,
    checked: bool,
    disabled: bool,
    theme: &FluentTheme,
) -> Stateful<Div> {
    let id = id.into();
    let group_name: SharedString = format!("otoha-sw-grp-{id}").into();
    let spring_id = ElementId::Name(format!("otoha-sw-thumb-{id}").into());

    let track_bg = if checked { theme.primary } else { theme.bg_sunken };
    let track_border = if checked { theme.primary } else { theme.border_strong };
    let thumb_color = if checked { theme.text_on_color } else { theme.text_secondary };
    let hover_bg = if checked { theme.primary_hover } else { theme.bg_elevated };

    // 轨道宽 40px、两侧边框各 1px（内宽 38px）；滑块常态 14px，左右留白 3px -> [3.0, 21.0]。
    let target_x = if checked { 21.0 } else { 3.0 };
    let reduced = theme.reduced_motion;

    let thumb = div()
        .id(ElementId::Name(format!("otoha-sw-dot-{id}").into()))
        .absolute()
        .top(px(3.0))
        .left(px(target_x))
        .w(px(14.0))
        .h(px(14.0))
        .rounded(px(999.0))
        .bg(thumb_color)
        .when(!disabled, |d| {
            d.group_hover(group_name.clone(), |s| s.top(px(2.5)).size(px(15.0)))
                .group_active(group_name.clone(), |s| {
                    let s = s.top(px(3.0)).w(px(18.0)).h(px(14.0));
                    if checked { s.left(px(17.0)) } else { s }
                })
        })
        .with_spring(
            spring_id,
            spring_to(target_x, toggle_spring(), reduced),
            |el, x| el.left(px(x)),
        );

    div()
        .id(id)
        .group(group_name)
        .relative()
        .flex_shrink_0()
        .w(px(40.0))
        .h(px(22.0))
        .rounded(px(999.0))
        .bg(track_bg)
        .border_1()
        .border_color(track_border)
        .when(disabled, |d| d.opacity(0.45))
        .when(!disabled, |d| d.cursor_pointer().hover(move |s| s.bg(hover_bg)))
        .child(thumb)
}

/// 粗略估算选项文案像素宽度（CJK 按 `13px`、ASCII 按 `7.5px`，外加 `22px` 内边距）。
fn estimate_segment_width(options: &[crate::controls::SegmentOption]) -> f32 {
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
    options: &[crate::controls::SegmentOption],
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

    let mut items = div()
        .relative()
        .flex()
        .items_center()
        .gap(px(gap));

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
