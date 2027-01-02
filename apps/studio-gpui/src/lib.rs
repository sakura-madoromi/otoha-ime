//! Otoha Studio 原生桌面控制面（基于 `gpui 0.3` + `otoha-fluent`）。
//!
//! 采用四层解耦架构：
//! - `platform`：薄桌面宿主适配缝（单实例防多开、开机自启、安全外链与 `ksni` 系统托盘）；
//! - `state`：纯 Rust 状态机、`StudioBackend` 契约与界面私有偏好原子持久化；
//! - `backend`：对接本机 `otoha-host`（离线守护进程 IPC/体检/重启）与 `otoha-updater`（签名更新与 6h 轮询）的真实控制面实现；
//! - `ui`：基于 `otoha-fluent` 的窗口壳层与 7 个双轨视图（Magpie 设置页 × 控制面视图）。

#![warn(missing_docs)]

pub mod backend;
pub mod platform;
pub mod state;
pub mod ui;
