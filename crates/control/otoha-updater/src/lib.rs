//! `otoha-updater`：全工作区唯一含网络与 OpenPGP 验签依赖的控制面更新与便携安装核心库。
//!
//! 职责：提供签名更新目录拉取与离线验签、多镜像流式下载、匿名心跳（opt-in）、便携程序包原子安装与切槽回滚，
//! 并经 [`ipc_host::DaemonIpcUpdaterHost`] 向离线的 `otoha-daemon` 同步本地资产热加载。
//! 核心不变量：用户未完成首次显式同意（`consent_decided == false`）前绝不发起网络请求；跨进程并发写状态持有排他文件锁。
//!
//! 许可证：GPL-3.0-or-later

#![warn(missing_docs)]

/// 程序本体安装包下载、二次验签预备与暂存清理。
pub mod app;
/// 更新目录拉取、匿名心跳上报与自动更新目标决策。
pub mod catalog;
mod catalog_policy;
/// 多镜像流式下载器与防降级 HTTPS 客户端构造。
pub mod download;
/// 带稳定机器错误码的更新服务错误类型。
pub mod error;
/// 便携程序包安全解压、插件提权同步、槽位原子切换与 `BundleInstaller` 平台缝。
pub mod install;
/// 基于 `otoha-host` 本地 IPC 桥接离线 `otoha-daemon` 的宿主回调实现。
pub mod ipc_host;
mod model_pin;
/// 官方模型、OLP 词库包与 ORP 规则包下载器。
pub mod packs;
/// 平台标识与内建程序自更新能力探测。
pub mod platform;
/// 周期更新检查编排与可选后台异步轮询器。
pub mod poller;
/// Linux 自托管便携安装目录探测与安全阀。
pub mod portable;
/// 更新偏好读写、状态快照、公告折叠与模型钉选/回滚状态管理。
pub mod settings;
/// `updater_state.json` 跨进程加锁持久化与运行态归一化。
pub mod state;
/// 在线更新目录、进度与遥测共享数据结构重导出。
pub mod types;
/// OpenPGP 离线验签、目录不变式、SemVer 兼容性与文件 SHA-256 校验。
pub mod verify;

#[cfg(test)]
mod tests;

use self::{
    download::build_http_client,
    state::{UpdaterPersistedState, load_state_from_disk},
    types::{
        AppReleaseEntry, BinaryAsset, CatalogPayload, DEFAULT_UPDATE_POLL_INTERVAL_SECS,
        ModelReleaseEntry, UpdateProgressEvent,
    },
    verify::{
        COMPILE_TIME_UPDATE_BASE_URL, TrustedKeyRing, default_trusted_key_ring, is_newer_version,
        verify_catalog_envelope_with_keys,
    },
};
use anyhow::Result;
use otoha_protocol::types::UpdaterConfig;
use otoha_storage::{
    config::{ConfigStore, default_config_path},
    paths::{default_updater_state_path, default_updates_cache_dir},
};
use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};
use tokio::sync::broadcast;

pub(crate) const MAX_AUTO_MODEL_FAILURES: u32 = 3;
pub(crate) const MAX_CATALOG_RESPONSE_BYTES: usize = 1024 * 1024;

pub(crate) struct CheckingGuard<'a>(pub(crate) &'a Mutex<UpdaterInner>);
impl Drop for CheckingGuard<'_> {
    fn drop(&mut self) {
        if let Ok(mut g) = self.0.lock() {
            g.checking = false;
        }
    }
}

/// 并发下载任务占位 RAII 守卫，在任务完成或提前返回错误时自动清空 `busy_task`。
pub struct BusyTaskGuard<'a>(pub(crate) &'a Mutex<UpdaterInner>);
impl Drop for BusyTaskGuard<'_> {
    fn drop(&mut self) {
        if let Ok(mut g) = self.0.lock() {
            g.busy_task = None;
        }
    }
}

pub(crate) struct UpdaterInner {
    pub(crate) cfg: UpdaterConfig,
    pub(crate) state: UpdaterPersistedState,
    pub(crate) catalog: Option<CatalogPayload>,
    pub(crate) verified_sig_format: Option<String>,
    pub(crate) verified_key_id: Option<String>,
    pub(crate) checking: bool,
    pub(crate) busy_task: Option<String>,
    pub(crate) last_error: Option<String>,
}

/// 单次更新检查与自动更新目标决策的结果摘要。
#[derive(Debug, Clone)]
pub struct CheckOutcome {
    /// 用户尚未完成联网同意或关闭了更新检测，因此跳过本次网络请求。
    pub skipped_no_consent: bool,
    /// 未配置有效更新服务端点地址，跳过本次网络请求。
    pub skipped_no_endpoint: bool,
    /// 本次检查期间是否成功发送了今日 6 字段匿名心跳。
    pub telemetry_sent: bool,
    /// 决策出的待自动热更新模型条目（`None` 表示无需更新或已被钉选/退避）。
    pub auto_model_target: Option<ModelReleaseEntry>,
    /// 决策出的待静默预下载便携程序版本与平台资产。
    pub auto_app_target: Option<(AppReleaseEntry, BinaryAsset)>,
}

/// 控制面更新服务核心实例（供 `otoha-cli` 与 `otoha-studio` 直接调用）。
pub struct UpdaterService {
    pub(crate) config_store: Arc<ConfigStore>,
    pub(crate) state_path: PathBuf,
    pub(crate) cache_dir: PathBuf,
    pub(crate) app_version: String,
    default_endpoint: String,
    pub(crate) trusted_keys: TrustedKeyRing,
    pub(crate) allow_loopback_http: bool,
    pub(crate) http: reqwest::Client,
    pub(crate) state_io_lock: Mutex<()>,
    pub(crate) inner: Mutex<UpdaterInner>,
    pub(crate) background_poller_active: AtomicBool,
    pub(crate) poll_interval_secs: u64,
    progress_tx: broadcast::Sender<UpdateProgressEvent>,
    latest_progress: Mutex<Option<UpdateProgressEvent>>,
}

impl UpdaterService {
    /// 使用共享 `ConfigStore` 与默认运行态/缓存路径构造更新服务（采用 crate 基准版本号）。
    pub fn new(config_store: Arc<ConfigStore>) -> Result<Self> {
        Self::new_with_version(config_store, env!("CARGO_PKG_VERSION").to_owned())
    }

    /// 自动加载默认 `config.json` 并构造更新服务（供 `otoha-cli` 与 `otoha-studio` 直接使用，无需直接依赖 `otoha-storage`）。
    pub fn open_default(app_version: String) -> Result<Self> {
        let config_store = Arc::new(ConfigStore::load(default_config_path(), String::new()));
        Self::new_with_version(config_store, app_version)
    }

    /// 使用共享 `ConfigStore` 与显式构建版本号（含 `+g<hash>`）构造更新服务。
    pub fn new_with_version(config_store: Arc<ConfigStore>, app_version: String) -> Result<Self> {
        let state_path = default_updater_state_path();
        let cache_dir = default_updates_cache_dir();
        let default_endpoint = COMPILE_TIME_UPDATE_BASE_URL
            .unwrap_or("")
            .trim()
            .trim_end_matches('/')
            .to_owned();
        let trusted_keys = default_trusted_key_ring();
        let allow_loopback =
            std::env::var("OTOHA_ALLOW_LOOPBACK_UPDATE_HTTP").is_ok_and(|v| v == "1");
        Self::new_custom(
            config_store,
            state_path,
            cache_dir,
            app_version,
            default_endpoint,
            trusted_keys,
            allow_loopback,
        )
    }

    /// 可注入路径、公钥环与服务基址的构造函数（用于隔离测试与自定义部署）。
    #[allow(clippy::too_many_arguments)]
    pub fn new_custom(
        config_store: Arc<ConfigStore>,
        state_path: PathBuf,
        cache_dir: PathBuf,
        app_version: String,
        default_endpoint: String,
        trusted_keys: TrustedKeyRing,
        allow_loopback_http: bool,
    ) -> Result<Self> {
        let cfg = config_store.snapshot().1.updater;
        let mut state = load_state_from_disk(&state_path, cfg.telemetry_enabled);

        if let Some(staged) = &state.staged_app_update
            && (!PathBuf::from(&staged.path).is_file()
                || !is_newer_version(&app_version, &staged.version))
        {
            state.staged_app_update = None;
        }

        let (catalog, verified_sig_format, verified_key_id) = match &state.cached_envelope {
            Some(env) => match verify_catalog_envelope_with_keys(
                env,
                &trusted_keys,
                state.last_verified_seq,
                allow_loopback_http,
            ) {
                Ok(cat) => (
                    Some(cat),
                    Some(env.sig_format.clone()),
                    Some(env.key_id.clone()),
                ),
                Err(_) => (None, None, None),
            },
            None => (None, None, None),
        };

        let persisted_err = state.last_error.clone();
        let http = build_http_client(allow_loopback_http)?;
        let (progress_tx, _) = broadcast::channel(64);
        Ok(Self {
            config_store,
            state_path,
            cache_dir,
            app_version,
            default_endpoint: default_endpoint.trim_end_matches('/').to_owned(),
            trusted_keys,
            allow_loopback_http,
            http,
            state_io_lock: Mutex::new(()),
            inner: Mutex::new(UpdaterInner {
                cfg,
                state,
                catalog,
                verified_sig_format,
                verified_key_id,
                checking: false,
                busy_task: None,
                last_error: persisted_err,
            }),
            background_poller_active: AtomicBool::new(false),
            poll_interval_secs: DEFAULT_UPDATE_POLL_INTERVAL_SECS,
            progress_tx,
            latest_progress: Mutex::new(None),
        })
    }

    /// 返回当前 `updater_state.json` 持久化文件路径。
    pub fn state_path(&self) -> &PathBuf {
        &self.state_path
    }

    /// 返回底层绑定的 `config.json` 路径。
    pub fn config_path(&self) -> &PathBuf {
        self.config_store.path()
    }

    /// 返回当前进程内后台定时轮询任务是否处于活跃态。
    pub fn is_background_poller_active(&self) -> bool {
        self.background_poller_active.load(Ordering::Relaxed)
    }

    /// 返回周期更新检查间隔秒数（默认 6 小时）。
    pub fn poll_interval_secs(&self) -> u64 {
        self.poll_interval_secs
    }

    /// 返回当前信任公钥环中已加载的 OpenPGP 主密钥数量。
    pub fn trusted_key_count(&self) -> usize {
        self.trusted_keys.pgp_keys.len()
    }

    /// 广播并缓存最新一条下载或导入进度事件。
    pub fn publish_progress(&self, ev: UpdateProgressEvent) {
        if let Ok(mut guard) = self.latest_progress.lock() {
            *guard = Some(ev.clone());
        }
        let _ = self.progress_tx.send(ev);
    }

    /// 清除当前活跃进度快照（任务结束或中止时调用）。
    pub fn clear_progress(&self) {
        if let Ok(mut guard) = self.latest_progress.lock() {
            *guard = None;
        }
    }

    /// 返回当前进行中的最近一条进度事件（空闲时返回 `None`）。
    pub fn latest_progress(&self) -> Option<UpdateProgressEvent> {
        self.latest_progress.lock().ok().and_then(|g| g.clone())
    }

    /// 订阅当前进程内的进度广播通道。
    pub fn subscribe_progress(&self) -> broadcast::Receiver<UpdateProgressEvent> {
        self.progress_tx.subscribe()
    }

    pub(crate) fn effective_endpoint_from(&self, cfg: &UpdaterConfig) -> String {
        cfg.custom_endpoint
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(&self.default_endpoint)
            .trim()
            .trim_end_matches('/')
            .to_owned()
    }
}
