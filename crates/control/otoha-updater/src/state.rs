//! 更新器运行态与验签目录缓存持久化（`updater_state.json`）。
//!
//! 职责：管理与单台设备绑定的易变更新状态（签名目录缓存、防回放序号、匿名 UUID、回滚记录与暂存包信息）。
//! 核心不变量：进程内 `Mutex` 与跨进程排他文件锁（同目录 `updater_state.lock`）双重串行化读写，
//! 确保 `otohactl` 与 `otoha-studio` 并发修改时原子安全且绝不丢失更新。
//!
//! 许可证：GPL-3.0-or-later

use crate::types::{SignedCatalogEnvelope, StagedAppUpdate, UpdaterSettingsView};
use anyhow::Result;
use otoha_protocol::{lock::lock_exclusive, types::UpdaterConfig};
use otoha_storage::paths::write_atomic_json_private;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
};

/// 持久化到 `updater_state.json` 的易变运行态与验签目录缓存。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UpdaterPersistedState {
    /// 可选匿名活跃统计随机 UUIDv4（仅在 `telemetry_enabled` 为 `true` 时生成）。
    #[serde(default)]
    pub client_id: Option<String>,
    /// 最近一次成功发送匿名心跳的 UTC 日期（`YYYY-MM-DD`）。
    #[serde(default)]
    pub last_telemetry_utc_day: Option<String>,
    /// 上一次自动模型更新前的旧模型 ID，用于一键回滚。
    #[serde(default)]
    pub previous_model_id: Option<String>,
    /// 最近一次由自动更新安装的新模型 ID。
    #[serde(default)]
    pub last_auto_updated_model_id: Option<String>,
    /// 已通过 OpenPGP 验签的最高目录防回放单调序号。
    #[serde(default)]
    pub last_verified_seq: u64,
    /// 最近一次已验签目录的发布时间戳（RFC3339）。
    #[serde(default)]
    pub last_verified_published_at: Option<String>,
    /// 最近一次在线检查完成时间（RFC3339）。
    #[serde(default)]
    pub last_checked_at: Option<String>,
    /// 最近一次目录 HTTP 响应的 `ETag`（用于 `If-None-Match` 轻量轮询）。
    #[serde(default)]
    pub last_etag: Option<String>,
    /// 用户已手工折叠的公告 ID 列表（最多保留最近 256 条）。
    #[serde(default)]
    pub dismissed_announcement_ids: Vec<String>,
    /// 各模型自动热更新连续失败计数（满 3 次自动退避）。
    #[serde(default)]
    pub failed_model_attempts: BTreeMap<String, u32>,
    /// 最近一次验签通过的原始目录签名信封缓存。
    #[serde(default)]
    pub cached_envelope: Option<SignedCatalogEnvelope>,
    /// 已下载并通过 SHA-256 核验的待安装便携程序包元数据。
    #[serde(default)]
    pub staged_app_update: Option<StagedAppUpdate>,
    /// 最近一次检查或下载失败的可读错误摘要。
    #[serde(default)]
    pub last_error: Option<String>,
}

impl UpdaterPersistedState {
    /// 归一化运行态字段并强制执行平台与隐私安全约束（如关闭遥测时清除 `client_id`）。
    pub fn sanitize(&mut self, telemetry_enabled: bool) {
        if !crate::platform::can_auto_update_app() {
            self.staged_app_update = None;
        }
        if telemetry_enabled && self.client_id.is_none() {
            self.client_id = Some(uuid::Uuid::new_v4().to_string());
        }
        if !telemetry_enabled {
            self.client_id = None;
            self.last_telemetry_utc_day = None;
        }
        if self.dismissed_announcement_ids.len() > 256 {
            let keep_from = self.dismissed_announcement_ids.len() - 256;
            self.dismissed_announcement_ids.drain(0..keep_from);
        }
    }

    /// 结合主配置 `UpdaterConfig` 生成面向 UI 与 CLI 的完整设置视图。
    pub fn to_settings_view(&self, cfg: &UpdaterConfig) -> UpdaterSettingsView {
        UpdaterSettingsView {
            consent_decided: cfg.consent_decided,
            update_check_enabled: cfg.update_check_enabled,
            telemetry_enabled: cfg.telemetry_enabled,
            client_id: self.client_id.clone(),
            last_telemetry_utc_day: self.last_telemetry_utc_day.clone(),
            auto_update_model: cfg.auto_update_model,
            auto_update_packs: cfg.auto_update_packs,
            model_update_scope: cfg.model_update_scope.clone(),
            auto_download_app_update: cfg.auto_download_app_update,
            channel: cfg.channel.clone(),
            pinned_model_id: cfg.pinned_model_id.clone(),
            previous_model_id: self.previous_model_id.clone(),
            last_auto_updated_model_id: self.last_auto_updated_model_id.clone(),
            custom_endpoint: cfg.custom_endpoint.clone(),
        }
    }
}

/// 返回指定 `updater_state.json` 对应的跨进程排他锁路径（同目录 `updater_state.lock`）。
pub fn state_lock_path_for(state_path: &Path) -> PathBuf {
    match state_path.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir.join("updater_state.lock"),
        _ => PathBuf::from("updater_state.lock"),
    }
}

/// 仅从磁盘只读加载 `updater_state.json` 并按 `telemetry_enabled` 归一化（不写盘）。
pub fn load_state_from_disk(state_path: &Path, telemetry_enabled: bool) -> UpdaterPersistedState {
    let mut st = fs::read(state_path)
        .ok()
        .and_then(|b| serde_json::from_slice::<UpdaterPersistedState>(&b).ok())
        .unwrap_or_default();
    st.sanitize(telemetry_enabled);
    st
}

/// 持进程内互斥锁与跨进程排他文件锁执行「读盘 -> 修改 -> 原子落盘」事务。
///
/// 副作用：创建或更新 `state_path` 及同目录 `updater_state.lock`；写盘失败时保留原文件内容。
pub fn mutate_persisted_state<F>(
    state_io_lock: &Mutex<()>,
    state_path: &Path,
    telemetry_enabled: bool,
    f: F,
) -> Result<UpdaterPersistedState>
where
    F: FnOnce(&mut UpdaterPersistedState),
{
    let _guard = state_io_lock.lock().unwrap();
    let lock_path = state_lock_path_for(state_path);
    let _file_lock = lock_exclusive(&lock_path)?;
    let mut state = load_state_from_disk(state_path, telemetry_enabled);
    f(&mut state);
    state.sanitize(telemetry_enabled);
    write_atomic_json_private(state_path, &state)?;
    Ok(state)
}
