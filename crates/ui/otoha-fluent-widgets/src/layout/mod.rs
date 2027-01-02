//! 分层材质表面、导航框架与 Magpie 设置布局原语。
//!
//! 统一封装桌面控制面骨架容器，不直接承载具体业务字段：
//! - `surface`：Mica 壳层、内嵌画布、方向性高光卡片、凹槽、键帽与等宽数字容器；
//! - `navigation`：左侧 `NavigationView` 导航栏与物理滑动主色指示条；
//! - `settings`：页头、设置分组、单行设置卡片与渐进披露折叠容器。

pub mod navigation;
pub mod settings;
pub mod surface;

pub use navigation::{NavItem, NavSection, sidebar_nav};
pub use settings::{disclosure_section, page_header, settings_card, settings_group};
pub use surface::{
    keycap_surface, mica_shell, mono_text, page_canvas, panel_interactive, panel_surface,
    sunken_well,
};
