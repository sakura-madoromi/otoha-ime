//! Otoha Studio 极简 Fluent 2 / Magpie 控件库（纯 `gpui 0.3` 实现）。
//!
//! 本 crate 严格保持平台无关与零网络依赖，不引入 `#[cfg(target_os)]` 分支，
//! 仅依赖 `gpui` 核心渲染与输入原语，为 Otoha Studio 提供：
//! - `theme`：深浅双主题令牌、语义色、环境光渐变、方向性边框与 Fluent 2 动效参数；
//! - `icons`：内嵌纯 Rust Lucide/Fluent 矢量 SVG 单色图标库；
//! - `motion`：物理弹簧预设、`EntranceNavigationTransition` 与减弱动效门控；
//! - `surface`：Mica 壳层、内嵌画布、方向性高光卡片、凹槽、键帽与等宽数字容器；
//! - `controls` / `animated_controls`：按钮、矢量图标按钮、弹簧开关、滑动分段选择器与状态胶囊；
//! - `settings` / `overlay`：页头、设置分组、设置行卡片、连续折叠容器、模态弹窗与轻提示；
//! - `navigation`：左侧 `NavigationView` 导航栏（含物理滑动 `3px × 16px` 主色竖条）；
//! - `text_input`：基于 `EntityInputHandler` 的纯 `gpui` 单行文本输入框（支持 IME 预编辑与聚焦底线）。

#![warn(missing_docs)]

pub mod animated_controls;
pub mod controls;
pub mod icons;
pub mod motion;
pub mod navigation;
pub mod overlay;
pub mod settings;
pub mod surface;
pub mod text_input;
pub mod theme;

pub use controls::{
    BadgeTone, ButtonVariant, SegmentOption, button, icon_button, segmented_control, slider_row,
    slider_track, status_badge, toggle_switch,
};
pub use icons::{IconName, icon, icon_rotated};
pub use motion::{
    decelerate_animation, disclosure_spring, effective_reduced_motion, entrance_transition,
    indicator_spring, spring_from_to, spring_to, toast_spring, toggle_spring,
};
pub use navigation::{NavItem, NavSection, sidebar_nav};
pub use settings::{
    ToastTone, disclosure_section, modal_dialog, page_header, settings_card, settings_group,
    toast_banner,
};
pub use surface::{
    keycap_surface, mica_shell, mono_text, page_canvas, panel_interactive, panel_surface,
    sunken_well,
};
pub use text_input::{FluentTextInput, TextInputEvent};
pub use theme::{FluentTheme, MotionTokens, RadiusTokens, ThemeMode};
