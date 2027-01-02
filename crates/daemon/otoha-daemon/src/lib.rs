//! Otoha 零网络离线本地推理守护进程核心库（产出可执行文件 `otoha-runtime`）。
//!
//! 职责：装配纯推理核心 `otoha-inference`、本地持久化 `otoha-storage` 与本地 IPC 协议 `otoha-protocol`，
//! 通过单一 Unix Domain Socket 提供低延迟 IME 组句、本地配置与模型/词库/规则/SAE 补丁热加载。
//! 核心不变量：严格零网络、零异步运行时（`tokio`），在线更新与签名下载统一由控制面 `otoha-updater` 承担。
//!
//! 许可证：GPL-3.0-or-later

#![warn(missing_docs)]

/// 离线子命令入口与参数分发层（`serve`/`infer`/`compose-eval`/`check`/`pack-olp`/`import` 等）。
pub mod cli;
/// 守护进程编排、共享状态、抢占式推理线程与本地 IPC 路由层。
pub mod daemon;
/// 服务端本地 Unix Domain Socket 监听与并发连接上限控制。
pub mod ipc;

/// 编译期注入的完整构建版本号（SemVer 2.0.0，含 `+g<7位hash>[.dirty]` 构建元数据）。
pub const BUILD_VERSION: &str = env!("OTOHA_BUILD_VERSION");
/// 编译期注入的 7 位 Git 提交短哈希（无 `.git` 且未设置 `OTOHA_GIT_COMMIT` 时为空串）。
pub const GIT_COMMIT: &str = env!("OTOHA_GIT_COMMIT");

// 统一重导出拆分后的领域 crate，保持库内与集成测试模块路径稳定
pub use otoha_inference::{
    composer, engine, inference, lexicon, model_spec, omp_archive, package, pinyin, rules, tools,
};
pub use otoha_protocol::{client as transport, messages as protocol};
pub use otoha_storage::{
    config, learning, paths, sae_patches, stats, trace, user_phrases as user_dict,
};
