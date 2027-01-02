//! 分层材质与容器原语。
//!
//! 实现 `DESIGN.md` 中的五级 Mica / Fluent 表面容器：
//! - `mica_shell`：应用最外层壳层与侧栏载体；
//! - `page_canvas`：带左上大圆角与细接缝边框的内嵌工作区画布；
//! - `panel_surface` / `panel_interactive`：带 WinUI 3 方向性高光压底边的卡片；
//! - `sunken_well`：用于卡片内部次级区块的凹槽容器，避免卡片嵌套卡片；
//! - `keycap_surface`：双拼键盘与快捷键可视化键帽容器。

use gpui::{Div, InteractiveElement, Styled, div, px, relative};

use crate::foundation::theme::FluentTheme;

/// 构造最外层 Mica 壳层容器（`--c-bg-shell` + 柔和 135° 环境微光渐变）。
///
/// 设置窗口基础渐变底色、主前景色、标准正文尺寸（`13.5px`）及阅读行高（`1.55`），
/// 由调用方在内部组合顶部栏、左侧导航栏与右侧 `page_canvas`。
pub fn mica_shell(theme: &FluentTheme) -> Div {
    div()
        .size_full()
        .bg(theme.ambient_gradient())
        .text_color(theme.text)
        .text_size(px(13.5))
        .line_height(relative(1.55))
}

/// 构造等宽数字/版本/路径文本容器（绑定 `theme.font_mono`）。
pub fn mono_text(theme: &FluentTheme) -> Div {
    div().font_family(theme.font_mono)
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

/// 构造可交互卡片容器（`.panel-interactive`）。
///
/// 在 `panel_surface` 基础上增加悬停态强调边框与抬升背景色。
pub fn panel_interactive(theme: &FluentTheme) -> Div {
    let hover_border = theme.border_strong;
    let hover_bg = theme.bg_elevated;
    panel_surface(theme)
        .cursor_pointer()
        .hover(move |style| style.border_color(hover_border).bg(hover_bg))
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

/// 构造键帽表面容器（`.keycap-surface`）。
///
/// 当 `active` 为 `true` 时使用主色浅底与主色边框高亮当前按键；
/// 默认状态使用面板表面与方向性高光边框模拟实体键帽层次。
pub fn keycap_surface(theme: &FluentTheme, active: bool) -> Div {
    let base = div()
        .rounded(theme.radius.xs)
        .border_1()
        .px(px(8.0))
        .py(px(5.0))
        .flex()
        .flex_col()
        .items_center()
        .justify_center();

    if active {
        base.bg(theme.primary_bg)
            .border_color(theme.primary)
            .text_color(theme.primary)
    } else {
        base.bg(theme.bg_panel)
            .border_color(theme.border_strong)
            .text_color(theme.text)
            .shadow(theme.segment_shadows())
    }
}
