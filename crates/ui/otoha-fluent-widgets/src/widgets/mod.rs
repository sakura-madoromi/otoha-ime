//! Fluent 2 原子交互控件与浮层提示集合。
//!
//! 每个控件独立成文件并保持单文件精炼清晰，覆盖桌面控制面全部原子交互：
//! - `button`：四类语义文本按钮与矢量图标按钮；
//! - `toggle`：物理弹簧驱动的 WinUI 3 胶囊开关；
//! - `segmented`：下沉轨道 + 单一持久滑动胶囊分段选择器；
//! - `badge`：六种 WCAG AA 语义状态胶囊；
//! - `slider`：只读比例进度条与步进数值调节行；
//! - `overlay`：居中模态对话框与弹簧上浮轻提示横幅。

pub mod badge;
pub mod button;
pub mod overlay;
pub mod segmented;
pub mod slider;
pub mod toggle;

pub use badge::{BadgeTone, status_badge};
pub use button::{ButtonVariant, button, icon_button};
pub use overlay::{ToastTone, modal_dialog, toast_banner};
pub use segmented::{SegmentOption, segmented_control};
pub use slider::{slider_row, slider_track};
pub use toggle::toggle_switch;
