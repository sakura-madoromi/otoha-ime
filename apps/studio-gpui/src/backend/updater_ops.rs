//! `otoha-updater` 更新状态映射与在线下载/安装动作桥接。
//!
//! 直接在 Studio 控制面进程内调用 `UpdaterService`、`DaemonIpcUpdaterHost` 与
//! `otoha_updater::install::apply_linux_bundle`，绕开离线的 `otoha-daemon`。

use std::sync::Arc;

use anyhow::{Result, anyhow, bail};
use otoha_protocol::types::{ConsentSubmission, UpdaterSettingsPatch, UpdaterStateSnapshot};
use otoha_updater::{
    UpdaterService,
    install::{ApplyBundleOptions, InstallModePref, apply_linux_bundle},
    ipc_host::DaemonIpcUpdaterHost,
    poller::UpdaterHostCallbacks,
};

use crate::state::{
    ExtensionPackKind, StudioAction, StudioActionExt, UpdateChannel, UpdaterProgress,
    UpdaterSnapshot,
};

/// 将 `otoha-updater` 完整状态快照映射为 Studio 视图强类型 `UpdaterSnapshot`。
pub(super) fn map_updater_snapshot(
    raw: &UpdaterStateSnapshot,
    updater: &UpdaterService,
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
    let progress = updater.latest_progress().map(|ev| UpdaterProgress {
        stage: ev.stage,
        ratio: (ev.percent / 100.0).clamp(0.0, 1.0) as f32,
        detail: ev.message,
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

/// 在专属异步运行时上执行单条更新中心动作并按需同步离线守护进程配置镜像。
pub(super) fn apply_updater_action(
    tokio_rt: &tokio::runtime::Runtime,
    updater: &Arc<UpdaterService>,
    host: Arc<DaemonIpcUpdaterHost>,
    endpoint: &str,
    action: &StudioAction,
) -> Result<()> {
    match action {
        StudioAction::SubmitUpdateConsent { allow_updates, allow_telemetry } => {
            updater.submit_consent(ConsentSubmission {
                update_check_enabled: *allow_updates,
                telemetry_enabled: *allow_updates && *allow_telemetry,
                auto_update_model: None,
            })?;
            host.sync_updater_config(&updater.current_updater_config());
        }
        StudioAction::CheckUpdatesNow => {
            let (model_id, runtime_ver) = host.runtime_identity();
            tokio_rt.block_on(updater.check_now(&model_id, &runtime_ver, true))?;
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
            download_and_switch_model(tokio_rt, updater, &host, &model_id)?;
        }
        StudioAction::RollbackModel => {
            let prev = updater
                .previous_model_id()
                .ok_or_else(|| anyhow!("没有可回滚的历史模型槽位"))?;
            let _ = host.switch_model(&prev)?;
            updater.note_manual_model_switch(&prev);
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
            tokio_rt.block_on(updater.download_app_installer(&version, |ev| {
                updater.publish_progress(ev);
            }))?;
            updater.clear_progress();
        }
        StudioAction::ApplyStagedAppUpdate => {
            let snap = updater.snapshot();
            let staged_ver = snap
                .staged_app_update
                .as_ref()
                .map(|s| s.version.clone())
                .ok_or_else(|| anyhow!("尚无已下载并校验就绪的暂存应用更新包"))?;
            let prepared = updater.prepare_staged_app_update(&staged_ver)?;
            let opts = ApplyBundleOptions {
                archive_path: Some(prepared.archive_path.into()),
                staged_dir: None,
                version: prepared.version,
                expected_sha256: Some(prepared.sha256),
                expected_size_bytes: Some(prepared.size_bytes),
                mode: InstallModePref::Auto,
                gui: true,
                bootstrap: false,
                relaunch_studio: true,
                skip_service_restart: false,
                endpoint: endpoint.to_owned(),
                bin_dir: None,
            };
            let _ = apply_linux_bundle(&opts)?;
            let _ = updater.clear_staged_app_update(Some(&staged_ver));
        }
        StudioAction::Ext(ext) => apply_updater_ext_action(tokio_rt, updater, &host, ext)?,
        _ => bail!("非更新中心动作无法路由至 updater_ops"),
    }
    Ok(())
}

fn apply_updater_ext_action(
    tokio_rt: &tokio::runtime::Runtime,
    updater: &Arc<UpdaterService>,
    host: &Arc<DaemonIpcUpdaterHost>,
    ext: &StudioActionExt,
) -> Result<()> {
    match ext {
        StudioActionExt::DownloadOnlineModel(model_id) => {
            download_and_switch_model(tokio_rt, updater, host, model_id)?;
        }
        StudioActionExt::DownloadOnlinePack { kind, id } => {
            let (_, runtime_ver) = host.runtime_identity();
            if *kind == ExtensionPackKind::Lexicon {
                let (_e, path, _g) = tokio_rt.block_on(
                    updater.download_lexicon_to_cache(id, &runtime_ver, |ev| {
                        updater.publish_progress(ev);
                    }),
                )?;
                updater.clear_progress();
                let _ = host.import_lexicon_file(&path, true)?;
            } else {
                let (_e, path, _g) = tokio_rt.block_on(
                    updater.download_rule_to_cache(id, &runtime_ver, |ev| {
                        updater.publish_progress(ev);
                    }),
                )?;
                updater.clear_progress();
                let _ = host.import_rule_file(&path, true)?;
            }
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
        }
        StudioActionExt::ResetTelemetryId => {
            updater.reset_telemetry_id()?;
        }
        _ => {}
    }
    Ok(())
}

fn download_and_switch_model(
    tokio_rt: &tokio::runtime::Runtime,
    updater: &Arc<UpdaterService>,
    host: &Arc<DaemonIpcUpdaterHost>,
    model_id: &str,
) -> Result<()> {
    let (_, runtime_ver) = host.runtime_identity();
    let (_entry, omp_path, _guard) =
        tokio_rt.block_on(updater.download_model_to_cache(model_id, &runtime_ver, |ev| {
            updater.publish_progress(ev);
        }))?;
    updater.clear_progress();
    let (prev, new_id) = host.import_and_switch_model(&omp_path)?;
    updater.record_auto_model_swap(prev, &new_id);
    Ok(())
}
