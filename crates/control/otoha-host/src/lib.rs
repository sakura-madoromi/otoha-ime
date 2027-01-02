//! Otoha 宿主机服务托管、本地 Unix Socket IPC、桌面通知与跨平台适配缝公共库（零网络、零 `tokio`、零 `pgp`）。
//!
//! 职责：作为控制面共享底层库，由 `otoha-updater`、`otoha-cli` 与 `otoha-studio` 复用，统一服务启停、
//! 二进制定位、本地 IPC 封装、前端体检与结构化错误码语义。
//! 核心不变量：严禁引入网络、异步或 OpenPGP 依赖；操作系统差异全部收口至 `platform` 模块。
//!
//! 许可证：GPL-3.0-or-later

#![warn(missing_docs)]

/// 控制面结构化错误类型与 `ErrorCode` 映射。
pub mod error;
/// 与本地 `otoha-runtime` 守护进程通信的同步 Unix Socket IPC 封装。
pub mod ipc;
/// 带冷却去重的桌面通知触发器。
pub mod notify;
/// 跨平台宿主机环境与服务托管 trait 适配缝（主仓内置 `linux` 与 `unsupported`）。
pub mod platform;
/// 守护进程生命周期编排、自动拉起重试与平台服务入口。
pub mod service;
