//! Otoha Studio 真实控制面后端（`LinuxRuntimeBackend`）。
//!
//! 严格实现 `state::StudioBackend` 契约，将界面操作直连主仓控制面双组件：
//! - `runtime_rpc`：经 `otoha-host` 本地 Unix Socket IPC 读写离线 `otoha-daemon`
//!   状态、配置、模型/SAE/扩展包、双拼方案、短语词库、统计与 Fcitx5 体检；
//! - `updater_ops`：进程内直调 `otoha-updater::UpdaterService`、`DaemonIpcUpdaterHost`
//!   与便携包原子安装器 `apply_linux_bundle`；
//! - `poller`：无窗托盘常驻期间运行的 6 小时轻量后台更新轮询线程（严格受隐私授权门控）。

pub mod poller;
mod runtime_config_ext;
#[cfg(test)]
mod runtime_config_tests;
mod runtime_ext_rpc;
mod runtime_metrics;
mod runtime_parse;
#[cfg(test)]
mod runtime_parse_tests;
mod runtime_patch_json;
mod runtime_rpc;
mod updater_catalog;
mod updater_ops;

use std::sync::{Arc, Mutex};

use anyhow::{Context, Result};
use otoha_host::service;
use otoha_updater::{UpdaterService, ipc_host::DaemonIpcUpdaterHost};

use crate::state::{StatsRange, StudioAction, StudioActionExt, StudioBackend, StudioSnapshot};

/// 对接本机 `otoha-host` 与 `otoha-updater` 的真实控制面后端实现。
pub struct LinuxRuntimeBackend {
    endpoint: String,
    app_version: String,
    updater: Arc<UpdaterService>,
    tokio_rt: Arc<tokio::runtime::Runtime>,
    stats_range: Mutex<StatsRange>,
    last_export_content: Mutex<Option<String>>,
}

impl LinuxRuntimeBackend {
    /// 打开默认本地 IPC 端点与 `UpdaterService`，并启动轻量单工作线程 Tokio 运行时。
    pub fn open_default() -> Result<Self> {
        let app_version = env!("OTOHA_BUILD_VERSION").to_owned();
        let endpoint = otoha_protocol::default_endpoint();
        let updater = Arc::new(
            UpdaterService::open_default(app_version.clone())
                .context("初始化本地 otoha-updater 服务失败")?,
        );
        let tokio_rt = Arc::new(
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(1)
                .thread_name("otoha-studio-updater")
                .enable_all()
                .build()
                .context("创建更新器异步运行时失败")?,
        );
        Ok(Self {
            endpoint,
            app_version,
            updater,
            tokio_rt,
            stats_range: Mutex::new(StatsRange::Days7),
            last_export_content: Mutex::new(None),
        })
    }

    /// 返回当前绑定的本机守护进程 IPC 端点路径。
    pub fn endpoint(&self) -> &str {
        &self.endpoint
    }

    /// 返回指向离线守护进程的 `DaemonIpcUpdaterHost` 回调适配器。
    pub fn ipc_host(&self) -> Arc<DaemonIpcUpdaterHost> {
        Arc::new(DaemonIpcUpdaterHost::new(
            self.endpoint.clone(),
            self.app_version.clone(),
        ))
    }

    /// 启动 6 小时后台静默更新轮询器（仅在 `consent_decided && update_check_enabled` 时发起检查）。
    pub fn start_background_poller(&self) {
        poller::start_background_poller(
            Arc::clone(&self.tokio_rt),
            Arc::clone(&self.updater),
            self.ipc_host(),
        );
    }

    fn current_stats_range(&self) -> StatsRange {
        *self.stats_range.lock().unwrap()
    }
}

impl StudioBackend for LinuxRuntimeBackend {
    fn fetch_snapshot(&self) -> Result<StudioSnapshot> {
        self.updater.reload_from_disk();
        let range = self.current_stats_range();
        let mut snap = runtime_rpc::fetch_daemon_snapshot(&self.endpoint, range);
        let upd_snap = self.updater.snapshot();
        snap.updater = updater_ops::map_updater_snapshot(&upd_snap, &self.updater);
        snap.updater_ext = updater_catalog::map_updater_extended(
            &upd_snap,
            &self.updater,
            snap.active_model_id.as_deref().unwrap_or(""),
            &snap.runtime_version,
        );
        snap.last_export_content = self.last_export_content.lock().unwrap().clone();
        snap.available_update_version = upd_snap
            .app_update_available
            .then(|| {
                upd_snap
                    .preferred_app_release
                    .as_ref()
                    .map(|r| r.version.clone())
            })
            .flatten();
        Ok(snap)
    }

    fn apply_action(&self, action: &StudioAction) -> Result<StudioSnapshot> {
        match action {
            StudioAction::SetStatsRange(range) => {
                *self.stats_range.lock().unwrap() = *range;
            }
            StudioAction::SubmitUpdateConsent { .. }
            | StudioAction::CheckUpdatesNow
            | StudioAction::UpdateUpdaterSettings { .. }
            | StudioAction::DownloadLatestModel
            | StudioAction::RollbackModel
            | StudioAction::UnpinModel
            | StudioAction::DownloadAppUpdate
            | StudioAction::ApplyStagedAppUpdate => {
                updater_ops::apply_updater_action(
                    &self.tokio_rt,
                    &self.updater,
                    self.ipc_host(),
                    &self.endpoint,
                    action,
                )?;
            }
            StudioAction::SwitchModel(model_id) => {
                runtime_rpc::apply_daemon_action(&self.endpoint, action)?;
                self.updater.note_manual_model_switch(model_id);
            }
            StudioAction::Ext(ext) => {
                if is_updater_ext(ext) {
                    updater_ops::apply_updater_action(
                        &self.tokio_rt,
                        &self.updater,
                        self.ipc_host(),
                        &self.endpoint,
                        action,
                    )?;
                } else if let Some(exported) = runtime_ext_rpc::apply_ext_daemon_action(
                    &self.endpoint,
                    ext,
                    self.current_stats_range(),
                )? {
                    *self.last_export_content.lock().unwrap() = Some(exported);
                }
            }
            _ => {
                runtime_rpc::apply_daemon_action(&self.endpoint, action)?;
            }
        }
        self.fetch_snapshot()
    }

    fn restart_runtime(&self) -> Result<StudioSnapshot> {
        let _ = service::restart_runtime(&self.endpoint)?;
        self.fetch_snapshot()
    }
}

fn is_updater_ext(ext: &StudioActionExt) -> bool {
    matches!(
        ext,
        StudioActionExt::DownloadOnlineModel(_)
            | StudioActionExt::DownloadOnlinePack { .. }
            | StudioActionExt::SetOfflineMode(_)
            | StudioActionExt::SetAutoUpdatePacks(_)
            | StudioActionExt::DismissAnnouncement(_)
            | StudioActionExt::ResetTelemetryId
    )
}
