//! 更新偏好读写、运行态快照、公告折叠、模型钉选与跨进程重读同步模块。
//!
//! 职责：承载 `UpdaterService` 全部本地状态与配置变更操作，不发起网络请求。
//! 边界：每次写盘均经 `ConfigStore`（持 `config.lock`）或 `mutate_persisted_state`（持 `updater_state.lock`）原子落盘。
//!
//! 许可证：GPL-3.0-or-later

use crate::{
    UpdaterService,
    error::UpdaterError,
    platform::{can_auto_update_app, current_arch, current_os},
    state::{load_state_from_disk, mutate_persisted_state},
    types::{
        AnnouncementEntry, ConsentSubmission, HeartbeatPayload, UpdaterSettingsPatch,
        UpdaterStateSnapshot,
    },
    verify::{
        announcement_matches, is_allowed_url, is_newer_version, strip_build_metadata,
        verify_catalog_envelope_with_keys,
    },
};
use anyhow::Result;
use chrono::Utc;
use otoha_protocol::types::{RuntimeConfig, UpdaterConfig, UpdaterConfigPatch};
use std::path::PathBuf;

impl UpdaterService {
    /// 获取供 Otoha Studio 与 CLI 展示的完整更新状态快照。
    pub fn snapshot(&self) -> UpdaterStateSnapshot {
        let g = self.inner.lock().unwrap();
        let now = Utc::now();
        let os = current_os();
        let effective_endpoint = self.effective_endpoint_from(&g.cfg);

        let preferred_app_release = g.catalog.as_ref().and_then(|cat| {
            let target_ver = cat
                .apps
                .preferred_by_channel
                .get(&g.cfg.channel)
                .map(String::as_str)
                .unwrap_or(cat.apps.preferred_version.as_str());
            cat.apps
                .releases
                .iter()
                .find(|r| r.version == target_ver && !r.yanked)
                .or_else(|| cat.apps.releases.iter().find(|r| r.preferred && !r.yanked))
                .cloned()
        });

        let app_update_available = preferred_app_release
            .as_ref()
            .is_some_and(|rel| is_newer_version(&self.app_version, &rel.version));

        let mut all_matching_announcements: Vec<AnnouncementEntry> = Vec::new();
        let mut active_announcements: Vec<AnnouncementEntry> = Vec::new();
        if let Some(cat) = &g.catalog {
            for ann in &cat.announcements {
                if announcement_matches(ann, os, &self.app_version, now) {
                    all_matching_announcements.push(ann.clone());
                    let dismissed = g
                        .state
                        .dismissed_announcement_ids
                        .iter()
                        .any(|id| id == &ann.id);
                    if !dismissed || !ann.dismissible {
                        active_announcements.push(ann.clone());
                    }
                }
            }
        }

        UpdaterStateSnapshot {
            app_version: self.app_version.clone(),
            os: os.to_owned(),
            arch: current_arch().to_owned(),
            can_auto_update_app: can_auto_update_app(),
            background_poller_active: self.is_background_poller_active(),
            poll_interval_secs: self.poll_interval_secs,
            endpoint_configured: !effective_endpoint.is_empty(),
            effective_endpoint,
            checking: g.checking,
            busy_task: g.busy_task.clone(),
            last_checked_at: g.state.last_checked_at.clone(),
            last_error: g.last_error.clone().or_else(|| g.state.last_error.clone()),
            verified_sig_format: g.verified_sig_format.clone(),
            verified_key_id: g.verified_key_id.clone(),
            verified_catalog_seq: g.state.last_verified_seq,
            settings: g.state.to_settings_view(&g.cfg),
            app_update_available,
            preferred_app_release,
            staged_app_update: g.state.staged_app_update.clone(),
            catalog: g.catalog.clone(),
            active_announcements,
            all_matching_announcements,
        }
    }

    /// 返回当前内存中已生效的 `UpdaterConfig` 副本（便于同步写回离线守护进程配置镜像）。
    pub fn current_updater_config(&self) -> UpdaterConfig {
        self.inner.lock().unwrap().cfg.clone()
    }

    /// 返回用户是否已完成首次联网授权决策。
    pub fn is_consent_decided(&self) -> bool {
        self.inner.lock().unwrap().cfg.consent_decided
    }

    /// 返回当前是否同时满足「已完成授权决策」且「已开启更新检测」。
    pub fn is_update_check_allowed(&self) -> bool {
        let g = self.inner.lock().unwrap();
        g.cfg.consent_decided && g.cfg.update_check_enabled
    }

    /// 从绑定的 `ConfigStore` 同步最新的 `updater` 配置镜像并归一化本地状态。
    pub fn sync_from_config_store(&self) {
        let cfg = self.config_store.snapshot().1.updater;
        let next_state = mutate_persisted_state(
            &self.state_io_lock,
            &self.state_path,
            cfg.telemetry_enabled,
            |_| {},
        );
        let mut g = self.inner.lock().unwrap();
        g.cfg = cfg;
        if let Ok(st) = next_state {
            g.state = st;
        }
    }

    /// 从磁盘重新读取 `config.json::updater` 与 `updater_state.json`，感知其他控制面进程写入的新状态。
    pub fn reload_from_disk(&self) {
        let disk_cfg = std::fs::read(self.config_store.path())
            .ok()
            .and_then(|b| serde_json::from_slice::<RuntimeConfig>(&b).ok())
            .map(|c| c.updater)
            .unwrap_or_else(|| self.config_store.snapshot().1.updater);
        let mut state = load_state_from_disk(&self.state_path, disk_cfg.telemetry_enabled);
        if let Some(staged) = &state.staged_app_update
            && (!PathBuf::from(&staged.path).is_file()
                || !is_newer_version(&self.app_version, &staged.version))
        {
            state.staged_app_update = None;
        }
        let (catalog, sig_fmt, key_id) = match &state.cached_envelope {
            Some(env) => match verify_catalog_envelope_with_keys(
                env,
                &self.trusted_keys,
                state.last_verified_seq,
                self.allow_loopback_http,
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
        let mut g = self.inner.lock().unwrap();
        g.cfg = disk_cfg;
        g.last_error = state.last_error.clone();
        g.state = state;
        g.catalog = catalog;
        g.verified_sig_format = sig_fmt;
        g.verified_key_id = key_id;
    }

    /// 保存首次联网授权选择（写入共享 `ConfigStore` 并同步本机匿名 UUID 生命周期）。
    pub fn submit_consent(&self, req: ConsentSubmission) -> Result<UpdaterStateSnapshot> {
        let patch = UpdaterConfigPatch {
            consent_decided: Some(true),
            update_check_enabled: Some(req.update_check_enabled),
            telemetry_enabled: Some(req.update_check_enabled && req.telemetry_enabled),
            auto_update_model: req.auto_update_model,
            ..Default::default()
        };
        let next_cfg = self.config_store.apply_updater_patch(patch)?;
        let next_state = mutate_persisted_state(
            &self.state_io_lock,
            &self.state_path,
            next_cfg.telemetry_enabled,
            |st| {
                st.last_error = None;
            },
        )?;
        {
            let mut g = self.inner.lock().unwrap();
            g.cfg = next_cfg;
            g.state = next_state;
            g.last_error = None;
        }
        Ok(self.snapshot())
    }

    /// 修改更新检测、匿名统计、频道与自定义端点偏好。
    pub fn update_settings(&self, patch: UpdaterSettingsPatch) -> Result<UpdaterStateSnapshot> {
        let mut reset_etag = false;
        let custom_endpoint_patch = if let Some(ep) = patch.custom_endpoint {
            let trimmed = ep.trim().trim_end_matches('/').to_owned();
            if !trimmed.is_empty() && !is_allowed_url(&trimmed, self.allow_loopback_http) {
                return Err(anyhow::Error::new(UpdaterError::invalid_argument(
                    "自定义更新服务地址必须为合法 https:// 链接",
                )));
            }
            reset_etag = true;
            Some(if trimmed.is_empty() {
                None
            } else {
                Some(trimmed)
            })
        } else {
            None
        };

        let cfg_patch = UpdaterConfigPatch {
            consent_decided: Some(true),
            update_check_enabled: patch.update_check_enabled,
            telemetry_enabled: patch.telemetry_enabled,
            auto_update_model: patch.auto_update_model,
            auto_update_packs: patch.auto_update_packs,
            model_update_scope: patch.model_update_scope,
            auto_download_app_update: patch
                .auto_download_app_update
                .map(|v| v && can_auto_update_app()),
            channel: patch.channel,
            pinned_model_id: None,
            custom_endpoint: custom_endpoint_patch,
        };
        let next_cfg = self.config_store.apply_updater_patch(cfg_patch)?;
        let clear_err = !next_cfg.update_check_enabled || reset_etag;
        let next_state = mutate_persisted_state(
            &self.state_io_lock,
            &self.state_path,
            next_cfg.telemetry_enabled,
            |st| {
                if reset_etag {
                    st.last_etag = None;
                }
                if clear_err {
                    st.last_error = None;
                }
            },
        )?;
        {
            let mut g = self.inner.lock().unwrap();
            g.cfg = next_cfg;
            g.state = next_state;
            if clear_err {
                g.last_error = None;
            }
        }
        Ok(self.snapshot())
    }

    /// 立即重新生成本地匿名随机 UUIDv4（仅当匿名统计处于开启状态时允许）。
    pub fn reset_telemetry_id(&self) -> Result<UpdaterStateSnapshot> {
        let telemetry_enabled = self.inner.lock().unwrap().cfg.telemetry_enabled;
        if !telemetry_enabled {
            return Err(anyhow::Error::new(UpdaterError::invalid_argument(
                "匿名活跃统计当前处于关闭状态，未分配匿名 ID",
            )));
        }
        let next_state = mutate_persisted_state(&self.state_io_lock, &self.state_path, true, |st| {
            st.client_id = Some(uuid::Uuid::new_v4().to_string());
            st.last_telemetry_utc_day = None;
        })?;
        self.inner.lock().unwrap().state = next_state;
        Ok(self.snapshot())
    }

    /// 预览严格 6 字段匿名活跃心跳 JSON 载荷（零网络副作用）。
    pub fn preview_telemetry_payload(&self, active_model_id: &str) -> HeartbeatPayload {
        let g = self.inner.lock().unwrap();
        HeartbeatPayload {
            client_id: g
                .state
                .client_id
                .clone()
                .unwrap_or_else(|| "<关闭态不分配 ID>".to_owned()),
            os: current_os().to_owned(),
            arch: current_arch().to_owned(),
            app_version: strip_build_metadata(&self.app_version).to_owned(),
            model_id: if active_model_id.trim().is_empty() {
                "none".to_owned()
            } else {
                active_model_id.trim().to_owned()
            },
            channel: g.cfg.channel.clone(),
        }
    }

    /// 将指定官方公告标记为已折叠并持久化。
    pub fn dismiss_announcement(&self, ann_id: &str) -> Result<UpdaterStateSnapshot> {
        let telemetry = self.inner.lock().unwrap().cfg.telemetry_enabled;
        let next_state =
            mutate_persisted_state(&self.state_io_lock, &self.state_path, telemetry, |st| {
                if !st.dismissed_announcement_ids.iter().any(|x| x == ann_id) {
                    st.dismissed_announcement_ids.push(ann_id.to_owned());
                }
            })?;
        self.inner.lock().unwrap().state = next_state;
        Ok(self.snapshot())
    }

    /// 清除内存与磁盘持久化的最近一次错误摘要。
    pub fn clear_last_error(&self) {
        let telemetry = self.inner.lock().unwrap().cfg.telemetry_enabled;
        self.persist_last_error(telemetry, None);
    }

    pub(crate) fn persist_last_error(&self, telemetry_enabled: bool, err: Option<String>) {
        let next_state = mutate_persisted_state(
            &self.state_io_lock,
            &self.state_path,
            telemetry_enabled,
            |st| {
                st.last_error = err.clone();
            },
        );
        let mut g = self.inner.lock().unwrap();
        if let Ok(st) = next_state {
            g.state = st;
        }
        g.last_error = err;
    }
}
