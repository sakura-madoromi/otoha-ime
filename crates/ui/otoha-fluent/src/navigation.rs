//! 左侧 `NavigationView` 导航栏原语。
//!
//! 还原 Magpie / WinUI 3 左侧轻质导航轨：
//! - 支持展开（`220px`）与折叠（`56px`）双形态及分组标题；
//! - 选中项通过独立定位的 `3px × 16px` 主色圆角竖条标识（不使用 CSS `border-left`）；
//! - 悬停态使用轻质透明着色，支持右侧精简计数或更新角标。

use std::rc::Rc;

use gpui::{
    AnyElement, App, Div, ElementId, FontWeight, InteractiveElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
};

use crate::theme::FluentTheme;

/// 单个导航条目描述。
#[derive(Debug, Clone)]
pub struct NavItem {
    /// 导航路由唯一标识。
    pub id: SharedString,
    /// 导航显示名称。
    pub label: SharedString,
    /// 左侧纤细图标字形或短符号（占位或矢量图标文字）。
    pub icon_glyph: SharedString,
    /// 可选右侧轻量角标文案（如可用更新标记）。
    pub badge: Option<SharedString>,
}

impl NavItem {
    /// 构造不带角标的导航条目。
    pub fn new(
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        icon_glyph: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            icon_glyph: icon_glyph.into(),
            badge: None,
        }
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
        Self {
            heading: Some(heading.into()),
            items,
        }
    }

    /// 构造无标题导航区段。
    pub fn untitled(items: Vec<NavItem>) -> Self {
        Self {
            heading: None,
            items,
        }
    }
}

/// 渲染 Magpie 风格左侧 `NavigationView` 导航栏。
///
/// 点击任一条目后回调 `on_select(item_id, window, cx)`；
/// 可通过 `footer` 在底部挂载版本信息、主题切换或折叠开关。
pub fn sidebar_nav<F>(
    sections: &[NavSection],
    active_id: &str,
    collapsed: bool,
    footer: Option<AnyElement>,
    theme: &FluentTheme,
    on_select: F,
) -> Div
where
    F: Fn(SharedString, &mut Window, &mut App) + 'static,
{
    let on_select = Rc::new(on_select);
    let width = if collapsed { px(56.0) } else { px(220.0) };

    let mut list = div()
        .flex_1()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .px(px(8.0))
        .py(px(10.0));

    for section in sections {
        let mut group = div().flex().flex_col().gap(px(2.0));

        if !collapsed
            && let Some(heading) = &section.heading
        {
            group = group.child(
                div()
                    .px(px(10.0))
                    .pb(px(4.0))
                    .text_size(px(11.0))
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
            let active_bg = theme.hover_tint;

            let mut row = div()
                .id(ElementId::Name(
                    format!("otoha-nav-{}", item.id).into(),
                ))
                .relative()
                .h(px(34.0))
                .px(px(10.0))
                .rounded(theme.radius.sm)
                .flex()
                .items_center()
                .gap(px(10.0))
                .cursor_pointer()
                .text_size(px(13.0))
                .when(collapsed, |d| d.justify_center().px(px(0.0)))
                .when(is_active, |d| {
                    d.bg(active_bg)
                        .text_color(theme.text)
                        .font_weight(FontWeight::MEDIUM)
                })
                .when(!is_active, |d| {
                    d.text_color(theme.text_secondary)
                        .hover(move |s| s.bg(hover_tint))
                })
                .on_click(move |_ev, window, cx| {
                    cb(item_id.clone(), window, cx);
                });

            // WinUI 3 独立定位的 3px × 16px 左侧主色选中竖条（严禁使用 border-left）。
            if is_active {
                row = row.child(
                    div()
                        .absolute()
                        .left(px(0.0))
                        .top(px(9.0))
                        .w(px(3.0))
                        .h(px(16.0))
                        .rounded(px(2.0))
                        .bg(theme.primary),
                );
            }

            row = row.child(
                div()
                    .flex_shrink_0()
                    .w(px(18.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(14.0))
                    .text_color(if is_active {
                        theme.primary
                    } else {
                        theme.text_muted
                    })
                    .child(item.icon_glyph.clone()),
            );

            if !collapsed {
                row = row.child(div().flex_1().min_w_0().truncate().child(item.label.clone()));
                if let Some(badge) = &item.badge {
                    row = row.child(
                        div()
                            .flex_shrink_0()
                            .whitespace_nowrap()
                            .px(px(6.0))
                            .py(px(1.0))
                            .rounded(px(999.0))
                            .bg(theme.primary_bg)
                            .text_color(theme.primary)
                            .text_size(px(11.0))
                            .font_weight(FontWeight::MEDIUM)
                            .child(badge.clone()),
                    );
                }
            }

            group = group.child(row);
        }

        list = list.child(group);
    }

    let mut rail = div()
        .flex_shrink_0()
        .w(width)
        .min_w(width)
        .h_full()
        .flex()
        .flex_col()
        .justify_between()
        .bg(theme.bg_shell)
        .child(list);

    if let Some(footer_el) = footer {
        rail = rail.child(
            div()
                .px(px(8.0))
                .py(px(10.0))
                .border_t_1()
                .border_color(theme.border_subtle)
                .child(footer_el),
        );
    }

    rail
}
