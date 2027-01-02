//! Otoha Studio 极简 Fluent 2 / Magpie 控件库（纯 `gpui 0.3` 实现）。
//!
//! 本 crate 严格保持平台无关与零网络依赖，不引入 `#[cfg(target_os)]` 分支，
//! 仅依赖 `gpui` 核心渲染与输入原语，按四层职责清晰隔离为四个公开模块：
//! - `foundation`：深浅双主题令牌、方案 B2 静态 OFL 字体栈与灰度渲染初始化、矢量 SVG 图标与物理弹簧/退场状态机；
//! - `layout`：Mica 分层表面容器、左侧 `NavigationView` 导航栏与 Magpie 设置/真实高度折叠容器；
//! - `widgets`：零抖动按钮、弹簧开关、可变宽度双弹簧分段选择器、语义胶囊、步进滑块与可配置模态/命令面板浮层；
//! - `input`：基于 `EntityInputHandler` 的纯 `gpui` 单行文本输入框（支持掩码模式与多行粘贴容错）。

#![warn(missing_docs)]

pub mod foundation;
pub mod input;
pub mod layout;
pub mod widgets;

pub use foundation::{
    FluentTheme, FontStack, IconName, MONO_FONT_PRIORITY, MONO_FONT_STACK, MotionTokens,
    OverlayPhase, OverlayTransition, RadiusTokens, ResolvedFontStack, ResolvedTypography,
    ThemeMode, UI_FONT_PRIORITY, UI_FONT_STACK, accelerate_exit_animation, active_mono_font,
    active_ui_font, apply_mono, apply_ui, decelerate_animation, disclosure_spring,
    effective_reduced_motion, embedded_ofl_fonts, entrance_transition, icon, icon_rotated,
    indicator_spring, init_typography, spring_from_to, spring_to, toast_spring, toggle_spring,
};
pub use input::{FluentTextInput, TextInputEvent};
pub use layout::{
    CardTone, NavItem, NavSection, disclosure_section, disclosure_section_toned, keycap_button,
    keycap_surface, mica_shell, mono_text, page_canvas, page_header, panel_interactive,
    panel_interactive_card, panel_surface, settings_card, settings_card_toned, settings_group,
    sidebar_nav, sunken_well,
};
pub use widgets::{
    BadgeTone, ButtonVariant, ModalOptions, SegmentOption, ToastTone, button, button_with_icon,
    command_palette_overlay, icon_button, modal_dialog, modal_dialog_with_options,
    segmented_control, segmented_control_disabled, slider_row, slider_track, status_badge,
    toast_banner, toggle_switch,
};
