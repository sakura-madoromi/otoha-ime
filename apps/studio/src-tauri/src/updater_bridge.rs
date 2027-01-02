//! Otoha Studio 控制面更新器直连桥接层。
//!
//! 职责：在 `apps/studio/src-tauri` 进程内托管 `UpdaterService` 与 `DaemonIpcUpdaterHost`，
//!       承接从 `otoha-daemon` 迁出后的更新目录、模型/词库/规则包下载与程序暂存校验。
//! 边界：仅作旧版 Tauri Studio 到控制面 `otoha-updater` 的过渡适配层，保持全部 Tauri 命令契约不变。
//!
//! 许可证：GPL-3.0-or-later

use crate::ctl;
use anyhow::Result;
use otoha_protocol::types::UpdateProgressEvent;
use otoha_updater::{
    UpdaterService,
    ipc_host::DaemonIpcUpdaterHost,
    poller::UpdaterHostCallbacks,
};
use serde_json::{Value, json};
use std::sync::Arc;
use tauri::{AppHandle, Emitter};

/// 挂载于 Tauri 应用态中的本地控制面更新服务句柄。
pub struct StudioUpdater(pub Arc<UpdaterService>);

impl StudioUpdater {
    /// 打开默认更新状态目录并构建更新服务实例。
    pub fn open() -> Result<Self> {
        let svc = UpdaterService::open_default(env!("OTOHA_BUILD_VERSION").to_owned())?;
        Ok(Self(Arc::new(svc)))
    }

    /// 构造对接离线 `otoha-runtime` 的 IPC 宿主回调实现。
    pub fn host(&self) -> Arc<DaemonIpcUpdaterHost> {
        Arc::new(DaemonIpcUpdaterHost::new(
            ctl::endpoint(),
            env!("OTOHA_BUILD_VERSION"),
        ))
    }

    /// 同步磁盘最新更新状态并返回完整快照 JSON。
    pub fn snapshot_json(&self) -> Value {
        self.0.reload_from_disk();
        serde_json::to_value(self.0.snapshot()).unwrap_or(Value::Null)
    }

    /// 返回严格 6 字段匿名遥测预览载荷 JSON。
    pub fn telemetry_preview_json(&self, active_model_id: &str) -> Value {
        serde_json::to_value(self.0.preview_telemetry_payload(active_model_id))
            .unwrap_or(Value::Null)
    }

    /// 将当前更新配置镜像异步回写至在线守护进程（忽略离线错误）。
    pub async fn sync_cfg_to_daemon(&self) {
        let host = self.host();
        let cfg = self.0.current_updater_config();
        let _ = tokio::task::spawn_blocking(move || host.sync_updater_config(&cfg)).await;
    }

    /// 查询当前离线守护进程的活跃模型与运行版本号（离线时回退本地构建版本）。
    pub async fn runtime_identity(&self) -> (String, String) {
        let host = self.host();
        tokio::task::spawn_blocking(move || host.runtime_identity())
            .await
            .unwrap_or_else(|_| (String::new(), env!("OTOHA_BUILD_VERSION").to_owned()))
    }
}

/// 向前端推送单条更新进度事件。
pub fn emit_progress(app: &AppHandle, ev: &UpdateProgressEvent) {
    let _ = app.emit("otoha-update-progress", ev);
}

/// 向前端推送更新任务完成收口事件。
pub fn emit_progress_done(app: &AppHandle, kind: &str, target_id: &str) {
    let _ = app.emit(
        "otoha-update-progress",
        json!({
            "kind": kind,
            "target_id": target_id,
            "stage": "done",
            "mirror_name": "",
            "downloaded_bytes": 0,
            "total_bytes": 0,
            "percent": 100.0,
            "message": "",
        }),
    );
}

/// 向前端推送更新任务失败收口事件。
pub fn emit_progress_error(app: &AppHandle, kind: &str, target_id: &str, message: &str) {
    let _ = app.emit(
        "otoha-update-progress",
        json!({
            "kind": kind,
            "target_id": target_id,
            "stage": "error",
            "mirror_name": "",
            "downloaded_bytes": 0,
            "total_bytes": 0,
            "percent": 0.0,
            "message": message,
        }),
    );
}
