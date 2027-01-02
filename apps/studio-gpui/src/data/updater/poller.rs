//! 无窗托盘常驻期间的 6 小时轻量后台更新轮询器。
//!
//! 复用 `otoha_updater::poller::spawn_background_poller`，严格遵守隐私授权门控：
//! - 仅当 `consent_decided && update_check_enabled` 为真时才会向签名目录发起请求；
//! - 首次轮询延迟 90 秒以避开桌面登录高峰，此后每 6 小时检查一次并按用户策略静默追新。

use std::sync::Arc;
use std::time::Duration;

use otoha_updater::{
    UpdaterService, ipc_host::DaemonIpcUpdaterHost, poller::spawn_background_poller,
};

const INITIAL_POLL_DELAY: Duration = Duration::from_secs(90);

/// 在专属轻量异步运行时上启动后台周期更新轮询任务（幂等，已启动时不重复创建）。
pub fn start_background_poller(
    tokio_rt: Arc<tokio::runtime::Runtime>,
    updater: Arc<UpdaterService>,
    host: Arc<DaemonIpcUpdaterHost>,
) {
    if updater.is_background_poller_active() {
        return;
    }
    let _guard = tokio_rt.enter();
    let _handle = spawn_background_poller(updater, host, INITIAL_POLL_DELAY);
}
