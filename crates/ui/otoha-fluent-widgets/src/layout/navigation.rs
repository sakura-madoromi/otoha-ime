//! 左侧 `NavigationView` 导航栏原语。
//!
//! 还原 Magpie / WinUI 3 左侧轻质导航轨：
//! - 支持展开（`220px`）与折叠（`56px`）双形态、可选顶部品牌区与分组标题；
//! - 在列表外层 `.relative()` 维护**单一持久** `3px × 16px` 主色圆角竖条，
//!   切换路由时由 `with_spring` 物理平滑滑至目标行中心；
//! - 导航行显式约束 `.line_height(relative(1.0))`，确保 CJK 单行文本与图标垂直居中。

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
const NAV_SECTION_GAP: f32 = 12.0;
const NAV_HEADING_H: f32 = 20.0;
const NAV_ROW_H: f32 = 34.0;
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
    /// 可选右侧轻量角标文案（如可用更新标记）。
    pub badge: Option<SharedString>,
}

impl NavItem {
    /// 构造不带角标的导航条目。
    pub fn new(id: impl Into<SharedString>, label: impl Into<SharedString>, icon: IconName) -> Self {
        Self { id: id.into(), label: label.into(), icon, badge: None }
    }

    /// 为导航条目附加右侧角标文案。
    pub fn with_badge(mut self, badge: impl Into<SharedString>) -> Self {
        self.badge = Some(badge.into());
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
            y += NAV_SECTION_GAP;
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

    for section in sections {
        let mut group = div().flex().flex_col().gap(px(NAV_ROW_GAP));

        if !collapsed
            && let Some(heading) = &section.heading
        {
            group = group.child(
                div()
                    .h(px(NAV_HEADING_H))
                    .px(px(10.0))
                    .flex()
                    .items_center()
                    .text_size(px(11.0))
                    .line_height(relative(1.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text_muted)
                    .child(heading.clone()),
            );
        }

        for item in &section.items {
            let is_active = item.id.as_ref() == active_id;
            let item_id = item.id.clone();
            let cb = Rc::clone(&on_select);
            let hover_tint = theme.hover_tint;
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
                    d.bg(hover_tint)
                        .text_color(theme.text)
                        .font_weight(FontWeight::MEDIUM)
                })
                .when(!is_active, |d| {
                    d.text_color(theme.text_secondary)
                        .hover(move |s| s.bg(hover_tint))
                })
                .on_click(move |_ev, window, cx| {
                    cb(item_id.clone(), window, cx);
                })
                .child(icon(item.icon, px(16.0), icon_color));

            if !collapsed {
                row = row.child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .line_height(relative(1.0))
                        .child(item.label.clone()),
                );
                if let Some(badge) = &item.badge {
                    row = row.child(
                        div()
                            .flex_shrink_0()
                            .whitespace_nowrap()
                            .px(px(6.0))
                            .py(px(2.0))
                            .rounded(px(999.0))
                            .bg(theme.primary_bg)
                            .text_color(theme.primary)
                            .text_size(px(11.0))
                            .line_height(relative(1.0))
                            .font_weight(FontWeight::MEDIUM)
                            .child(badge.clone()),
                    );
                }
            }

            group = group.child(row);
        }

        list = list.child(group);
    }

    // 单一持久 3px × 16px 主色选中竖条，由 with_spring 物理平滑跟随目标行。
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
            div()
                .w_full()
                .px(px(10.0))
                .pt(px(6.0))
                .pb(px(4.0))
                .child(header_el),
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
