//! Otoha Studio 极简 Fluent 2 / Magpie 控件库（纯 `gpui 0.3` 实现）。
//!
//! 本 crate 严格保持平台无关与零网络依赖，不引入 `#[cfg(target_os)]` 分支，
//! 仅依赖 `gpui` 核心渲染与输入原语，按四层职责清晰隔离为四个公开模块：
//! - `foundation`：深浅双主题令牌、字体栈常量、矢量 SVG 单色图标与物理弹簧动效原语；
//! - `layout`：Mica 分层表面容器、左侧 `NavigationView` 导航栏与 Magpie 设置布局容器；
//! - `widgets`：按钮、弹簧开关、滑动分段选择器、状态胶囊、步进滑块与模态/轻提示浮层；
//! - `input`：基于 `EntityInputHandler` 的纯 `gpui` 单行文本输入框（兼容 Wayland/X11 IME）。
//!
//! 同时在 crate 根提供常用类型的便捷重导出，支持按子模块或根路径灵活引入。

#![warn(missing_docs)]

pub mod foundation;
pub mod input;
pub mod layout;
pub mod widgets;

pub use foundation::{
    FluentTheme, FontStack, IconName, MONO_FONT_STACK, MotionTokens, RadiusTokens, ThemeMode,
    UI_FONT_STACK, decelerate_animation, disclosure_spring, effective_reduced_motion,
    entrance_transition, icon, icon_rotated, indicator_spring, spring_from_to, spring_to,
    toast_spring, toggle_spring,
};
pub use input::{FluentTextInput, TextInputEvent};
pub use layout::{
    NavItem, NavSection, disclosure_section, keycap_surface, mica_shell, mono_text, page_canvas,
    page_header, panel_interactive, panel_surface, settings_card, settings_group, sidebar_nav,
    sunken_well,
};
pub use widgets::{
    BadgeTone, ButtonVariant, SegmentOption, ToastTone, button, icon_button, modal_dialog,
    segmented_control, slider_row, slider_track, status_badge, toast_banner, toggle_switch,
};
