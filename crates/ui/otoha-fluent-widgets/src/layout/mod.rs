//! 分层材质表面、导航框架与 Magpie 设置布局原语。
//!
//! 统一封装桌面控制面骨架容器，不直接承载具体业务字段：
//! - `surface`：Mica 壳层、内嵌画布、方向性高光卡片、凹槽、实体键帽与等宽数字容器；
//! - `navigation`：左侧 `NavigationView` 导航栏、分组分割线、折叠态圆点与物理滑动主色指示条；
//! - `settings`：页头、设置分组、支持语义着重的单行设置卡片与真实固有高度渐进披露折叠容器。

mod collapsible;
pub mod navigation;
pub mod settings;
pub mod surface;

pub use navigation::{NavItem, NavSection, sidebar_nav};
pub use settings::{
    CardTone, disclosure_section, disclosure_section_toned, page_header, settings_card,
    settings_card_toned, settings_group,
};
pub use surface::{
    keycap_button, keycap_surface, mica_shell, mono_text, page_canvas, panel_interactive,
    panel_interactive_card, panel_surface, sunken_well,
};
