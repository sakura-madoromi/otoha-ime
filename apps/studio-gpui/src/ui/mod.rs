//! Otoha Studio GPUI 视图层（严格构建于 `otoha-fluent` 原语之上）。
//!
//! 完整包含共享控制器、主窗口壳层与 7 个正式双轨视图：
//! - `controller` / `app_shell`：跨窗口共享状态与 Wayland CSD / 左侧导航壳层；
//! - `models_view` / `schemes_view` / `stats_view` / `diagnostics_view`：控制面轨道视图；
//! - `preferences_view` / `lexicon_view` / `updates_view`：Magpie 设置轨道视图。

pub mod app_shell;
mod command_palette;
pub mod controller;
pub mod diagnostics_view;
mod inputs;
pub mod lexicon_view;
pub mod models_view;
mod preferences_sections;
pub mod preferences_view;
pub mod schemes_view;
mod shell_banners;
mod shell_chrome;
pub mod stats_view;
mod updates_cards;
pub mod updates_view;

pub use app_shell::StudioAppShell;
pub use controller::ShellController;
