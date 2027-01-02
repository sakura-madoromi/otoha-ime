//! Fluent 2 视觉基础层：主题令牌、字体栈、矢量图标与物理动效。
//!
//! 聚合所有控件与布局共享的底层基础原语，不含具体交互控件或页面容器实现：
//! - `theme`：深浅双主题色板、语义状态色、方向性边框与圆角阶梯；
//! - `fonts`：跨平台 CJK / OFL 无衬线正文与等宽字体回退栈常量；
//! - `icons`：内嵌纯 Rust 纤细单色矢量 SVG 图标集；
//! - `motion`：Fluent 2 物理弹簧预设、入场曲线与减弱动效门控。

pub mod fonts;
pub mod icons;
pub mod motion;
pub mod theme;

pub use fonts::{FontStack, MONO_FONT_STACK, UI_FONT_STACK};
pub use icons::{IconName, icon, icon_rotated};
pub use motion::{
    decelerate_animation, disclosure_spring, effective_reduced_motion, entrance_transition,
    indicator_spring, spring_from_to, spring_to, toast_spring, toggle_spring,
};
pub use theme::{FluentTheme, MotionTokens, RadiusTokens, ThemeMode};
