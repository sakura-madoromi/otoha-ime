//! Otoha Studio 极简 Fluent 2 / Magpie 控件库（纯 `gpui 0.3` 实现）。
//!
//! 本 crate 严格保持平台无关与零网络依赖，不引入 `#[cfg(target_os)]` 分支，
//! 仅依赖 `gpui` 核心渲染与输入原语，为 Otoha Studio 提供：
//! - `theme`：深浅双主题令牌、语义色、方向性边框与 Fluent 2 动效参数；
//! - `surface`：Mica 壳层、内嵌画布、方向性高光卡片、凹槽与键帽容器；
//! - `controls`：按钮、胶囊开关、分段选择器、语义状态胶囊与步进数值控件；
//! - `settings`：页头、设置分组、设置行卡片、折叠容器、模态弹窗与轻提示；
//! - `navigation`：左侧 `NavigationView` 导航栏（含 `3px × 16px` 选中主色竖条）；
//! - `text_input`：基于 `EntityInputHandler` 的纯 `gpui` 单行文本输入框（完整支持 IME 预编辑）。

#![warn(missing_docs)]

pub mod controls;
pub mod navigation;
pub mod overlay;
pub mod settings;
pub mod surface;
pub mod text_input;
pub mod theme;

pub use controls::{
    BadgeTone, ButtonVariant, SegmentOption, button, segmented_control, slider_row, slider_track,
    status_badge, toggle_switch,
};
pub use navigation::{NavItem, NavSection, sidebar_nav};
pub use settings::{
    ToastTone, disclosure_section, modal_dialog, page_header, settings_card, settings_group,
    toast_banner,
};
pub use surface::{keycap_surface, mica_shell, page_canvas, panel_interactive, panel_surface, sunken_well};
pub use text_input::{FluentTextInput, TextInputEvent};
pub use theme::{FluentTheme, MotionTokens, RadiusTokens, ThemeMode};
