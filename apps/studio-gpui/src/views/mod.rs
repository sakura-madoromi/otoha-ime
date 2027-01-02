//! Otoha Studio 全部 7 个一级功能视图模块（严格按页面目录隔离）。
//!
//! 每个页面收口为 `views/<page>/mod.rs` 及其专属子模块，零同级重复文件：
//! - `models`：推理引擎、OMP 模型包、SAE 补丁与 OLP/ORP 扩展包；
//! - `schemes`：输入方案、双拼键位图谱与自定义 27 键编辑器弹窗；
//! - `lexicon`：用户短语、9 项内置快捷工具与自学习词条；
//! - `dashboard`：打字与推理效率数据统计；
//! - `preferences`：Magpie 风格全局偏好设置；
//! - `updates`：OpenPGP 签名更新中心、公告与心跳预览；
//! - `diagnostics`：前台与后台守护进程实时系统体检。

pub mod dashboard;
pub mod diagnostics;
pub mod lexicon;
pub mod models;
pub mod preferences;
pub mod schemes;
pub mod updates;
