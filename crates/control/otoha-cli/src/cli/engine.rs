//! `otohactl model` 与 SAE 特征补丁管理子命令处理模块。
//!
//! 职责：本地模型列表/导入/热切与 SAE 补丁操作经本机 IPC 调离线守护进程，远程目录与模型下载直调 `otoha-updater`。
//! 边界：下载校验完成后通过 `DaemonIpcUpdaterHost` 交由离线守护进程热挂载并同步模型钉选状态。
//!
//! 许可证：GPL-3.0-or-later

use super::{
    ModelCmd, ModelPatchCmd, OutputMode,
    dispatch::{
        RPC_MEDIUM, RPC_SHORT, block_on_updater, make_ipc_host, open_updater, updater_err_to_ctl,
    },
    emit_progress, emit_result,
};
use crate::{
    error::{CtlError, CtlResult},
    ipc::call_rpc,
};
use otoha_protocol::types::UpdateProgressEvent;
use otoha_updater::poller::UpdaterHostCallbacks;
use serde_json::{Value, json};
use std::fs;

fn resolve_target_model_id(ep: &str, explicit: Option<String>) -> CtlResult<String> {
    if let Some(id) = explicit
        && !id.trim().is_empty()
    {
        return Ok(id.trim().to_owned());
    }
    let st = call_rpc(ep, &json!({"type": "status"}), RPC_SHORT)?;
    let mid = st
        .get("model_id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_owned();
    if mid.is_empty() {
        return Err(CtlError::invalid_argument(
            "当前无活跃模型，请通过 --model <MODEL_ID> 显式指定目标 OMP 模型",
        ));
    }
    Ok(mid)
}

pub(super) fn handle_model(ep: &str, mode: OutputMode, action: ModelCmd) -> CtlResult<()> {
    match action {
        ModelCmd::List => {
            let val = call_rpc(ep, &json!({"type": "list_models"}), RPC_SHORT)?;
            emit_result(mode, &val, None);
            Ok(())
        }
        ModelCmd::Remote => {
            let upd = open_updater()?;
            let models = upd
                .snapshot()
                .catalog
                .map(|c| json!(c.models))
                .unwrap_or(Value::Null);
            emit_result(mode, &json!({"ok": true, "models": models}), None);
            Ok(())
        }
        ModelCmd::Import { path, switch } => {
            let mut val = call_rpc(
                ep,
                &json!({"type": "import_model", "source_path": path}),
                RPC_MEDIUM,
            )?;
            if switch
                && val["auto_activated"].as_bool() != Some(true)
                && let Some(mid) = val["model_id"].as_str().map(str::to_owned)
            {
                let sw = call_rpc(
                    ep,
                    &json!({"type": "switch_model", "model_id": mid}),
                    RPC_MEDIUM,
                )?;
                val["switched"] = json!(true);
                val["switch_result"] = sw;
            }
            emit_result(mode, &val, None);
            Ok(())
        }
        ModelCmd::Install {
            model_id,
            no_switch,
        } => {
            let upd = open_updater()?;
            let host = make_ipc_host(ep);
            let target_id = model_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .or_else(|| upd.snapshot().catalog.map(|c| c.models.preferred_model_id))
                .ok_or_else(|| {
                    CtlError::invalid_argument("尚未获取签名更新目录且未指定 model_id")
                })?;
            let (_, runtime_ver) = host.runtime_identity();
            let (entry, omp_path, _guard) = block_on_updater(upd.download_model_to_cache(
                &target_id,
                &runtime_ver,
                |ev| emit_progress(mode, &ev),
            ))?;
            emit_progress(
                mode,
                &UpdateProgressEvent {
                    kind: "model".to_owned(),
                    target_id: entry.model_id.clone(),
                    stage: "importing".to_owned(),
                    mirror_name: String::new(),
                    downloaded_bytes: entry.size_bytes,
                    total_bytes: entry.size_bytes,
                    percent: 100.0,
                    message: format!("正在校验并导入模型 {}...", entry.display_name),
                },
            );
            let installed_res = host.import_model_file(&omp_path, !no_switch);
            let _ = fs::remove_file(&omp_path);
            let installed_id = installed_res.map_err(CtlError::from_anyhow)?;
            if !no_switch {
                upd.note_manual_model_switch(&installed_id);
                host.sync_updater_config(&upd.current_updater_config());
            }
            upd.clear_last_error();
            let val = json!({
                "type": "updater_download_model",
                "ok": true,
                "model_id": installed_id,
                "switched": !no_switch,
                "snapshot": upd.snapshot(),
            });
            emit_result(mode, &val, None);
            Ok(())
        }
        ModelCmd::Switch { model_id } => {
            let val = call_rpc(
                ep,
                &json!({"type": "switch_model", "model_id": model_id}),
                RPC_MEDIUM,
            )?;
            if let Ok(upd) = open_updater() {
                let active_id = val["model_id"].as_str().unwrap_or(&model_id);
                upd.note_manual_model_switch(active_id);
                make_ipc_host(ep).sync_updater_config(&upd.current_updater_config());
            }
            emit_result(mode, &val, None);
            Ok(())
        }
        ModelCmd::Rollback => {
            let upd = open_updater()?;
            let prev_id = upd
                .previous_model_id()
                .ok_or_else(|| CtlError::invalid_argument("当前没有可回滚的上一版本模型记录"))?;
            let host = make_ipc_host(ep);
            let _ = host.switch_model(&prev_id).map_err(CtlError::from_anyhow)?;
            upd.note_manual_model_switch(&prev_id);
            host.sync_updater_config(&upd.current_updater_config());
            let val = json!({
                "type": "updater_rollback_model",
                "ok": true,
                "model_id": prev_id,
                "snapshot": upd.snapshot(),
            });
            emit_result(mode, &val, None);
            Ok(())
        }
        ModelCmd::Unpin => {
            let upd = open_updater()?;
            let snap = upd.unpin_model().map_err(updater_err_to_ctl)?;
            make_ipc_host(ep).sync_updater_config(&upd.current_updater_config());
            emit_result(
                mode,
                &json!({"type": "updater_unpin_model", "ok": true, "snapshot": snap}),
                None,
            );
            Ok(())
        }
        ModelCmd::Patch { action } => handle_model_patch(ep, mode, action),
    }
}

fn handle_model_patch(ep: &str, mode: OutputMode, action: ModelPatchCmd) -> CtlResult<()> {
    match action {
        ModelPatchCmd::List { model } => {
            let val = call_rpc(
                ep,
                &json!({"type": "list_sae_patches", "model_id": model}),
                RPC_SHORT,
            )?;
            let summary = if !mode.is_machine() {
                if let Some(arr) = val["patches"].as_array()
                    && !arr.is_empty()
                {
                    let lines: Vec<String> = arr
                        .iter()
                        .map(|p| {
                            let mark = if p["active"].as_bool().unwrap_or(false) {
                                "*"
                            } else {
                                " "
                            };
                            format!(
                                "[{mark}] {} / {} ({}, {} features, {} B)",
                                p["model_id"].as_str().unwrap_or("?"),
                                p["patch_id"].as_str().unwrap_or("?"),
                                p["source"].as_str().unwrap_or("?"),
                                p["total_features"].as_u64().unwrap_or(0),
                                p["size_bytes"].as_u64().unwrap_or(0),
                            )
                        })
                        .collect();
                    Some(lines.join("\n"))
                } else {
                    Some("当前未安装任何 SAE 特征补丁".to_owned())
                }
            } else {
                None
            };
            emit_result(mode, &val, summary.as_deref());
            Ok(())
        }
        ModelPatchCmd::Import {
            path,
            model,
            no_activate,
        } => {
            let val = call_rpc(
                ep,
                &json!({
                    "type": "import_sae_patch",
                    "model_id": model.unwrap_or_default(),
                    "source_path": path,
                    "auto_activate": !no_activate,
                }),
                RPC_MEDIUM,
            )?;
            let summary = (!mode.is_machine()).then(|| {
                let p = &val["patch"];
                format!(
                    "已导入 SAE 补丁 {} 到模型 {}（active={}）",
                    p["patch_id"].as_str().unwrap_or("?"),
                    p["model_id"].as_str().unwrap_or("?"),
                    p["active"].as_bool().unwrap_or(false)
                )
            });
            emit_result(mode, &val, summary.as_deref());
            Ok(())
        }
        ModelPatchCmd::Use { patch_id, model } => {
            let model_id = resolve_target_model_id(ep, model)?;
            let val = call_rpc(
                ep,
                &json!({"type": "activate_sae_patch", "model_id": model_id, "patch_id": patch_id}),
                RPC_SHORT,
            )?;
            emit_result(
                mode,
                &val,
                Some(&format!("已为模型 {model_id} 激活 SAE 补丁 {patch_id}")),
            );
            Ok(())
        }
        ModelPatchCmd::Disable { model } => {
            let model_id = resolve_target_model_id(ep, model)?;
            let val = call_rpc(
                ep,
                &json!({"type": "activate_sae_patch", "model_id": model_id, "patch_id": Value::Null}),
                RPC_SHORT,
            )?;
            emit_result(
                mode,
                &val,
                Some(&format!("已停用模型 {model_id} 的 SAE 特征补丁")),
            );
            Ok(())
        }
        ModelPatchCmd::Remove { patch_id, model } => {
            let model_id = resolve_target_model_id(ep, model)?;
            let val = call_rpc(
                ep,
                &json!({"type": "remove_sae_patch", "model_id": model_id, "patch_id": patch_id}),
                RPC_SHORT,
            )?;
            emit_result(
                mode,
                &val,
                Some(&format!("已删除模型 {model_id} 的外部 SAE 补丁 {patch_id}")),
            );
            Ok(())
        }
    }
}
