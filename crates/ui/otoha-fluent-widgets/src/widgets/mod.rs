//! Fluent 2 原子交互控件与浮层提示集合。
//!
//! 每个控件独立成文件并保持单文件精炼清晰，覆盖桌面控制面全部原子交互：
//! - `button`：五类语义文本按钮、图文按钮与矢量图标按钮（零抖动按压反馈）；
//! - `toggle`：物理弹簧驱动的 WinUI 3 胶囊开关；
//! - `segmented`：真实测量可变宽度双弹簧滑动分段选择器（支持色点与禁用态）；
//! - `badge`：六种 WCAG AA 语义状态胶囊（带细语义边框与光学居中）；
//! - `slider`：只读比例进度条与等宽步进数值调节行；
//! - `overlay`：支持可配置宽度/关闭钮/入退场动效的模态对话框、顶锚定命令面板与轻提示横幅。

pub mod badge;
pub mod button;
pub mod overlay;
pub mod segmented;
pub mod slider;
pub mod toast;
pub mod toggle;

pub use badge::{BadgeTone, status_badge};
pub use button::{ButtonVariant, button, button_with_icon, icon_button};
pub use overlay::{
    ModalOptions, command_palette_overlay, modal_dialog, modal_dialog_with_options,
};
pub use segmented::{SegmentOption, segmented_control, segmented_control_disabled};
pub use slider::{slider_row, slider_track};
pub use toast::{ToastTone, toast_banner};
pub use toggle::toggle_switch;
