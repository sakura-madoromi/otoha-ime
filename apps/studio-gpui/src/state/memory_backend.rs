//! 内存模拟后端（`MemoryBackend`）与全 7 视图无头状态机单元测试。
//!
//! 用于在脱离真实 `otoha-runtime` 守护进程与图形显示服务的环境下，
//! 对偏好、托盘、模型/SAE/扩展包、更新中心、双拼自定义、词库短语与瘦身统计做完整单测。

use std::sync::Mutex;

use anyhow::{Result, bail};

use super::memory_fixtures::{build_online_snapshot, custom_keymap, stats_for_range};
use super::{
    DiagnosticCheck, DiagnosticSeverity, ModelSummary, SaePatchSummary, StatsSnapshot,
    StudioAction, StudioBackend, StudioSnapshot, UpdaterProgress, UserPhraseEntry,
};

/// 内存态 `StudioBackend` 实现，专供无头单元测试与离线原型预览使用。
pub struct MemoryBackend {
    inner: Mutex<StudioSnapshot>,
}

impl MemoryBackend {
    /// 构造默认在线的完整示例快照。
    pub fn sample_online() -> Self {
        Self {
            inner: Mutex::new(build_online_snapshot()),
        }
    }

    /// 构造离线状态的模拟后端，用于验证离线横幅与重启恢复流程。
    pub fn offline() -> Self {
        let mut snap = StudioSnapshot::default();
        snap.diagnostics.checks.push(DiagnosticCheck {
            id: "runtime_ipc".to_owned(),
            title: "推理守护进程 Unix Socket".to_owned(),
            severity: DiagnosticSeverity::Error,
            summary: "无法连接本地 OtohaRuntime 守护进程".to_owned(),
            suggestion: Some("点击右上角「重启后台守护进程」尝试恢复服务".to_owned()),
        });
        Self {
            inner: Mutex::new(snap),
        }
    }
}

impl StudioBackend for MemoryBackend {
    fn fetch_snapshot(&self) -> Result<StudioSnapshot> {
        Ok(self.inner.lock().unwrap().clone())
    }

    fn apply_action(&self, action: &StudioAction) -> Result<StudioSnapshot> {
        let mut snap = self.inner.lock().unwrap();
        let needs_runtime = !matches!(
            action,
            StudioAction::SubmitUpdateConsent { .. }
                | StudioAction::CheckUpdatesNow
                | StudioAction::UpdateUpdaterSettings { .. }
                | StudioAction::DownloadAppUpdate
                | StudioAction::ApplyStagedAppUpdate
                | StudioAction::UnpinModel
                | StudioAction::SetStatsRange(_)
                | StudioAction::Ext(_)
        );
        if needs_runtime && !snap.runtime_online {
            bail!("OtohaRuntime 当前离线，无法写入配置");
        }
        apply_action_inner(&mut snap, action)?;
        Ok(snap.clone())
    }

    fn restart_runtime(&self) -> Result<StudioSnapshot> {
        let mut snap = self.inner.lock().unwrap();
        snap.runtime_online = true;
        snap.model_ready = true;
        if snap.active_model_id.is_none() {
            snap.active_model_id = Some("otoha-zh-q4_k_m".to_owned());
        }
        snap.diagnostics.runtime_version = "0.5.0".to_owned();
        for check in &mut snap.diagnostics.checks {
            if check.id == "runtime_ipc" {
                check.severity = DiagnosticSeverity::Ok;
                check.summary = "守护进程已重启并恢复连接".to_owned();
                check.suggestion = None;
            }
        }
        Ok(snap.clone())
    }
}

fn apply_action_inner(snap: &mut StudioSnapshot, action: &StudioAction) -> Result<()> {
    match action {
        StudioAction::Refresh | StudioAction::RestartRuntime => {}
        StudioAction::SetEnabled(v) => snap.config.enabled = *v,
        StudioAction::SetPartialCompletion(v) => snap.config.partial_completion_enabled = *v,
        StudioAction::SetTraditional(v) => snap.config.traditional_chinese = *v,
        StudioAction::SetPrivacyMode(v) => snap.config.privacy_mode = *v,
        StudioAction::SetAutoPrivacyOnPassword(v) => snap.config.auto_privacy_on_password = *v,
        StudioAction::SetCandidatePageSize(n) => snap.config.candidate_page_size = (*n).clamp(3, 9),
        StudioAction::SetBeamWidth(n) => snap.config.beam_width = (*n).clamp(2, 8),
        StudioAction::SetInputScheme(id) => snap.config.input_scheme = id.clone(),
        StudioAction::SaveCustomKeymap { sh_key, ch_key, zh_key } => {
            if sh_key.len() != 1 || ch_key.len() != 1 || zh_key.len() != 1 {
                bail!("sh/ch/zh 声母键须为单个小写 ASCII 字母");
            }
            if let Some(custom) = snap.schemes.iter_mut().find(|s| s.id == "custom") {
                custom.keymap = custom_keymap(sh_key, ch_key, zh_key);
                custom.description = format!("自定义三声母：sh={sh_key}、ch={ch_key}、zh={zh_key}");
            }
            snap.config.input_scheme = "custom".to_owned();
        }
        StudioAction::SwitchModel(id) => {
            if !snap.models.iter().any(|m| m.id == *id) {
                bail!("未找到模型包: {id}");
            }
            for m in &mut snap.models {
                m.active = m.id == *id;
            }
            snap.active_model_id = Some(id.clone());
            snap.updater.pinned_model_id = Some(id.clone());
            snap.model_ready = true;
        }
        StudioAction::ImportLocalAsset(path) => {
            let trimmed = path.trim();
            if trimmed.is_empty() {
                bail!("本地导入路径不能为空");
            }
            let stem = trimmed.rsplit('/').next().unwrap_or(trimmed).to_owned();
            if stem.ends_with(".sae") {
                snap.sae_patches.push(SaePatchSummary {
                    id: stem.clone(),
                    name: format!("本地导入补丁 {stem}"),
                    target_model_id: snap.active_model_label().to_owned(),
                    active: false,
                    size_label: "2.1 MiB".to_owned(),
                });
            } else {
                snap.models.push(ModelSummary { id: stem, active: false, valid: true, compatible: true });
            }
        }
        StudioAction::ActivateSaePatch(id) => set_sae_active(&mut snap.sae_patches, id, true),
        StudioAction::DeactivateSaePatch(id) => set_sae_active(&mut snap.sae_patches, id, false),
        StudioAction::RemoveSaePatch(id) => snap.sae_patches.retain(|p| p.id != *id),
        StudioAction::TogglePack { id, enabled } => {
            if let Some(pack) = snap.packs.iter_mut().find(|p| p.id == *id) {
                pack.enabled = *enabled;
            }
        }
        StudioAction::SubmitUpdateConsent { allow_updates, allow_telemetry } => {
            snap.updater.consent_decided = true;
            snap.updater.update_check_enabled = *allow_updates;
            snap.updater.telemetry_enabled = *allow_updates && *allow_telemetry;
        }
        StudioAction::CheckUpdatesNow => {
            if !snap.updater.consent_decided || !snap.updater.update_check_enabled {
                bail!("尚未授权联网检查更新");
            }
            snap.updater.latest_app_version = Some("0.5.1".to_owned());
            snap.updater.latest_model_id = Some("otoha-zh-q4_k_m-v2".to_owned());
            snap.updater.last_checked_at = Some("刚刚".to_owned());
            snap.available_update_version = Some("0.5.1".to_owned());
        }
        StudioAction::UpdateUpdaterSettings {
            channel,
            auto_update_model,
            telemetry_enabled,
            custom_endpoint,
        } => {
            snap.updater.channel = *channel;
            snap.updater.auto_update_model = *auto_update_model;
            snap.updater.telemetry_enabled = snap.updater.update_check_enabled && *telemetry_enabled;
            snap.updater.custom_endpoint = custom_endpoint
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
        }
        StudioAction::DownloadLatestModel => {
            let next_id = snap.updater.latest_model_id.clone().unwrap_or_else(|| "otoha-zh-q4_k_m-v2".to_owned());
            if !snap.models.iter().any(|m| m.id == next_id) {
                snap.models.push(ModelSummary { id: next_id.clone(), active: false, valid: true, compatible: true });
            }
            for m in &mut snap.models {
                m.active = m.id == next_id;
            }
            snap.active_model_id = Some(next_id);
            snap.updater.can_rollback_model = true;
            snap.updater.progress = None;
        }
        StudioAction::RollbackModel => {
            if !snap.updater.can_rollback_model {
                bail!("没有可回滚的历史模型槽位");
            }
            if let Some(prev) = snap.models.iter().find(|m| !m.active).map(|m| m.id.clone()) {
                for m in &mut snap.models {
                    m.active = m.id == prev;
                }
                snap.active_model_id = Some(prev);
            }
        }
        StudioAction::UnpinModel => snap.updater.pinned_model_id = None,
        StudioAction::DownloadAppUpdate => {
            let ver = snap
                .updater
                .latest_app_version
                .clone()
                .unwrap_or_else(|| "0.5.1".to_owned());
            snap.updater.staged_app_version = Some(ver);
            snap.updater.progress = Some(UpdaterProgress {
                stage: "校验完成，等待应用".to_owned(),
                ratio: 1.0,
                detail: "OpenPGP 分离签名与 SHA-256 校验通过".to_owned(),
            });
        }
        StudioAction::ApplyStagedAppUpdate => {
            let Some(ver) = snap.updater.staged_app_version.take() else {
                bail!("尚无已就绪的暂存应用更新包");
            };
            snap.updater.current_version = ver;
            snap.updater.progress = None;
            snap.available_update_version = None;
        }
        StudioAction::AddUserPhrase { code, text } => {
            let (code, text) = (code.trim(), text.trim());
            if code.is_empty() || text.is_empty() {
                bail!("短语编码与正文均不能为空");
            }
            snap.user_phrases.push(UserPhraseEntry { code: code.to_owned(), text: text.to_owned(), weight: 100 });
        }
        StudioAction::RemoveUserPhrase { code, text } => {
            snap.user_phrases.retain(|p| !(p.code == *code && p.text == *text));
        }
        StudioAction::ForgetLearnedPhrase(text) => {
            snap.learned_phrases.retain(|p| p.text != *text);
        }
        StudioAction::ClearLearnedPhrases => snap.learned_phrases.clear(),
        StudioAction::SetStatsRange(range) => snap.stats = stats_for_range(*range),
        StudioAction::ResetStats => {
            let range = snap.stats.range;
            snap.stats = StatsSnapshot { range, ..StatsSnapshot::default() };
        }
        StudioAction::UpsertAppMode(rule) => {
            if let Some(existing) = snap.config.app_modes.iter_mut().find(|r| r.app_id == rule.app_id) {
                existing.mode = rule.mode.clone();
            } else {
                snap.config.app_modes.push(rule.clone());
            }
        }
        StudioAction::RemoveAppMode(app_id) => {
            snap.config.app_modes.retain(|r| r.app_id != *app_id);
        }
        StudioAction::Ext(ext) => super::memory_actions_ext::apply_ext_action(snap, ext)?,
    }
    Ok(())
}

fn set_sae_active(patches: &mut [SaePatchSummary], id: &str, active: bool) {
    for p in patches {
        if p.id == id {
            p.active = active;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::TrayAction;
    use crate::state::prefs::StudioUiPrefs;
    use crate::state::{AppModeRule, Route, StatsRange, StudioState, UpdateChannel};

    #[test]
    fn state_dispatches_preferences_tray_and_models_sae_packs() {
        let backend = MemoryBackend::sample_online();
        let mut state = StudioState::load(&backend, StudioUiPrefs::default());

        state.dispatch(&backend, StudioAction::SetCandidatePageSize(12));
        assert_eq!(state.snapshot.config.candidate_page_size, 9);
        state.dispatch_tray(&backend, TrayAction::TogglePrivacy);
        assert!(state.snapshot.config.privacy_mode);

        state.dispatch(&backend, StudioAction::ImportLocalAsset("/tmp/custom.sae".to_owned()));
        assert!(state.snapshot.sae_patches.iter().any(|p| p.id == "custom.sae"));
        state.dispatch(&backend, StudioAction::ActivateSaePatch("custom.sae".to_owned()));
        assert!(state.snapshot.sae_patches.iter().find(|p| p.id == "custom.sae").unwrap().active);
        state.dispatch(&backend, StudioAction::RemoveSaePatch("custom.sae".to_owned()));
        assert!(!state.snapshot.sae_patches.iter().any(|p| p.id == "custom.sae"));

        state.dispatch(&backend, StudioAction::TogglePack { id: "olp-zh-core".to_owned(), enabled: false });
        assert!(!state.snapshot.packs.iter().find(|p| p.id == "olp-zh-core").unwrap().enabled);

        state.dispatch(&backend, StudioAction::UpsertAppMode(AppModeRule { app_id: "kitty".to_owned(), mode: "ascii".to_owned() }));
        assert!(state.snapshot.config.app_modes.iter().any(|r| r.app_id == "kitty"));
    }

    #[test]
    fn state_covers_updates_schemes_lexicon_and_slim_stats() {
        let backend = MemoryBackend::sample_online();
        let mut state = StudioState::load(&backend, StudioUiPrefs::default());

        // 更新中心：未授权前拒绝联网检查。
        state.dispatch(&backend, StudioAction::CheckUpdatesNow);
        assert!(state.toast.is_some());
        state.dispatch(&backend, StudioAction::SubmitUpdateConsent { allow_updates: true, allow_telemetry: false });
        state.dispatch(&backend, StudioAction::CheckUpdatesNow);
        assert_eq!(state.snapshot.updater.latest_app_version.as_deref(), Some("0.5.1"));
        state.dispatch(&backend, StudioAction::UpdateUpdaterSettings {
            channel: UpdateChannel::Beta,
            auto_update_model: false,
            telemetry_enabled: true,
            custom_endpoint: Some("https://mirror.example.org".to_owned()),
        });
        assert_eq!(state.snapshot.updater.channel, UpdateChannel::Beta);
        state.dispatch(&backend, StudioAction::DownloadAppUpdate);
        state.dispatch(&backend, StudioAction::ApplyStagedAppUpdate);
        assert_eq!(state.snapshot.updater.current_version, "0.5.1");

        // 双拼方案与自定义键位。
        state.dispatch(&backend, StudioAction::SaveCustomKeymap {
            sh_key: "u".to_owned(), ch_key: "i".to_owned(), zh_key: "a".to_owned(),
        });
        assert_eq!(state.snapshot.config.input_scheme, "custom");

        // 词库与短语。
        state.dispatch(&backend, StudioAction::AddUserPhrase { code: "hi".to_owned(), text: "你好世界".to_owned() });
        assert!(state.snapshot.user_phrases.iter().any(|p| p.code == "hi"));
        state.dispatch(&backend, StudioAction::ForgetLearnedPhrase("音葉".to_owned()));
        state.dispatch(&backend, StudioAction::ClearLearnedPhrases);
        assert!(state.snapshot.learned_phrases.is_empty());

        // 瘦身统计时间窗切换与重置。
        state.dispatch(&backend, StudioAction::SetStatsRange(StatsRange::Days30));
        assert_eq!(state.snapshot.stats.range, StatsRange::Days30);
        assert!(state.snapshot.stats.total_chars > 0);
        state.dispatch(&backend, StudioAction::ResetStats);
        assert_eq!(state.snapshot.stats.total_chars, 0);
    }

    #[test]
    fn offline_backend_rejects_edits_until_restart_runtime() {
        let backend = MemoryBackend::offline();
        let mut state = StudioState::load(&backend, StudioUiPrefs::default());
        state.navigate(Route::Diagnostics);
        assert_eq!(state.snapshot.diagnostics.counts(), (0, 0, 1));
        state.dispatch(&backend, StudioAction::SetTraditional(true));
        assert!(state.toast.is_some());
        state.dispatch(&backend, StudioAction::RestartRuntime);
        assert!(state.snapshot.runtime_online);
        assert_eq!(state.snapshot.diagnostics.counts(), (1, 0, 0));
    }
}
