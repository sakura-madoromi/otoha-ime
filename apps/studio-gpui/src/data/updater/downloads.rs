//! 在线模型/扩展包下载、缓存清理、启停状态保留与 `otohactl apply-bundle` 委派执行器。
//!
//! 从 `data::updater::ops` 拆出以保持每个模块精炼（≤ 350 行）。

use std::fs;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use otoha_host::{ipc, service};
use otoha_protocol::types::UpdateProgressEvent;
use otoha_updater::{
    UpdaterService, ipc_host::DaemonIpcUpdaterHost, poller::UpdaterHostCallbacks,
};
use serde_json::{Value, json};

use crate::data::models::LiveProgress;
use crate::data::ExtensionPackKind;

/// RAII 进度守卫：确保任何路径（正常结束或报错返回）退出时自动清空实时进度。
pub(super) struct ProgressGuard {
    updater: Arc<UpdaterService>,
    live: Arc<Mutex<Option<LiveProgress>>>,
}

impl ProgressGuard {
    pub(super) fn new(
        updater: Arc<UpdaterService>,
        live: Arc<Mutex<Option<LiveProgress>>>,
    ) -> Self {
        Self { updater, live }
    }

    pub(super) fn publish(&self, ev: UpdateProgressEvent) {
        self.updater.publish_progress(ev.clone());
        *self.live.lock().unwrap() = Some(LiveProgress::from(ev));
    }
}

impl Drop for ProgressGuard {
    fn drop(&mut self) {
        self.updater.clear_progress();
        *self.live.lock().unwrap() = None;
    }
}

/// 下载、验签、导入在线模型，始终删除缓存临时文件并同步手动切换记录与配置镜像。
pub(super) fn download_and_install_model(
    tokio_rt: &tokio::runtime::Runtime,
    updater: &Arc<UpdaterService>,
    host: &Arc<DaemonIpcUpdaterHost>,
    live: &Arc<Mutex<Option<LiveProgress>>>,
    model_id: &str,
    auto_switch: bool,
) -> Result<()> {
    let guard = ProgressGuard::new(Arc::clone(updater), Arc::clone(live));
    let (_, runtime_ver) = host.runtime_identity();
    let (entry, omp_path, _lock) =
        tokio_rt.block_on(updater.download_model_to_cache(model_id, &runtime_ver, |ev| {
            guard.publish(ev);
        }))?;

    guard.publish(UpdateProgressEvent {
        kind: "model".to_owned(),
        target_id: entry.model_id.clone(),
        stage: "importing".to_owned(),
        mirror_name: String::new(),
        downloaded_bytes: entry.size_bytes,
        total_bytes: entry.size_bytes,
        percent: 100.0,
        message: format!("正在校验并导入模型 {}...", entry.display_name),
    });

    let imported = host.import_model_file(&omp_path, auto_switch);
    let _ = fs::remove_file(&omp_path);
    let installed_id = imported?;

    if auto_switch {
        updater.note_manual_model_switch(&installed_id);
        host.sync_updater_config(&updater.current_updater_config());
    }
    updater.clear_last_error();
    Ok(())
}

/// 下载并安装/热升级 OLP 词库包或 ORP 规则包：
/// - 若已安装则保留原有 `enabled` 状态（避免升级停用包时强制开启）；
/// - 发出 `"importing"` 实时进度阶段；
/// - 始终删除缓存临时文件并清除 `last_error`。
pub(super) fn download_and_install_pack(
    tokio_rt: &tokio::runtime::Runtime,
    updater: &Arc<UpdaterService>,
    host: &Arc<DaemonIpcUpdaterHost>,
    live: &Arc<Mutex<Option<LiveProgress>>>,
    kind: ExtensionPackKind,
    id: &str,
) -> Result<()> {
    let guard = ProgressGuard::new(Arc::clone(updater), Arc::clone(live));
    let (_, runtime_ver) = host.runtime_identity();
    let auto_enable = resolve_pack_auto_enable(host.endpoint(), kind, id);

    if kind == ExtensionPackKind::Lexicon {
        let (entry, olp_path, _lock) =
            tokio_rt.block_on(updater.download_lexicon_to_cache(id, &runtime_ver, |ev| {
                guard.publish(ev);
            }))?;
        guard.publish(UpdateProgressEvent {
            kind: "lexicon".to_owned(),
            target_id: entry.lexicon_id.clone(),
            stage: "importing".to_owned(),
            mirror_name: String::new(),
            downloaded_bytes: entry.size_bytes,
            total_bytes: entry.size_bytes,
            percent: 100.0,
            message: format!("正在校验并安装扩展词库 {}...", entry.display_name),
        });
        let res = host.import_lexicon_file(&olp_path, auto_enable);
        let _ = fs::remove_file(&olp_path);
        let _ = res?;
    } else {
        let (entry, orp_path, _lock) =
            tokio_rt.block_on(updater.download_rule_to_cache(id, &runtime_ver, |ev| {
                guard.publish(ev);
            }))?;
        guard.publish(UpdateProgressEvent {
            kind: "rule".to_owned(),
            target_id: entry.rule_id.clone(),
            stage: "importing".to_owned(),
            mirror_name: String::new(),
            downloaded_bytes: entry.size_bytes,
            total_bytes: entry.size_bytes,
            percent: 100.0,
            message: format!("正在校验并安装规则包 {}...", entry.display_name),
        });
        let res = host.import_rule_file(&orp_path, auto_enable);
        let _ = fs::remove_file(&orp_path);
        let _ = res?;
    }

    updater.clear_last_error();
    Ok(())
}

fn resolve_pack_auto_enable(endpoint: &str, kind: ExtensionPackKind, id: &str) -> bool {
    let (rpc_type, id_key) = if kind == ExtensionPackKind::Lexicon {
        ("list_lexicon_packs", "lexicon_id")
    } else {
        ("list_rule_packs", "rule_id")
    };
    let Ok(resp) = ipc::call_rpc(endpoint, &json!({"type": rpc_type}), Duration::from_secs(4)) else {
        return true;
    };
    resp["packs"]
        .as_array()
        .and_then(|arr| arr.iter().find(|p| p[id_key].as_str() == Some(id)))
        .and_then(|p| p["enabled"].as_bool())
        .unwrap_or(true)
}

/// 委派 `otohactl --json apply-bundle ... --gui --relaunch-studio` 执行暂存升级包安装，
/// 成功后置 `exit_requested = true` 提示壳层平滑退出。
pub(super) fn apply_staged_bundle_via_ctl(
    updater: &UpdaterService,
    version: &str,
    exit_requested: &AtomicBool,
) -> Result<()> {
    let prepared = updater.prepare_staged_app_update(version)?;
    let ctl_bin = service::locate_ctl_bin();
    let output = Command::new(&ctl_bin)
        .args([
            "--json",
            "apply-bundle",
            "--archive",
            &prepared.archive_path,
            "--version",
            &prepared.version,
            "--sha256",
            &prepared.sha256,
            "--size-bytes",
            &prepared.size_bytes.to_string(),
            "--gui",
            "--relaunch-studio",
        ])
        .stdin(Stdio::null())
        .output()
        .with_context(|| format!("调用 {} 执行升级失败", ctl_bin.display()))?;

    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if let Ok(val) = serde_json::from_str::<Value>(&stdout) {
        if output.status.success() && val["ok"].as_bool() == Some(true) {
            exit_requested.store(true, Ordering::Release);
            return Ok(());
        }
        if let Some(err) = val["error"].as_str() {
            bail!("{err}");
        }
    }
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
    if !stderr.is_empty() {
        bail!("{stderr}");
    }
    bail!("升级执行器退出异常（{}）", output.status);
}
