//! `otoha-updater` 更新状态映射与在线检查/授权/下载/应用动作桥接。
//!
//! 严格对齐 `apps/studio/src-tauri/src/commands.rs`：
//! - `CheckUpdatesNow` 调用 `run_check_and_auto_apply(..., true, true, ...)`；
//! - `SubmitUpdateConsent` / `SubmitUpdateConsentFull` 尊重 `auto_update_model` 并在开启后后台触发首次检查；
//! - 所有更新偏好、回滚、公告关闭、重置 UUID 均回写 `host.sync_updater_config`；
//! - 全程实时更新共享 `Arc<Mutex<Option<LiveProgress>>>` 并在退出时由 RAII 守卫清空。

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use anyhow::{Result, anyhow, bail};
use otoha_protocol::types::{ConsentSubmission, UpdaterSettingsPatch, UpdaterStateSnapshot};
use otoha_updater::{
    UpdaterService,
    ipc_host::DaemonIpcUpdaterHost,
    poller::run_check_and_auto_apply,
};

use super::downloads::{
    ProgressGuard, apply_staged_bundle_via_ctl, download_and_install_model,
    download_and_install_pack,
};
use crate::data::models::LiveProgress;
use crate::data::{
    StudioAction, StudioActionExt, UpdateChannel, UpdaterProgress, UpdaterSnapshot,
};

/// 将 `otoha-updater` 完整状态快照与实时进度句柄映射为 Studio 视图强类型 `UpdaterSnapshot`。
pub(crate) fn map_updater_snapshot(
    raw: &UpdaterStateSnapshot,
    updater: &UpdaterService,
    live_progress: &Arc<Mutex<Option<LiveProgress>>>,
) -> UpdaterSnapshot {
    let channel = if raw.settings.channel == "beta" {
        UpdateChannel::Beta
    } else {
        UpdateChannel::Stable
    };
    let latest_app_version = raw.preferred_app_release.as_ref().map(|r| r.version.clone());
    let staged_app_version = raw.staged_app_update.as_ref().map(|s| s.version.clone());
    let latest_model_id = raw
        .catalog
        .as_ref()
        .map(|cat| cat.models.preferred_model_id.clone())
        .filter(|s| !s.is_empty());
    let progress = live_progress
        .lock()
        .unwrap()
        .as_ref()
        .map(UpdaterProgress::from)
        .or_else(|| {
            updater
                .latest_progress()
                .map(|ev| UpdaterProgress::from(&LiveProgress::from(ev)))
        });

    UpdaterSnapshot {
        current_version: raw.app_version.clone(),
        consent_decided: raw.settings.consent_decided,
        update_check_enabled: raw.settings.update_check_enabled,
        telemetry_enabled: raw.settings.telemetry_enabled,
        auto_update_model: raw.settings.auto_update_model,
        channel,
        custom_endpoint: raw.settings.custom_endpoint.clone(),
        pinned_model_id: raw.settings.pinned_model_id.clone(),
        latest_app_version,
        staged_app_version,
        latest_model_id,
        can_rollback_model: updater.previous_model_id().is_some(),
        last_checked_at: raw.last_checked_at.clone(),
        progress,
    }
}

/// 在专属异步运行时上执行单条更新中心动作并同步离线守护进程配置镜像。
pub(crate) fn apply_updater_action(
    tokio_rt: &Arc<tokio::runtime::Runtime>,
    updater: &Arc<UpdaterService>,
    host: Arc<DaemonIpcUpdaterHost>,
    live: &Arc<Mutex<Option<LiveProgress>>>,
    exit_requested: &Arc<AtomicBool>,
    action: &StudioAction,
) -> Result<()> {
    match action {
        StudioAction::SubmitUpdateConsent { allow_updates, allow_telemetry } => {
            submit_consent_and_maybe_check(
                tokio_rt,
                updater,
                &host,
                live,
                *allow_updates,
                *allow_telemetry,
                None,
            )?;
        }
        StudioAction::CheckUpdatesNow => {
            run_full_check(tokio_rt, updater, &host, live)?;
        }
        StudioAction::UpdateUpdaterSettings {
            channel,
            auto_update_model,
            telemetry_enabled,
            custom_endpoint,
        } => {
            updater.update_settings(UpdaterSettingsPatch {
                channel: Some(channel.as_key().to_owned()),
                auto_update_model: Some(*auto_update_model),
                telemetry_enabled: Some(*telemetry_enabled),
                custom_endpoint: Some(custom_endpoint.clone().unwrap_or_default()),
                ..UpdaterSettingsPatch::default()
            })?;
            host.sync_updater_config(&updater.current_updater_config());
        }
        StudioAction::DownloadLatestModel => {
            let snap = updater.snapshot();
            let model_id = snap
                .catalog
                .as_ref()
                .map(|c| c.models.preferred_model_id.clone())
                .filter(|s| !s.is_empty())
                .ok_or_else(|| anyhow!("请先检查更新以获取最新签名目录"))?;
            download_and_install_model(tokio_rt, updater, &host, live, &model_id, true)?;
        }
        StudioAction::RollbackModel => {
            let prev = updater
                .previous_model_id()
                .ok_or_else(|| anyhow!("没有可回滚的历史模型槽位"))?;
            let _ = host.switch_model(&prev)?;
            updater.note_manual_model_switch(&prev);
            host.sync_updater_config(&updater.current_updater_config());
        }
        StudioAction::UnpinModel => {
            updater.unpin_model()?;
            host.sync_updater_config(&updater.current_updater_config());
        }
        StudioAction::DownloadAppUpdate => {
            let snap = updater.snapshot();
            let version = snap
                .preferred_app_release
                .as_ref()
                .map(|r| r.version.clone())
                .ok_or_else(|| anyhow!("当前签名目录中未发现可用的应用更新版本"))?;
            download_app_version(tokio_rt, updater, live, &version)?;
        }
        StudioAction::ApplyStagedAppUpdate => {
            let snap = updater.snapshot();
            let staged_ver = snap
                .staged_app_update
                .as_ref()
                .map(|s| s.version.clone())
                .ok_or_else(|| anyhow!("尚无已下载并校验就绪的暂存应用更新包"))?;
            apply_staged_bundle_via_ctl(updater, &staged_ver, exit_requested)?;
        }
        StudioAction::Ext(ext) => {
            apply_updater_ext_action(tokio_rt, updater, &host, live, exit_requested, ext)?;
        }
        _ => bail!("非更新中心动作无法路由至 updater_ops"),
    }
    Ok(())
}

fn apply_updater_ext_action(
    tokio_rt: &Arc<tokio::runtime::Runtime>,
    updater: &Arc<UpdaterService>,
    host: &Arc<DaemonIpcUpdaterHost>,
    live: &Arc<Mutex<Option<LiveProgress>>>,
    exit_requested: &Arc<AtomicBool>,
    ext: &StudioActionExt,
) -> Result<()> {
    match ext {
        StudioActionExt::SubmitUpdateConsentFull {
            allow_updates,
            allow_telemetry,
            auto_update_model,
        } => {
            submit_consent_and_maybe_check(
                tokio_rt,
                updater,
                host,
                live,
                *allow_updates,
                *allow_telemetry,
                Some(*auto_update_model),
            )?;
        }
        StudioActionExt::PatchUpdaterSettings {
            channel,
            update_check_enabled,
            auto_update_model,
            auto_update_packs,
            model_update_scope,
            auto_download_app_update,
            telemetry_enabled,
            custom_endpoint,
        } => {
            updater.update_settings(UpdaterSettingsPatch {
                update_check_enabled: *update_check_enabled,
                telemetry_enabled: *telemetry_enabled,
                auto_update_model: *auto_update_model,
                auto_update_packs: *auto_update_packs,
                model_update_scope: model_update_scope.clone(),
                auto_download_app_update: *auto_download_app_update,
                channel: channel.map(|c| c.as_key().to_owned()),
                custom_endpoint: custom_endpoint.clone(),
            })?;
            host.sync_updater_config(&updater.current_updater_config());
        }
        StudioActionExt::EnableOnlineAndFetchModel => {
            updater.update_settings(UpdaterSettingsPatch {
                update_check_enabled: Some(true),
                auto_update_model: Some(true),
                ..UpdaterSettingsPatch::default()
            })?;
            host.sync_updater_config(&updater.current_updater_config());
            run_full_check(tokio_rt, updater, host, live)?;
        }
        StudioActionExt::DownloadOnlineModel(model_id) => {
            download_and_install_model(tokio_rt, updater, host, live, model_id, true)?;
        }
        StudioActionExt::DownloadOnlineModelWithOptions { model_id, auto_switch } => {
            download_and_install_model(tokio_rt, updater, host, live, model_id, *auto_switch)?;
        }
        StudioActionExt::DownloadOnlinePack { kind, id } => {
            download_and_install_pack(tokio_rt, updater, host, live, *kind, id)?;
        }
        StudioActionExt::DownloadAppUpdateVersion(version) => {
            download_app_version(tokio_rt, updater, live, version)?;
        }
        StudioActionExt::ApplyAppUpdateVersion(version) => {
            apply_staged_bundle_via_ctl(updater, version, exit_requested)?;
        }
        StudioActionExt::SetOfflineMode(offline) => {
            updater.update_settings(UpdaterSettingsPatch {
                update_check_enabled: Some(!*offline),
                telemetry_enabled: if *offline { Some(false) } else { None },
                ..UpdaterSettingsPatch::default()
            })?;
            host.sync_updater_config(&updater.current_updater_config());
        }
        StudioActionExt::SetAutoUpdatePacks(v) => {
            updater.update_settings(UpdaterSettingsPatch {
                auto_update_packs: Some(*v),
                ..UpdaterSettingsPatch::default()
            })?;
            host.sync_updater_config(&updater.current_updater_config());
        }
        StudioActionExt::DismissAnnouncement(id) => {
            updater.dismiss_announcement(id)?;
            host.sync_updater_config(&updater.current_updater_config());
        }
        StudioActionExt::ResetTelemetryId => {
            updater.reset_telemetry_id()?;
            host.sync_updater_config(&updater.current_updater_config());
        }
        _ => {}
    }
    Ok(())
}

fn submit_consent_and_maybe_check(
    tokio_rt: &Arc<tokio::runtime::Runtime>,
    updater: &Arc<UpdaterService>,
    host: &Arc<DaemonIpcUpdaterHost>,
    live: &Arc<Mutex<Option<LiveProgress>>>,
    allow_updates: bool,
    allow_telemetry: bool,
    auto_update_model: Option<bool>,
) -> Result<()> {
    let snap = updater.submit_consent(ConsentSubmission {
        update_check_enabled: allow_updates,
        telemetry_enabled: allow_updates && allow_telemetry,
        auto_update_model,
    })?;
    host.sync_updater_config(&updater.current_updater_config());
    if snap.settings.update_check_enabled && snap.endpoint_configured {
        let svc = Arc::clone(updater);
        let h = Arc::clone(host);
        let lp = Arc::clone(live);
        tokio_rt.spawn(async move {
            let guard = ProgressGuard::new(Arc::clone(&svc), lp);
            let _ = run_check_and_auto_apply(&svc, h.as_ref(), false, true, |ev| {
                guard.publish(ev);
            })
            .await;
        });
    }
    Ok(())
}

fn run_full_check(
    tokio_rt: &tokio::runtime::Runtime,
    updater: &Arc<UpdaterService>,
    host: &Arc<DaemonIpcUpdaterHost>,
    live: &Arc<Mutex<Option<LiveProgress>>>,
) -> Result<()> {
    let guard = ProgressGuard::new(Arc::clone(updater), Arc::clone(live));
    let _ = tokio_rt.block_on(run_check_and_auto_apply(
        updater,
        host.as_ref(),
        true,
        true,
        |ev| guard.publish(ev),
    ))?;
    Ok(())
}

fn download_app_version(
    tokio_rt: &tokio::runtime::Runtime,
    updater: &Arc<UpdaterService>,
    live: &Arc<Mutex<Option<LiveProgress>>>,
    version: &str,
) -> Result<()> {
    let guard = ProgressGuard::new(Arc::clone(updater), Arc::clone(live));
    tokio_rt.block_on(updater.download_app_installer(version, |ev| {
        guard.publish(ev);
    }))?;
    Ok(())
}
