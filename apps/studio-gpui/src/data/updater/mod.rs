//! 更新器控制面桥接与 6 小时后台轮询器。
//!
//! 隔离封装对 `otoha-updater` 的全部进程内调用，确保所有联网检查与包下载
//! 均在控制面进程内执行并严格受用户隐私授权门控：
//! - `ops`：核心更新快照映射与下载/验签/回滚动作转发；
//! - `catalog`：在线模型/扩展包目录、公告、历史版本与匿名心跳预览映射；
//! - `poller`：无窗托盘常驻期间运行的 6 小时轻量后台轮询器。

pub(crate) mod catalog;
pub(crate) mod downloads;
pub(crate) mod ops;
pub mod poller;
