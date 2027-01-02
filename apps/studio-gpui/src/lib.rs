//! Otoha Studio 原生桌面控制面（基于 `gpui 0.3` + `otoha-fluent-widgets`）。
//!
//! 采用严格四层 `mod` 隔离架构：
//! - `platform`：薄桌面宿主适配缝（单实例防多开、开机自启、安全外链与 `ksni` 系统托盘）；
//! - `data`：纯 Rust 领域模型、动作、状态机、偏好持久化、守护进程 RPC 与签名更新控制面（零 GPUI 依赖）；
//! - `shell`：跨窗口共享控制器、主窗口壳层、标题栏、全局横幅与命令面板；
//! - `views`：7 个独立页面视图模块（每个页面收口为 `views/<page>/mod.rs` 及专属子模块）。

#![warn(missing_docs)]

pub mod data;
pub mod platform;
pub mod shell;
pub mod views;
