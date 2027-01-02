//! `otohactl` 顶层子命令派发器与公共控制面辅助函数。
//!
//! 职责：路由 `Snapshot`/`Status`/`Doctor`/`ApplyBundle` 并委派其余子命令至 `service`/`engine`/`data`/`update`。
//! 边界：无任何 `#[cfg(target_os)]` 分支；负责在 `Snapshot` 中合并离线守护进程快照与本地 `UpdaterService` 状态。
//!
//! 许可证：GPL-3.0-or-later

use super::{
    Cli, Commands, OutputMode, data, emit_result, engine, packs, service as svc_cmd, trace, update,
};
use crate::{
    error::{CtlError, CtlResult},
    install::{self, ApplyBundleOptions, InstallModePref},
    ipc::call_rpc,
    service,
};
use otoha_updater::{UpdaterService, error::UpdaterError, ipc_host::DaemonIpcUpdaterHost};
use serde_json::{Value, json};
use std::{
    future::Future,
    io::{self, Read},
    time::Duration,
};

pub(super) const RPC_SHORT: Duration = Duration::from_secs(5);
pub(super) const RPC_MEDIUM: Duration = Duration::from_secs(30);

pub(super) fn read_stdin_string() -> CtlResult<String> {
    let mut buf = String::new();
    io::stdin()
        .read_to_string(&mut buf)
        .map_err(|e| CtlError::invalid_argument(format!("读取标准输入失败：{e}")))?;
    Ok(buf)
}

pub(super) fn read_stdin_json() -> CtlResult<Value> {
    let raw = read_stdin_string()?;
    serde_json::from_str(&raw)
        .map_err(|e| CtlError::invalid_argument(format!("解析标准输入 JSON 失败：{e}")))
}

pub(super) fn open_updater() -> CtlResult<UpdaterService> {
    UpdaterService::open_default(env!("OTOHA_BUILD_VERSION").to_owned())
        .map_err(updater_err_to_ctl)
}

pub(super) fn make_ipc_host(ep: &str) -> DaemonIpcUpdaterHost {
    DaemonIpcUpdaterHost::new(ep, env!("OTOHA_BUILD_VERSION"))
}

pub(super) fn updater_err_to_ctl(err: anyhow::Error) -> CtlError {
    let ue = UpdaterError::from_anyhow(&err);
    CtlError::new(ue.code, ue.message)
}

pub(super) fn block_on_updater<F, T>(fut: F) -> CtlResult<T>
where
    F: Future<Output = anyhow::Result<T>>,
{
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| CtlError::internal(format!("初始化异步更新运行时失败：{e}")))?;
    rt.block_on(fut).map_err(updater_err_to_ctl)
}

pub(super) fn dispatch(cli: Cli) -> CtlResult<()> {
    let mode = cli.output_mode();
    let ep = cli.resolved_endpoint();
    match cli.command {
        Commands::Snapshot { tray } => handle_snapshot(&ep, mode, tray),
        Commands::Status => handle_status(&ep, mode),
        Commands::Doctor => handle_doctor(&ep, mode),
        Commands::Service { action } => svc_cmd::handle_service(&ep, mode, action),
        Commands::Model { action } => engine::handle_model(&ep, mode, action),
        Commands::Lexicon { action } => packs::handle_lexicon(&ep, mode, action),
        Commands::Rule { action } => packs::handle_rule(&ep, mode, action),
        Commands::Config { action } => data::handle_config(&ep, mode, action),
        Commands::Scheme { action } => data::handle_scheme(&ep, mode, action),
        Commands::Phrases { action } => data::handle_phrases(&ep, mode, action),
        Commands::Stats { action } => data::handle_stats(&ep, mode, action),
        Commands::Privacy { action } => data::handle_privacy(&ep, mode, action),
        Commands::Learning { action } => data::handle_learning(&ep, mode, action),
        Commands::Trace { action } => trace::handle_trace(&ep, mode, action),
        Commands::Update { action } => update::handle_update(&ep, mode, action),
        Commands::ApplyBundle {
            archive,
            staged_dir,
            version,
            sha256,
            size_bytes,
            mode: install_mode,
            gui,
            bootstrap,
            relaunch_studio,
            skip_service_restart,
            bin_dir,
        } => {
            let mode_pref = match install_mode.trim().to_ascii_lowercase().as_str() {
                "auto" => InstallModePref::Auto,
                "system" | "system_addon" => InstallModePref::System,
                "user" | "user_only" => InstallModePref::User,
                other => {
                    return Err(CtlError::invalid_argument(format!(
                        "不支持的安装模式：{other}（仅支持 auto | system | user）"
                    )));
                }
            };
            let opts = ApplyBundleOptions {
                archive_path: archive,
                staged_dir,
                version,
                expected_sha256: sha256,
                expected_size_bytes: size_bytes,
                mode: mode_pref,
                gui,
                bootstrap,
                relaunch_studio,
                skip_service_restart,
                endpoint: ep,
                bin_dir,
            };
            let outcome =
                install::apply_bundle(&opts).map_err(|e| CtlError::internal(format!("{e:#}")))?;
            let val = json!({
                "ok": true,
                "version": outcome.version,
                "message": outcome.message,
                "outcome": outcome,
            });
            emit_result(mode, &val, val["message"].as_str());
            Ok(())
        }
    }
}

fn handle_snapshot(ep: &str, mode: OutputMode, tray: bool) -> CtlResult<()> {
    let mut val = call_rpc(
        ep,
        &json!({"type": "get_studio_snapshot", "tray": tray}),
        RPC_SHORT,
    )?;
    if let Ok(upd) = open_updater() {
        let active_model = val["status"]["model_id"]
            .as_str()
            .unwrap_or("")
            .to_owned();
        let preview = json!(upd.preview_telemetry_payload(&active_model));
        if let Some(obj) = val.as_object_mut() {
            obj.insert("updater".to_owned(), json!(upd.snapshot()));
            obj.insert("telemetry_preview".to_owned(), preview);
        }
    }
    emit_result(mode, &val, None);
    Ok(())
}

fn handle_status(ep: &str, mode: OutputMode) -> CtlResult<()> {
    let val = call_rpc(ep, &json!({"type": "status"}), RPC_SHORT)?;
    let summary = if !mode.is_machine() {
        let ver = val["runtime_version"].as_str().unwrap_or("?");
        let ready = val["model_ready"].as_bool().unwrap_or(false);
        let mid = val["model_id"].as_str().unwrap_or("(待机)");
        let dag_tag = if val["supports_dag"].as_bool() == Some(true) {
            " · V2.1 DAG"
        } else {
            ""
        };
        let patch = val["active_sae_patch_id"]
            .as_str()
            .map(|p| format!(" · SAE补丁 {p}"))
            .unwrap_or_default();
        Some(format!(
            "otoha-runtime v{ver} · {} · 模型 {mid}{dag_tag}{patch}",
            if ready { "在线" } else { "待机" }
        ))
    } else {
        None
    };
    emit_result(mode, &val, summary.as_deref());
    Ok(())
}

fn handle_doctor(ep: &str, mode: OutputMode) -> CtlResult<()> {
    let svc = service::query_service_status(ep);
    let diag = call_rpc(ep, &json!({"type": "diagnostics"}), RPC_SHORT).ok();
    let frontend_checks = service::collect_frontend_doctor_checks();
    let val = json!({
        "ok": true,
        "service": svc,
        "diagnostics": diag,
        "frontend_checks": frontend_checks,
    });
    emit_result(mode, &val, None);
    Ok(())
}
