//! 模型手动钉选、自动更新回滚记录与失败退避计数管理模块。
//!
//! 职责：处理 `note_manual_model_switch`、`unpin_model`、`record_auto_model_swap`、`record_auto_model_failure` 与 `previous_model_id`。
//! 边界：仅操作本地 `ConfigStore` 与加锁的 `updater_state.json`，不触发网络或模型文件搬运。
//!
//! 许可证：GPL-3.0-or-later

use crate::{UpdaterService, state::mutate_persisted_state, types::UpdaterStateSnapshot};
use anyhow::Result;
use otoha_protocol::types::UpdaterConfigPatch;

impl UpdaterService {
    /// 用户手动切换模型时同步钉选标记（切回首选模型则自动解钉）。
    pub fn note_manual_model_switch(&self, model_id: &str) {
        let (is_tracked_preferred, telemetry) = {
            let g = self.inner.lock().unwrap();
            let tracked = g.catalog.as_ref().is_some_and(|cat| {
                if model_id == cat.models.preferred_model_id {
                    return true;
                }
                if g.cfg.model_update_scope == "current_track" {
                    return cat
                        .models
                        .releases
                        .iter()
                        .find(|m| m.model_id == model_id)
                        .and_then(|m| cat.models.preferred_by_track.get(&m.track))
                        .is_some_and(|track_pref| track_pref == model_id);
                }
                false
            });
            (tracked, g.cfg.telemetry_enabled)
        };

        let next_pin = if is_tracked_preferred {
            None
        } else {
            Some(model_id.to_owned())
        };
        if let Ok(next_cfg) = self.config_store.apply_updater_patch(UpdaterConfigPatch {
            pinned_model_id: Some(next_pin),
            ..Default::default()
        }) {
            self.inner.lock().unwrap().cfg = next_cfg;
        }
        if let Ok(next_state) =
            mutate_persisted_state(&self.state_io_lock, &self.state_path, telemetry, |st| {
                st.last_auto_updated_model_id = None;
            })
        {
            self.inner.lock().unwrap().state = next_state;
        }
    }

    /// 解除手动模型钉选并清零失败退避记录，恢复自动跟随官方首选模型。
    pub fn unpin_model(&self) -> Result<UpdaterStateSnapshot> {
        let next_cfg = self.config_store.apply_updater_patch(UpdaterConfigPatch {
            pinned_model_id: Some(None),
            ..Default::default()
        })?;
        let next_state = mutate_persisted_state(
            &self.state_io_lock,
            &self.state_path,
            next_cfg.telemetry_enabled,
            |st| {
                st.failed_model_attempts.clear();
            },
        )?;
        {
            let mut g = self.inner.lock().unwrap();
            g.cfg = next_cfg;
            g.state = next_state;
        }
        Ok(self.snapshot())
    }

    /// 记录自动热更新完成后的上一模型 ID，支持用户一键回滚。
    pub fn record_auto_model_swap(&self, prev_model_id: Option<String>, new_model_id: &str) {
        let telemetry = self.inner.lock().unwrap().cfg.telemetry_enabled;
        if let Ok(next_state) =
            mutate_persisted_state(&self.state_io_lock, &self.state_path, telemetry, |st| {
                if let Some(prev) = prev_model_id.filter(|s| !s.is_empty() && s != new_model_id) {
                    st.previous_model_id = Some(prev);
                }
                st.last_auto_updated_model_id = Some(new_model_id.to_owned());
                st.failed_model_attempts.remove(new_model_id);
                st.last_error = None;
            })
        {
            let mut g = self.inner.lock().unwrap();
            g.state = next_state;
            g.last_error = None;
        }
    }

    /// 记录自动模型更新失败次数（满 3 次自动退避）并落盘错误摘要。
    pub fn record_auto_model_failure(&self, model_id: &str, err_msg: &str) {
        let telemetry = self.inner.lock().unwrap().cfg.telemetry_enabled;
        let err_owned = err_msg.to_owned();
        let next_state =
            mutate_persisted_state(&self.state_io_lock, &self.state_path, telemetry, |st| {
                let entry = st
                    .failed_model_attempts
                    .entry(model_id.to_owned())
                    .or_insert(0);
                *entry = entry.saturating_add(1);
                st.last_error = Some(err_owned.clone());
            });
        let mut g = self.inner.lock().unwrap();
        if let Ok(st) = next_state {
            g.state = st;
        }
        g.last_error = Some(err_owned);
    }

    /// 返回可用于自动更新回滚的上一模型 ID。
    pub fn previous_model_id(&self) -> Option<String> {
        self.inner.lock().unwrap().state.previous_model_id.clone()
    }
}
