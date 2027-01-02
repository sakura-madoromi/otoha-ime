//! 分层材质与容器原语。
//!
//! 实现 `DESIGN.md` 中的五级 Mica / Fluent 表面容器并接入方案 B2 字体栈：
//! - `mica_shell`：应用最外层壳层与侧栏载体（全局注入 `apply_ui` 正文字体与 CJK 回退链）；
//! - `mono_text`：等宽数字/版本/路径容器（注入 `apply_mono` 等宽字体栈）；
//! - `page_canvas`：带左上大圆角与细接缝边框的内嵌工作区画布；
//! - `panel_surface` / `panel_interactive` / `panel_interactive_card`：方向性高光卡片与悬停抬升态；
//! - `sunken_well`：卡片内部次级区块凹槽容器；
//! - `keycap_surface` / `keycap_button`：带物理斜边阴影与光学居中的双拼键帽容器。

use gpui::{
    Div, ElementId, InteractiveElement, Stateful, StatefulInteractiveElement, Styled, div, px,
    relative,
};

use crate::foundation::fonts::{apply_mono, apply_ui};
use crate::foundation::theme::FluentTheme;

/// 构造最外层 Mica 壳层容器（`--c-bg-shell` + 柔和 135° 环境微光渐变）。
///
/// 全局绑定方案 B2 正文字体与 CJK 回退链、标准正文尺寸（`13.5px`）及阅读行高（`1.55`），
/// 由调用方在内部组合顶部栏、左侧导航栏与右侧 `page_canvas`。
pub fn mica_shell(theme: &FluentTheme) -> Div {
    apply_ui(
        div()
            .size_full()
            .bg(theme.ambient_gradient())
            .text_color(theme.text)
            .text_size(px(13.5))
            .line_height(relative(1.55)),
    )
}

/// 构造等宽数字/版本/路径文本容器（绑定方案 B2 已解析等宽字体栈，不覆写字重）。
pub fn mono_text(_theme: &FluentTheme) -> Div {
    apply_mono(div())
}

/// 构造内嵌工作区画布容器（`--c-bg-page`）。
///
/// 左上角带 `12px` 圆角及顶/左细接缝边框，与外层 `mica_shell` 形成清晰层次。
pub fn page_canvas(theme: &FluentTheme) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .h_full()
        .overflow_hidden()
        .bg(theme.bg_page)
        .rounded_tl(theme.radius.lg)
        .border_t_1()
        .border_l_1()
        .border_color(theme.border_subtle)
}

/// 构造标准静态卡片容器（`.panel-surface`）。
///
/// 应用 `bg_panel` 底色、`8px` 圆角、`1px` 边框以及 WinUI 3 方向性
/// `ControlElevationBorder`（暗色顶边微亮、浅色底边压重）与方向性软投影。
pub fn panel_surface(theme: &FluentTheme) -> Div {
    div()
        .bg(theme.bg_panel)
        .rounded(theme.radius.md)
        .border_1()
        .border_color(theme.border)
        .shadow(theme.card_shadows())
}

/// 构造可交互卡片容器（`.panel-interactive`，无 ID 兼容版本）。
///
/// 在 `panel_surface` 基础上增加悬停态强调边框、抬升背景色与 `card_shadows_hover` 软投影。
pub fn panel_interactive(theme: &FluentTheme) -> Div {
    let hover_border = theme.border_strong;
    let hover_bg = theme.bg_elevated;
    let hover_shadows = theme.card_shadows_hover();
    panel_surface(theme)
        .cursor_pointer()
        .hover(move |style| style.border_color(hover_border).bg(hover_bg).shadow(hover_shadows))
}

/// 构造带完整悬停抬升与物理下压触感的可交互卡片（`Stateful<Div>`）。
///
/// 适合方案选择卡、模型槽位卡等可点击卡片，可直接链式挂载 `.on_click(...)`；
/// 按压时卡片下沉 `1px`、底部 `2px` 压边收薄为 `1px`、外投影塌陷并切入下沉表面底色。
pub fn panel_interactive_card(id: impl Into<ElementId>, theme: &FluentTheme) -> Stateful<Div> {
    let (hover_border, hover_bg) = (theme.border_strong, theme.bg_elevated);
    let hover_shadows = theme.card_shadows_hover();
    let active_bg = theme.bg_sunken;
    let active_shadows = theme.pressed_btn_shadows();

    panel_surface(theme)
        .id(id.into())
        .relative()
        .border_t_1()
        .border_l_1()
        .border_r_1()
        .border_b_2()
        .cursor_pointer()
        .hover(move |s| s.border_color(hover_border).bg(hover_bg).shadow(hover_shadows))
        .active(move |s| {
            s.top(px(1.0))
                .border_b_1()
                .border_color(hover_border)
                .bg(active_bg)
                .shadow(active_shadows)
        })
}

/// 构造下沉凹槽容器（`--c-bg-sunken`）。
///
/// 用于承载卡片内的附属列表、SAE 补丁清单、键位详情或代码片段，
/// 遵循禁止卡片嵌套卡片的设计约束。
pub fn sunken_well(theme: &FluentTheme) -> Div {
    div()
        .bg(theme.bg_sunken)
        .rounded(theme.radius.md)
        .border_1()
        .border_color(theme.border_subtle)
        .p(px(12.0))
}

/// 构造静态键帽表面容器（`.keycap-surface`，兼容既有调用）。
///
/// 显式约束 `.line_height(relative(1.0))` 避免继承外层 `1.55` 阅读行高，
/// 并附带物理实体键帽 `2px` 底部斜边与方向性阴影。
pub fn keycap_surface(theme: &FluentTheme, active: bool) -> Div {
    let base = div()
        .rounded(theme.radius.xs)
        .border_t_1()
        .border_l_1()
        .border_r_1()
        .border_b_2()
        .px(px(8.0))
        .py(px(5.0))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .line_height(relative(1.0));

    if active {
        base.bg(theme.primary_bg)
            .border_color(theme.primary)
            .text_color(theme.primary)
            .shadow(theme.keycap_shadows())
    } else {
        base.bg(theme.bg_panel)
            .border_color(theme.border_strong)
            .text_color(theme.text)
            .shadow(theme.keycap_shadows())
    }
}

/// 构造可交互双拼实体键帽按钮（机械键帽斜边 + 选中高亮 + `;` 警示色 + `2px` 实体下压行程）。
///
/// 常态具备 `3px` 机械键帽底唇与外投影；按压时底唇塌陷为 `1px`、整枚键帽下沉 `2px`
/// 并切入深凹阴影，调用方可继续链式挂载 `.on_hover(...)` 与 `.on_click(...)`。
pub fn keycap_button(
    id: impl Into<ElementId>,
    active: bool,
    is_semicolon: bool,
    theme: &FluentTheme,
) -> Stateful<Div> {
    let (bg, border, hover_bg, hover_border, pressed_bg, pressed_border) = if active {
        (
            theme.primary_bg,
            theme.primary,
            theme.primary_bg,
            theme.primary,
            theme.primary.opacity(0.24),
            theme.primary_active,
        )
    } else if is_semicolon {
        (
            theme.warning_bg,
            theme.warning.opacity(0.45),
            theme.warning_bg,
            theme.warning,
            theme.warning.opacity(0.24),
            theme.warning,
        )
    } else {
        (
            theme.bg_sunken,
            theme.border_strong,
            theme.bg_elevated.opacity(0.75),
            theme.border_strong,
            theme.keycap_pressed_bg(),
            theme.border_strong,
        )
    };
    let pressed_shadows = theme.keycap_shadows_pressed();

    div()
        .id(id.into())
        .relative()
        .min_h(px(56.0))
        .px(px(9.0))
        .pt(px(6.0))
        .pb(px(5.0))
        .rounded(px(7.0))
        .border_t_1()
        .border_l_1()
        .border_r_1()
        .border_b_3()
        .border_color(border)
        .bg(bg)
        .shadow(theme.keycap_shadows())
        .flex()
        .flex_col()
        .justify_between()
        .line_height(relative(1.0))
        .cursor_pointer()
        .hover(move |s| s.bg(hover_bg).border_color(hover_border))
        .active(move |s| {
            s.top(px(2.0))
                .border_b_1()
                .pt(px(7.0))
                .pb(px(4.0))
                .bg(pressed_bg)
                .border_color(pressed_border)
                .shadow(pressed_shadows)
        })
}
