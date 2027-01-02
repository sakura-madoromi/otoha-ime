//! `otoha-cli` 薄型命令行控制面库（产出可执行文件 `otohactl`）。
//!
//! 职责：解析命令行参数并复用 `otoha-host` 与 `otoha-updater`，向离线 `otoha-daemon` 发起本机控制 IPC，
//! 同时在控制面直接完成签名更新目录拉取、资产下载验签与便携包原子安装切槽。
//! 边界：不持有模型推理代码，不重复实现安装器或 systemd 逻辑。
//!
//! 许可证：GPL-3.0-or-later

#![warn(missing_docs)]

/// 命令行参数定义、输出格式化与子命令分发层。
pub mod cli;

pub use otoha_host::{error, ipc, notify, service};
pub use otoha_updater::install;
