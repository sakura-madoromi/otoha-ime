//! 在线更新目录、签名信封、公告、进度与匿名遥测共享类型重导出。
//!
//! 职责：作为 `otoha-updater` 对外类型出口，全部结构体单一事实源位于 `otoha_protocol::types::updater`。
//! 边界：不新增独立定义，确保 CLI、Studio 与协议层字段严格零漂移。
//!
//! 许可证：GPL-3.0-or-later

pub use otoha_protocol::types::updater::*;
