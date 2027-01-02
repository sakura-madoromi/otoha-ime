//! WinUI 3 风格物理弹簧胶囊开关（`toggle_switch`）。
//!
//! 采用绝对定位滑块 + `with_spring` 水平平滑滑动，具备悬停微放（`15px`）、
//! 轨道边框高亮与按压横向弹性拉伸（`18px`），并遵循 `theme.reduced_motion` 门控。

use gpui::{
    AnimationExt, Div, ElementId, InteractiveElement, ParentElement, SharedString, Stateful,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder, px,
};

use crate::foundation::motion::{spring_to, toggle_spring};
use crate::foundation::theme::FluentTheme;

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
    let hover_border = if checked { theme.primary_hover } else { theme.text_muted };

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
        .when(!disabled, |d| {
            d.cursor_pointer()
                .hover(move |s| s.bg(hover_bg).border_color(hover_border))
        })
        .child(thumb)
}
