//! 左侧 `NavigationView` 导航栏原语。
//!
//! 还原 Magpie / WinUI 3 左侧轻质导航轨：
//! - 支持展开（`220px`）与折叠（`56px`）双形态、分组顶部细分隔线、折叠态可见警告圆点徽标；
//! - 在列表外层 `.relative()` 维护**单一持久** `3px × 16px` 主色圆角竖条，
//!   切换路由时由 `with_spring` 物理平滑滑至目标行中心；
//! - 导航行显式约束 `.line_height(relative(1.0))` 与光学居中，小字号分组标题使用 `MEDIUM`。

use std::rc::Rc;

use gpui::{
    AnimationExt, AnyElement, App, Div, ElementId, FontWeight, InteractiveElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
    relative,
};

use crate::foundation::icons::{IconName, icon};
use crate::foundation::motion::{indicator_spring, spring_to};
use crate::foundation::theme::FluentTheme;

const NAV_LIST_PAD_Y: f32 = 10.0;
const NAV_SECTION_GAP: f32 = 10.0;
const NAV_DIVIDER_EXTRA: f32 = 11.0; // border_t_1 (1px) + pt(10px)
const NAV_HEADING_H: f32 = 20.0;
const NAV_ROW_H: f32 = 36.0;
const NAV_ROW_GAP: f32 = 2.0;

/// 单个导航条目描述。
#[derive(Debug, Clone)]
pub struct NavItem {
    /// 导航路由唯一标识。
    pub id: SharedString,
    /// 导航显示名称。
    pub label: SharedString,
    /// 左侧纤细矢量图标。
    pub icon: IconName,
    /// 可选右侧轻量胶囊角标文案（如可用更新版本）。
    pub badge: Option<SharedString>,
    /// 是否显示警告色状态圆点（展开与折叠态均可见）。
    pub badge_dot: bool,
}

impl NavItem {
    /// 构造不带角标与状态圆点的导航条目。
    pub fn new(id: impl Into<SharedString>, label: impl Into<SharedString>, icon: IconName) -> Self {
        Self { id: id.into(), label: label.into(), icon, badge: None, badge_dot: false }
    }

    /// 为导航条目附加右侧胶囊角标文案，并自动在折叠态显示提示圆点。
    pub fn with_badge(mut self, badge: impl Into<SharedString>) -> Self {
        self.badge = Some(badge.into());
        self.badge_dot = true;
        self
    }

    /// 显式控制导航条目是否显示警告色圆点（展开态右侧 / 折叠态图标右上角）。
    pub fn with_dot(mut self, show: bool) -> Self {
        self.badge_dot = show;
        self
    }
}

/// 导航分组，包含可选分组标题与条目列表。
#[derive(Debug, Clone)]
pub struct NavSection {
    /// 分组小标题；折叠模式或为 `None` 时不渲染。
    pub heading: Option<SharedString>,
    /// 组内导航条目列表。
    pub items: Vec<NavItem>,
}

impl NavSection {
    /// 构造带分组标题的导航区段。
    pub fn titled(heading: impl Into<SharedString>, items: Vec<NavItem>) -> Self {
        Self { heading: Some(heading.into()), items }
    }

    /// 构造无标题导航区段。
    pub fn untitled(items: Vec<NavItem>) -> Self {
        Self { heading: None, items }
    }
}

/// 按固定几何高度精确计算选中项 `3px × 16px` 主色竖条的 `top` 偏移。
fn compute_indicator_y(sections: &[NavSection], active_id: &str, collapsed: bool) -> Option<f32> {
    let mut y = NAV_LIST_PAD_Y;
    for (s_idx, section) in sections.iter().enumerate() {
        if s_idx > 0 {
            y += NAV_SECTION_GAP + NAV_DIVIDER_EXTRA;
        }
        let has_heading = !collapsed && section.heading.is_some();
        if has_heading {
            y += NAV_HEADING_H + NAV_ROW_GAP;
        }
        for (i_idx, item) in section.items.iter().enumerate() {
            if i_idx > 0 {
                y += NAV_ROW_GAP;
            }
            if item.id.as_ref() == active_id {
                return Some(y + (NAV_ROW_H - 16.0) * 0.5);
            }
            y += NAV_ROW_H;
        }
    }
    None
}

/// 渲染 Magpie 风格左侧 `NavigationView` 导航栏。
///
/// 点击任一条目后回调 `on_select(item_id, window, cx)`；
/// 可通过 `header` 挂载品牌徽标，通过 `footer` 在底部挂载快捷控制卡或版本信息。
#[allow(clippy::too_many_arguments)]
pub fn sidebar_nav<F>(
    sections: &[NavSection],
    active_id: &str,
    collapsed: bool,
    header: Option<AnyElement>,
    footer: Option<AnyElement>,
    theme: &FluentTheme,
    on_select: F,
) -> Div
where
    F: Fn(SharedString, &mut Window, &mut App) + 'static,
{
    let on_select = Rc::new(on_select);
    let width = if collapsed { px(56.0) } else { px(220.0) };
    let target_y = compute_indicator_y(sections, active_id, collapsed);
    let nav_active = theme.nav_active();
    let nav_pressed = theme.nav_pressed();

    let mut list = div()
        .relative()
        .flex_1()
        .w_full()
        .min_h(px(0.0))
        .flex()
        .flex_col()
        .gap(px(NAV_SECTION_GAP))
        .px(px(8.0))
        .py(px(NAV_LIST_PAD_Y));

    for (s_idx, section) in sections.iter().enumerate() {
        let mut group = div()
            .flex()
            .flex_col()
            .gap(px(NAV_ROW_GAP))
            .when(s_idx > 0, |d| {
                d.pt(px(10.0)).border_t_1().border_color(theme.border_subtle)
            });

        if !collapsed
            && let Some(heading) = &section.heading
        {
            group = group.child(
                div()
                    .h(px(NAV_HEADING_H))
                    .px(px(10.0))
                    .pb(px(1.0))
                    .flex()
                    .items_center()
                    .text_size(px(11.0))
                    .line_height(relative(1.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.text_muted)
                    .child(heading.clone()),
            );
        }

        for item in &section.items {
            let is_active = item.id.as_ref() == active_id;
            let item_id = item.id.clone();
            let cb = Rc::clone(&on_select);
            let hover_tint = theme.hover_tint;
            let active_tint = nav_active;
            let pressed_tint = nav_pressed;
            let pressed_shadows = theme.pressed_btn_shadows();
            let hover_fg = theme.text;
            let icon_color = if is_active { theme.primary } else { theme.text_muted };

            let mut row = div()
                .id(ElementId::Name(format!("otoha-nav-{}", item.id).into()))
                .relative()
                .h(px(NAV_ROW_H))
                .px(px(10.0))
                .rounded(theme.radius.sm)
                .flex()
                .items_center()
                .gap(px(10.0))
                .cursor_pointer()
                .text_size(px(13.0))
                .line_height(relative(1.0))
                .when(collapsed, |d| d.justify_center().px(px(0.0)))
                .when(is_active, |d| {
                    let shadows = pressed_shadows.clone();
                    d.bg(active_tint)
                        .text_color(theme.text)
                        .font_weight(FontWeight::MEDIUM)
                        .active(move |s| s.top(px(1.0)).bg(pressed_tint).shadow(shadows).opacity(0.88))
                })
                .when(!is_active, |d| {
                    d.text_color(theme.text_secondary)
                        .hover(move |s| s.bg(hover_tint).text_color(hover_fg))
                        .active(move |s| {
                            s.top(px(1.0))
                                .bg(pressed_tint)
                                .text_color(hover_fg)
                                .shadow(pressed_shadows)
                                .opacity(0.88)
                        })
                })
                .on_click(move |_ev, window, cx| {
                    cb(item_id.clone(), window, cx);
                })
                .child(icon(item.icon, px(16.0), icon_color));

            if collapsed {
                if item.badge_dot {
                    row = row.child(
                        div()
                            .absolute()
                            .top(px(7.0))
                            .right(px(9.0))
                            .w(px(6.0))
                            .h(px(6.0))
                            .rounded(px(999.0))
                            .bg(theme.warning),
                    );
                }
            } else {
                row = row.child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .pb(px(1.0))
                        .line_height(relative(1.0))
                        .child(item.label.clone()),
                );
                if let Some(badge) = &item.badge {
                    row = row.child(
                        div()
                            .flex_shrink_0()
                            .whitespace_nowrap()
                            .px(px(6.0))
                            .pt(px(1.5))
                            .pb(px(2.5))
                            .rounded(px(999.0))
                            .bg(theme.primary_bg)
                            .text_color(theme.primary)
                            .text_size(px(11.0))
                            .line_height(relative(1.0))
                            .font_weight(FontWeight::MEDIUM)
                            .child(badge.clone()),
                    );
                } else if item.badge_dot {
                    row = row.child(
                        div()
                            .flex_shrink_0()
                            .w(px(6.0))
                            .h(px(6.0))
                            .rounded(px(999.0))
                            .bg(theme.warning),
                    );
                }
            }

            group = group.child(row);
        }

        list = list.child(group);
    }

    if let Some(y) = target_y {
        let indicator = div()
            .absolute()
            .left(px(8.0))
            .top(px(y))
            .w(px(3.0))
            .h(px(16.0))
            .rounded(px(2.0))
            .bg(theme.primary)
            .with_spring(
                ElementId::Name("otoha-nav-indicator".into()),
                spring_to(y, indicator_spring(), theme.reduced_motion),
                |el, animated_y| el.top(px(animated_y)),
            );
        list = list.child(indicator);
    }

    let mut rail = div()
        .flex_shrink_0()
        .w(width)
        .min_w(width)
        .h_full()
        .flex()
        .flex_col()
        .justify_between();

    if let Some(header_el) = header {
        rail = rail.child(
            div().w_full().px(px(10.0)).pt(px(6.0)).pb(px(4.0)).child(header_el),
        );
    }

    rail = rail.child(list);

    if let Some(footer_el) = footer {
        rail = rail.child(
            div()
                .w_full()
                .px(px(8.0))
                .py(px(10.0))
                .border_t_1()
                .border_color(theme.border_subtle)
                .child(footer_el),
        );
    }

    rail
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indicator_y_accounts_for_section_dividers_and_collapsed_headings() {
        let sections = vec![
            NavSection::titled("A", vec![NavItem::new("a1", "One", IconName::Cpu)]),
            NavSection::titled("B", vec![NavItem::new("b1", "Two", IconName::Sliders).with_dot(true)]),
        ];
        let y_a_exp = compute_indicator_y(&sections, "a1", false).unwrap();
        let y_b_exp = compute_indicator_y(&sections, "b1", false).unwrap();
        let y_b_col = compute_indicator_y(&sections, "b1", true).unwrap();

        assert_eq!(y_a_exp, NAV_LIST_PAD_Y + NAV_HEADING_H + NAV_ROW_GAP + 10.0);
        assert!(y_b_exp > y_a_exp + NAV_ROW_H + NAV_DIVIDER_EXTRA);
        assert!(y_b_col < y_b_exp);
    }
}
