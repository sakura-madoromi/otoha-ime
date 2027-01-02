//! Otoha Studio 真实控制面后端（`LinuxRuntimeBackend`）与离线守护进程 RPC 协议层。
//!
//! 严格实现 `data::StudioBackend` 契约，将界面操作直连主仓控制面双组件：
//! - `client` / `ext` / `config` / `metrics` / `parse` / `patch_json` / `trace`：经 `otoha-host`
//!   本地 Unix Socket IPC 读写离线 `otoha-daemon` 状态、配置、资产、词库、统计与 OpenPGP Trace；
//! - 联合 `data::updater` 在进程内直调 `otoha-updater` 与 6h 后台轮询器，并暴露非阻塞
//!   `Arc<Mutex<Option<LiveProgress>>>` 实时下载进度句柄。

pub(crate) mod assets;
pub(crate) mod client;
pub(crate) mod config;
pub(crate) mod ext;
pub(crate) mod metrics;
pub(crate) mod parse;
pub(crate) mod patch_json;
pub mod trace;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result};
use otoha_host::service;
use otoha_updater::{UpdaterService, ipc_host::DaemonIpcUpdaterHost};

use crate::data::models::{LiveProgress, TraceKeyInfo};
use crate::data::updater::{catalog, ops, poller};
use crate::data::{StatsRange, StudioAction, StudioActionExt, StudioBackend, StudioSnapshot};

/// 对接本机 `otoha-host` 与 `otoha-updater` 的真实控制面后端实现。
pub struct LinuxRuntimeBackend {
    endpoint: String,
    app_version: String,
    updater: Arc<UpdaterService>,
    tokio_rt: Arc<tokio::runtime::Runtime>,
    stats_range: Mutex<StatsRange>,
    last_export_content: Mutex<Option<String>>,
    last_imported_phrase_count: Mutex<Option<u64>>,
    last_validated_trace_key: Mutex<Option<TraceKeyInfo>>,
    live_progress: Arc<Mutex<Option<LiveProgress>>>,
    exit_requested: Arc<AtomicBool>,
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
            last_imported_phrase_count: Mutex::new(None),
            last_validated_trace_key: Mutex::new(None),
            live_progress: Arc::new(Mutex::new(None)),
            exit_requested: Arc::new(AtomicBool::new(false)),
        })
    }

    /// 返回当前绑定的本机守护进程 IPC 端点路径。
    pub fn endpoint(&self) -> &str {
        &self.endpoint
    }

    /// 返回可跨线程共享的实时下载/导入进度句柄。
    pub fn live_progress_handle(&self) -> Arc<Mutex<Option<LiveProgress>>> {
        Arc::clone(&self.live_progress)
    }

    /// 返回应用自更新移交 `otohactl apply-bundle` 后是否请求当前进程退出。
    pub fn is_exit_requested(&self) -> bool {
        self.exit_requested.load(Ordering::Acquire)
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
        let mut snap = client::fetch_daemon_snapshot(&self.endpoint, range);
        let upd_snap = self.updater.snapshot();
        snap.updater = ops::map_updater_snapshot(&upd_snap, &self.updater, &self.live_progress);
        snap.updater_ext = catalog::map_updater_extended(
            &upd_snap,
            &self.updater,
            snap.active_model_id.as_deref().unwrap_or(""),
            &snap.runtime_version,
        );
        snap.last_export_content = self.last_export_content.lock().unwrap().clone();
        snap.last_imported_phrase_count = *self.last_imported_phrase_count.lock().unwrap();
        snap.last_validated_trace_key = self.last_validated_trace_key.lock().unwrap().clone();
        snap.exit_requested = self.is_exit_requested();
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
                ops::apply_updater_action(
                    &self.tokio_rt,
                    &self.updater,
                    self.ipc_host(),
                    &self.live_progress,
                    &self.exit_requested,
                    action,
                )?;
            }
            StudioAction::SwitchModel(model_id) => {
                client::apply_daemon_action(&self.endpoint, action)?;
                self.updater.note_manual_model_switch(model_id);
                self.ipc_host()
                    .sync_updater_config(&self.updater.current_updater_config());
            }
            StudioAction::Ext(ext_act) => {
                if is_updater_ext(ext_act) {
                    ops::apply_updater_action(
                        &self.tokio_rt,
                        &self.updater,
                        self.ipc_host(),
                        &self.live_progress,
                        &self.exit_requested,
                        action,
                    )?;
                } else {
                    let outcome = ext::apply_ext_daemon_action(
                        &self.endpoint,
                        ext_act,
                        self.current_stats_range(),
                    )?;
                    if let Some(exported) = outcome.exported_stats {
                        *self.last_export_content.lock().unwrap() = Some(exported);
                    }
                    if let Some(count) = outcome.imported_phrase_count {
                        *self.last_imported_phrase_count.lock().unwrap() = Some(count);
                    }
                    if let Some(key_info) = outcome.validated_trace_key {
                        *self.last_validated_trace_key.lock().unwrap() = Some(key_info);
                    }
                }
            }
            _ => {
                client::apply_daemon_action(&self.endpoint, action)?;
            }
        }
        self.fetch_snapshot()
    }

    fn restart_runtime(&self) -> Result<StudioSnapshot> {
        let _ = service::restart_runtime(&self.endpoint)?;
        self.fetch_snapshot()
    }

    fn live_progress(&self) -> Option<LiveProgress> {
        self.live_progress.lock().unwrap().clone().or_else(|| {
            self.updater.latest_progress().map(LiveProgress::from)
        })
    }
}

fn is_updater_ext(ext: &StudioActionExt) -> bool {
    matches!(
        ext,
        StudioActionExt::DownloadOnlineModel(_)
            | StudioActionExt::DownloadOnlineModelWithOptions { .. }
            | StudioActionExt::DownloadOnlinePack { .. }
            | StudioActionExt::SubmitUpdateConsentFull { .. }
            | StudioActionExt::PatchUpdaterSettings { .. }
            | StudioActionExt::EnableOnlineAndFetchModel
            | StudioActionExt::DownloadAppUpdateVersion(_)
            | StudioActionExt::ApplyAppUpdateVersion(_)
            | StudioActionExt::SetOfflineMode(_)
            | StudioActionExt::SetAutoUpdatePacks(_)
            | StudioActionExt::DismissAnnouncement(_)
            | StudioActionExt::ResetTelemetryId
    )
}
