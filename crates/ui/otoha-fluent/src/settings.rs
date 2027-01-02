//! Magpie 设置布局与浮层通知原语。
//!
//! 实现 `DESIGN.md` 中的结构化容器，并重导出 `overlay` 中的浮层原语：
//! - `page_header`：统一视图顶部标题、副标题、元信息胶囊与右侧操作区；
//! - `settings_group`：Magpie 分组小标题与垂直卡片栈；
//! - `settings_card`：单行设置卡片（图标 + 标题/说明 + 右侧控件 + 可选底部分隔槽）；
//! - `disclosure_section`：渐进披露折叠容器（`SettingsExpander`）；
//! - `modal_dialog`、`ToastTone`、`toast_banner`（重导出自 `overlay`）。

use gpui::{
    AnimationExt, AnyElement, App, Div, ElementId, FontWeight, InteractiveElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
};

use crate::icons::{IconName, icon, icon_rotated};
use crate::motion::{disclosure_spring, spring_to};
pub use crate::overlay::{ToastTone, modal_dialog, toast_banner};
use crate::surface::panel_surface;
use crate::theme::FluentTheme;

/// 构造统一视图顶部页头（`PageHeader`）。
///
/// 左侧纵向排布 `20px` 标题、可选副标题及可选 `meta` 胶囊行；
/// 右侧对齐 `actions` 操作按钮组。
pub fn page_header(
    title: impl Into<SharedString>,
    description: Option<SharedString>,
    meta: Option<AnyElement>,
    actions: Option<AnyElement>,
    theme: &FluentTheme,
) -> Div {
    let mut left = div().flex_1().min_w_0().flex().flex_col().gap(px(4.0)).child(
        div()
            .text_size(px(20.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(theme.text)
            .child(title.into()),
    );

    if let Some(desc) = description {
        left = left.child(
            div()
                .text_size(px(12.5))
                .text_color(theme.text_muted)
                .child(desc),
        );
    }

    if let Some(meta_el) = meta {
        left = left.child(
            div()
                .pt(px(4.0))
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(6.0))
                .child(meta_el),
        );
    }

    let mut header = div()
        .w_full()
        .min_w_0()
        .flex()
        .items_start()
        .justify_between()
        .gap(px(16.0))
        .child(left);

    if let Some(actions_el) = actions {
        header = header.child(
            div()
                .flex_shrink_0()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(actions_el),
        );
    }

    header
}

/// 构造 Magpie 设置分组容器（`SettingsGroup`）。
///
/// 顶部渲染 `12px` 半粗体分组标题与可选辅助说明/右侧操作，下方以 `8px` 间距堆叠设置行。
pub fn settings_group(
    title: impl Into<SharedString>,
    description: Option<SharedString>,
    header_right: Option<AnyElement>,
    rows: Vec<AnyElement>,
    theme: &FluentTheme,
) -> Div {
    let mut heading_left = div().flex_1().min_w_0().flex().flex_col().gap(px(2.0)).child(
        div()
            .text_size(px(12.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(theme.text_secondary)
            .child(title.into()),
    );

    if let Some(desc) = description {
        heading_left = heading_left.child(
            div()
                .text_size(px(11.5))
                .text_color(theme.text_muted)
                .child(desc),
        );
    }

    let mut header_row = div()
        .w_full()
        .min_w_0()
        .px(px(2.0))
        .flex()
        .items_end()
        .justify_between()
        .gap(px(12.0))
        .child(heading_left);

    if let Some(right_el) = header_right {
        header_row = header_row.child(div().flex_shrink_0().child(right_el));
    }

    let mut stack = div().w_full().flex().flex_col().gap(px(8.0));
    for row in rows {
        stack = stack.child(row);
    }

    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(header_row)
        .child(stack)
}

/// 构造单行 Magpie 设置卡片（`SettingsCard`）。
///
/// 图标保持轻盈无厚重方框，右侧放置开关/分段选择器/输入框等控件；
/// 可选 `footer` 以顶部分隔线与柔和凹槽底色挂载附属明细，避免卡片嵌套卡片。
pub fn settings_card(
    icon_name: Option<IconName>,
    title: impl Into<SharedString>,
    description: Option<SharedString>,
    control: AnyElement,
    footer: Option<AnyElement>,
    theme: &FluentTheme,
) -> Div {
    let mut text_col = div().flex_1().min_w_0().flex().flex_col().gap(px(2.0)).child(
        div()
            .text_size(px(13.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(theme.text)
            .child(title.into()),
    );

    if let Some(desc) = description {
        text_col = text_col.child(
            div()
                .text_size(px(11.5))
                .text_color(theme.text_muted)
                .child(desc),
        );
    }

    let mut left_group = div().flex_1().min_w_0().flex().items_center().gap(px(12.0));
    if let Some(name) = icon_name {
        left_group = left_group.child(
            div()
                .flex_shrink_0()
                .w(px(20.0))
                .flex()
                .items_center()
                .justify_center()
                .child(icon(name, px(16.0), theme.text_secondary)),
        );
    }
    left_group = left_group.child(text_col);

    let main_row = div()
        .w_full()
        .min_w_0()
        .px(px(16.0))
        .py(px(12.0))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(14.0))
        .child(left_group)
        .child(div().flex_shrink_0().child(control));

    let mut card = panel_surface(theme)
        .w_full()
        .flex()
        .flex_col()
        .overflow_hidden()
        .child(main_row);

    if let Some(footer_el) = footer {
        card = card.child(
            div()
                .w_full()
                .px(px(16.0))
                .py(px(10.0))
                .bg(theme.bg_sunken)
                .border_t_1()
                .border_color(theme.border_subtle)
                .child(footer_el),
        );
    }

    card
}

/// 构造渐进披露折叠容器（Magpie `SettingsExpander`）。
///
/// 点击顶部整行触发 `on_toggle(window, cx)`；展开时在下方以凹槽背景渲染 `content`。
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
    let id = id.into();
    let hover_bg = theme.hover_tint;
    let target = if expanded { 1.0_f32 } else { 0.0_f32 };
    let reduced = theme.reduced_motion;
    let chev_color = theme.text_muted;
    let chev_spring_id = ElementId::Name(format!("otoha-disc-chev-{id}").into());
    let body_spring_id = ElementId::Name(format!("otoha-disc-body-{id}").into());

    let mut title_block = div().flex_1().min_w_0().flex().flex_col().gap(px(2.0)).child(
        div()
            .text_size(px(13.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(theme.text)
            .child(title.into()),
    );

    if let Some(desc) = summary {
        title_block = title_block.child(
            div()
                .text_size(px(11.5))
                .text_color(theme.text_muted)
                .child(desc),
        );
    }

    let chevron = div()
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .with_spring(
            chev_spring_id,
            spring_to(target, disclosure_spring(), reduced),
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
        .child(title_block)
        .child(right_meta);

    let border_subtle = theme.border_subtle;
    let bg_sunken = theme.bg_sunken;
    let body = div().w_full().min_w_0().overflow_hidden().with_spring(
        body_spring_id,
        spring_to(target, disclosure_spring(), reduced),
        move |el, p| {
            let p = p.clamp(0.0, 1.0);
            if p <= 0.005 {
                return el.h(px(0.0)).opacity(0.0);
            }
            let inner = div()
                .w_full()
                .min_w_0()
                .px(px(16.0))
                .py(px(12.0))
                .bg(bg_sunken)
                .border_t_1()
                .border_color(border_subtle)
                .child(content);
            el.opacity(p)
                .when(p < 0.995, |d| d.max_h(px(560.0 * p)))
                .child(inner)
        },
    );

    panel_surface(theme)
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .overflow_hidden()
        .child(trigger)
        .child(body)
}
