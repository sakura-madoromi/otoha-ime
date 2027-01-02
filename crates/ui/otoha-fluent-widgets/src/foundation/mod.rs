//! Fluent 2 视觉基础层：主题令牌、方案 B2 字体栈、矢量图标与物理动效。
//!
//! 聚合所有控件与布局共享的底层基础原语，不含具体交互控件或页面容器实现：
//! - `theme`：深浅双主题色板、语义状态色、方向性边框与阴影阶梯、圆角与动效参数；
//! - `fonts`：内嵌 OFL 静态 `Geist`/`Geist Mono` TTF、系统字体运行期解析与灰度抗锯齿初始化；
//! - `icons`：内嵌纯 Rust 纤细单色矢量 SVG 图标集；
//! - `motion`：Fluent 2 物理弹簧预设、入场/退场曲线、`OverlayTransition` 与减弱动效门控。

pub mod fonts;
pub mod icons;
pub mod motion;
pub mod theme;

pub use fonts::{
    FontStack, MONO_FONT_PRIORITY, MONO_FONT_STACK, ResolvedFontStack, ResolvedTypography,
    UI_FONT_PRIORITY, UI_FONT_STACK, active_mono_font, active_ui_font, apply_mono, apply_ui,
    embedded_ofl_fonts, init_typography,
};
pub use icons::{IconName, icon, icon_rotated};
pub use motion::{
    OverlayPhase, OverlayTransition, accelerate_exit_animation, decelerate_animation,
    disclosure_spring, effective_reduced_motion, entrance_transition, indicator_spring,
    spring_from_to, spring_to, toast_spring, toggle_spring,
};
pub use theme::{FluentTheme, MotionTokens, RadiusTokens, ThemeMode};
