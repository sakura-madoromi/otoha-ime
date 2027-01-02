//! 无头单元测试支撑与契约测试集（仅在 `#[cfg(test)]` 下编译）。
//!
//! 集中收纳内存后端测试桩、模拟夹具以及状态机 / RPC 协议解析单元测试，
//! 与生产构建彻底隔离，确保发布二进制不包含任何模拟数据代码。

mod fixtures;
mod memory_actions;
pub mod memory_backend;
mod rpc_tests;
mod state_tests;

pub use memory_backend::MemoryBackend;
