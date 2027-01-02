//! Magpie 设置布局原语（页头、分组与支持语义着重的单行设置卡片）。
//!
//! 同步重导出 `collapsible` 模块中的 `disclosure_section` / `disclosure_section_toned`，
//! 确保既有调用路径完全兼容。

use gpui::{AnyElement, Div, FontWeight, Hsla, ParentElement, SharedString, Styled, div, px};

use crate::foundation::icons::{IconName, icon};
use crate::foundation::theme::FluentTheme;
use crate::layout::surface::panel_surface;

pub use crate::layout::collapsible::{disclosure_section, disclosure_section_toned};

/// 设置卡片与折叠容器语义色调（对齐旧版 `SettingsCard.vue` / `DisclosureSection.vue`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CardTone {
    /// 默认中性面板表面。
    #[default]
    Default,
    /// 主交互色轻着重（用于当前激活或推荐项）。
    Primary,
    /// 警告语义边框与图标着重。
    Warning,
    /// 危险/破坏性操作语义着重（错误色标题与边框）。
    Danger,
}

pub(super) fn card_tone_colors(
    tone: CardTone,
    theme: &FluentTheme,
) -> (Option<Hsla>, Option<Hsla>, Hsla, Hsla) {
    match tone {
        CardTone::Default => (None, None, theme.text, theme.text_secondary),
        CardTone::Primary => (
            Some(theme.primary.opacity(0.35)),
            Some(theme.primary_bg.opacity(0.55)),
            theme.text,
            theme.primary,
        ),
        CardTone::Warning => (
            Some(theme.warning.opacity(0.35)),
            None,
            theme.text,
            theme.warning,
        ),
        CardTone::Danger => (
            Some(theme.error.opacity(0.32)),
            None,
            theme.error,
            theme.error,
        ),
    }
}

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
        left = left.child(div().text_size(px(12.5)).text_color(theme.text_muted).child(desc));
    }

    if let Some(meta_el) = meta {
        left = left.child(
            div().pt(px(4.0)).flex().flex_wrap().items_center().gap(px(6.0)).child(meta_el),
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
            div().flex_shrink_0().flex().items_center().gap(px(8.0)).child(actions_el),
        );
    }

    header
}

/// 构造 Magpie 设置分组容器（`SettingsGroup`）。
///
/// 顶部渲染 `12px` 中等字重分组标题与可选辅助说明/右侧操作，下方以 `8px` 间距堆叠设置行。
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
            .font_weight(FontWeight::MEDIUM)
            .text_color(theme.text_secondary)
            .child(title.into()),
    );

    if let Some(desc) = description {
        heading_left = heading_left
            .child(div().text_size(px(11.5)).text_color(theme.text_muted).child(desc));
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

/// 构造默认中性单行 Magpie 设置卡片（`SettingsCard`）。
pub fn settings_card(
    icon_name: Option<IconName>,
    title: impl Into<SharedString>,
    description: Option<SharedString>,
    control: AnyElement,
    footer: Option<AnyElement>,
    theme: &FluentTheme,
) -> Div {
    settings_card_toned(icon_name, title, description, CardTone::Default, control, footer, theme)
}

/// 构造支持 `CardTone`（`Primary` / `Warning` / `Danger`）语义着重的单行 Magpie 设置卡片。
#[allow(clippy::too_many_arguments)]
pub fn settings_card_toned(
    icon_name: Option<IconName>,
    title: impl Into<SharedString>,
    description: Option<SharedString>,
    tone: CardTone,
    control: AnyElement,
    footer: Option<AnyElement>,
    theme: &FluentTheme,
) -> Div {
    let (border_override, bg_override, title_color, icon_color) = card_tone_colors(tone, theme);

    let mut text_col = div().flex_1().min_w_0().flex().flex_col().gap(px(2.0)).child(
        div()
            .text_size(px(13.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(title_color)
            .child(title.into()),
    );

    if let Some(desc) = description {
        text_col = text_col
            .child(div().text_size(px(11.5)).text_color(theme.text_muted).child(desc));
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
                .child(icon(name, px(16.0), icon_color)),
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

    let mut card = panel_surface(theme).w_full().flex().flex_col().overflow_hidden();
    if let Some(border_col) = border_override {
        card = card.border_color(border_col);
    }
    if let Some(bg_col) = bg_override {
        card = card.bg(bg_col);
    }
    card = card.child(main_row);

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
