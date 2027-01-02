//! Otoha Studio Tauri 命令直连层：经本地 Unix Socket 直连离线 `otoha-runtime` 守护进程，
//! 并通过进程内控制面 [`StudioUpdater`] 承接在线更新与扩展包下载。
//!
//! 许可证：GPL-3.0-or-later

use crate::{
    ctl, prefs,
    tray::sync_tray,
    updater_bridge::{StudioUpdater, emit_progress, emit_progress_done, emit_progress_error},
};
use otoha_protocol::types::UpdateProgressEvent;
use otoha_updater::{
    poller::run_check_and_auto_apply,
    types::{ConsentSubmission, UpdaterSettingsPatch},
};
use serde_json::{Value, json};
use std::{
    fs::{self, OpenOptions},
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tauri::{AppHandle, Emitter, Manager, State};

const RPC_SHORT: Duration = Duration::from_secs(5);
const RPC_MEDIUM: Duration = Duration::from_secs(30);

async fn sync_tray_async(app: &AppHandle) {
    let app_h = app.clone();
    let _ = tauri::async_runtime::spawn_blocking(move || sync_tray(&app_h)).await;
}

async fn rpc_ok(req: Value, timeout: Duration) -> Result<Value, String> {
    ctl::rpc(req, timeout).await.map_err(|e| e.to_string())
}

/// 单次聚合获取引擎状态、配置、模型、SAE 补丁、词库/规则包、方案、服务托管态、更新目录与遥测预览。
#[tauri::command]
pub async fn get_studio_snapshot(updater: State<'_, StudioUpdater>) -> Result<Value, String> {
    let studio_version = env!("OTOHA_BUILD_VERSION");
    let updater_json = updater.snapshot_json();
    match ctl::rpc(json!({"type": "get_studio_snapshot", "tray": false}), RPC_SHORT).await {
        Ok(mut val) => {
            let active_model = val["status"]["model_id"]
                .as_str()
                .unwrap_or("")
                .to_owned();
            let telemetry_preview = updater.telemetry_preview_json(&active_model);
            if let Some(obj) = val.as_object_mut() {
                obj.insert("studio_version".to_owned(), json!(studio_version));
                obj.insert("updater".to_owned(), updater_json);
                obj.insert("telemetry_preview".to_owned(), telemetry_preview);
            }
            Ok(val)
        }
        Err(_) => Ok(json!({
            "ok": true,
            "runtime_online": false,
            "studio_version": studio_version,
            "status": Value::Null,
            "config": Value::Null,
            "models": Value::Null,
            "sae_patches": Value::Null,
            "lexicon_packs": Value::Null,
            "rule_packs": Value::Null,
            "schemes": Value::Null,
            "service": ctl::offline_service_status(),
            "updater": updater_json,
            "telemetry_preview": updater.telemetry_preview_json(""),
            "learning": Value::Null,
        })),
    }
}

#[tauri::command]
pub async fn get_status() -> Result<Value, String> {
    rpc_ok(json!({"type": "status"}), RPC_SHORT).await
}

#[tauri::command]
pub async fn get_config() -> Result<Value, String> {
    rpc_ok(json!({"type": "get_config"}), RPC_SHORT).await
}

#[tauri::command]
pub async fn update_config(app: AppHandle, patch: Value) -> Result<Value, String> {
    let res = rpc_ok(json!({"type": "update_config", "patch": patch}), RPC_MEDIUM).await?;
    sync_tray_async(&app).await;
    Ok(res)
}

#[tauri::command]
pub async fn list_models() -> Result<Value, String> {
    rpc_ok(json!({"type": "list_models"}), RPC_SHORT).await
}

#[tauri::command]
pub async fn switch_model(
    app: AppHandle,
    updater: State<'_, StudioUpdater>,
    model_id: String,
) -> Result<Value, String> {
    let res = rpc_ok(
        json!({"type": "switch_model", "model_id": model_id}),
        RPC_MEDIUM,
    )
    .await?;
    let active_id = res["model_id"].as_str().unwrap_or(&model_id);
    updater.0.note_manual_model_switch(active_id);
    updater.sync_cfg_to_daemon().await;
    let _ = app.emit("otoha-updater-changed", ());
    sync_tray_async(&app).await;
    Ok(res)
}

#[tauri::command]
pub async fn import_model(app: AppHandle, source_path: String) -> Result<Value, String> {
    let res = rpc_ok(
        json!({"type": "import_model", "source_path": source_path}),
        RPC_MEDIUM,
    )
    .await?;
    let _ = app.emit("otoha-updater-changed", ());
    sync_tray_async(&app).await;
    Ok(res)
}

#[tauri::command]
pub async fn list_sae_patches(model_id: Option<String>) -> Result<Value, String> {
    rpc_ok(
        json!({"type": "list_sae_patches", "model_id": model_id}),
        RPC_SHORT,
    )
    .await
}

#[tauri::command]
pub async fn import_sae_patch(
    app: AppHandle,
    model_id: String,
    source_path: String,
    auto_activate: bool,
) -> Result<Value, String> {
    let res = rpc_ok(
        json!({
            "type": "import_sae_patch",
            "model_id": model_id,
            "source_path": source_path,
            "auto_activate": auto_activate,
        }),
        RPC_MEDIUM,
    )
    .await?;
    let _ = app.emit("otoha-state-changed", ());
    Ok(res)
}

#[tauri::command]
pub async fn activate_sae_patch(
    app: AppHandle,
    model_id: String,
    patch_id: Option<String>,
) -> Result<Value, String> {
    let res = rpc_ok(
        json!({
            "type": "activate_sae_patch",
            "model_id": model_id,
            "patch_id": patch_id,
        }),
        RPC_SHORT,
    )
    .await?;
    let _ = app.emit("otoha-state-changed", ());
    Ok(res)
}

#[tauri::command]
pub async fn remove_sae_patch(
    app: AppHandle,
    model_id: String,
    patch_id: String,
) -> Result<Value, String> {
    let res = rpc_ok(
        json!({
            "type": "remove_sae_patch",
            "model_id": model_id,
            "patch_id": patch_id,
        }),
        RPC_SHORT,
    )
    .await?;
    let _ = app.emit("otoha-state-changed", ());
    Ok(res)
}

#[tauri::command]
pub async fn list_lexicon_packs() -> Result<Value, String> {
    rpc_ok(json!({"type": "list_lexicon_packs"}), RPC_SHORT).await
}

#[tauri::command]
pub async fn import_lexicon_pack(
    app: AppHandle,
    source_path: String,
    auto_enable: bool,
) -> Result<Value, String> {
    let res = rpc_ok(
        json!({
            "type": "import_lexicon_pack",
            "source_path": source_path,
            "auto_enable": auto_enable,
        }),
        RPC_MEDIUM,
    )
    .await?;
    let _ = app.emit("otoha-state-changed", ());
    Ok(res)
}

#[tauri::command]
pub async fn download_lexicon_pack(
    app: AppHandle,
    updater: State<'_, StudioUpdater>,
    lexicon_id: String,
    auto_enable: bool,
) -> Result<Value, String> {
    let (_, runtime_ver) = updater.runtime_identity().await;
    let app_prog = app.clone();
    let dl = updater
        .0
        .download_lexicon_to_cache(&lexicon_id, &runtime_ver, move |ev| {
            emit_progress(&app_prog, &ev);
        })
        .await;
    let (entry, olp_path, _guard) = match dl {
        Ok(res) => res,
        Err(e) => {
            emit_progress_done(&app, "lexicon", &lexicon_id);
            let _ = app.emit("otoha-updater-changed", ());
            return Err(e.to_string());
        }
    };
    emit_progress(
        &app,
        &UpdateProgressEvent {
            kind: "lexicon".to_owned(),
            target_id: entry.lexicon_id.clone(),
            stage: "importing".to_owned(),
            mirror_name: String::new(),
            downloaded_bytes: entry.size_bytes,
            total_bytes: entry.size_bytes,
            percent: 100.0,
            message: format!("正在校验并安装扩展词库 {}...", entry.display_name),
        },
    );
    let host = updater.host();
    let imported = tokio::task::spawn_blocking(move || {
        let res = host.import_lexicon_file(&olp_path, auto_enable);
        let _ = fs::remove_file(&olp_path);
        res
    })
    .await
    .map_err(|e| format!("导入扩展词库任务异常：{e}"))
    .and_then(|r| r.map_err(|e| e.to_string()));
    emit_progress_done(&app, "lexicon", &lexicon_id);
    match imported {
        Ok(val) => {
            updater.0.clear_last_error();
            let _ = app.emit("otoha-state-changed", ());
            let _ = app.emit("otoha-updater-changed", ());
            Ok(json!({
                "type": "updater_download_lexicon",
                "ok": true,
                "lexicon_id": val["lexicon_id"],
                "version": val["version"],
                "enabled": val["enabled"],
                "packs": val["packs"],
                "snapshot": updater.0.snapshot(),
            }))
        }
        Err(err) => {
            let _ = app.emit("otoha-updater-changed", ());
            Err(err)
        }
    }
}

#[tauri::command]
pub async fn remove_lexicon_pack(app: AppHandle, lexicon_id: String) -> Result<Value, String> {
    let res = rpc_ok(
        json!({"type": "remove_lexicon_pack", "lexicon_id": lexicon_id}),
        RPC_MEDIUM,
    )
    .await?;
    let _ = app.emit("otoha-state-changed", ());
    Ok(res)
}

#[tauri::command]
pub async fn list_rule_packs() -> Result<Value, String> {
    rpc_ok(json!({"type": "list_rule_packs"}), RPC_SHORT).await
}

#[tauri::command]
pub async fn import_rule_pack(
    app: AppHandle,
    source_path: String,
    auto_enable: bool,
) -> Result<Value, String> {
    let res = rpc_ok(
        json!({
            "type": "import_rule_pack",
            "source_path": source_path,
            "auto_enable": auto_enable,
        }),
        RPC_MEDIUM,
    )
    .await?;
    let _ = app.emit("otoha-state-changed", ());
    Ok(res)
}

#[tauri::command]
pub async fn download_rule_pack(
    app: AppHandle,
    updater: State<'_, StudioUpdater>,
    rule_id: String,
    auto_enable: bool,
) -> Result<Value, String> {
    let (_, runtime_ver) = updater.runtime_identity().await;
    let app_prog = app.clone();
    let dl = updater
        .0
        .download_rule_to_cache(&rule_id, &runtime_ver, move |ev| {
            emit_progress(&app_prog, &ev);
        })
        .await;
    let (entry, orp_path, _guard) = match dl {
        Ok(res) => res,
        Err(e) => {
            emit_progress_done(&app, "rule", &rule_id);
            let _ = app.emit("otoha-updater-changed", ());
            return Err(e.to_string());
        }
    };
    emit_progress(
        &app,
        &UpdateProgressEvent {
            kind: "rule".to_owned(),
            target_id: entry.rule_id.clone(),
            stage: "importing".to_owned(),
            mirror_name: String::new(),
            downloaded_bytes: entry.size_bytes,
            total_bytes: entry.size_bytes,
            percent: 100.0,
            message: format!("正在校验并安装规则包 {}...", entry.display_name),
        },
    );
    let host = updater.host();
    let imported = tokio::task::spawn_blocking(move || {
        let res = host.import_rule_file(&orp_path, auto_enable);
        let _ = fs::remove_file(&orp_path);
        res
    })
    .await
    .map_err(|e| format!("导入规则包任务异常：{e}"))
    .and_then(|r| r.map_err(|e| e.to_string()));
    emit_progress_done(&app, "rule", &rule_id);
    match imported {
        Ok(val) => {
            updater.0.clear_last_error();
            let _ = app.emit("otoha-state-changed", ());
            let _ = app.emit("otoha-updater-changed", ());
            Ok(json!({
                "type": "updater_download_rule",
                "ok": true,
                "rule_id": val["rule_id"],
                "version": val["version"],
                "enabled": val["enabled"],
                "packs": val["packs"],
                "snapshot": updater.0.snapshot(),
            }))
        }
        Err(err) => {
            let _ = app.emit("otoha-updater-changed", ());
            Err(err)
        }
    }
}

#[tauri::command]
pub async fn remove_rule_pack(app: AppHandle, rule_id: String) -> Result<Value, String> {
    let res = rpc_ok(
        json!({"type": "remove_rule_pack", "rule_id": rule_id}),
        RPC_MEDIUM,
    )
    .await?;
    let _ = app.emit("otoha-state-changed", ());
    Ok(res)
}

#[tauri::command]
pub async fn list_schemes() -> Result<Value, String> {
    rpc_ok(json!({"type": "list_schemes"}), RPC_SHORT).await
}

#[tauri::command]
pub async fn get_custom_keymap() -> Result<Value, String> {
    rpc_ok(json!({"type": "get_custom_keymap"}), RPC_SHORT).await
}

#[tauri::command]
pub async fn save_custom_keymap(app: AppHandle, keymap: Value) -> Result<Value, String> {
    let res = rpc_ok(
        json!({"type": "save_custom_keymap", "keymap": keymap}),
        RPC_SHORT,
    )
    .await?;
    sync_tray_async(&app).await;
    Ok(res)
}

#[tauri::command]
pub async fn get_user_phrases() -> Result<Value, String> {
    rpc_ok(json!({"type": "get_user_phrases"}), RPC_SHORT).await
}

#[tauri::command]
pub async fn save_user_phrases(phrases: Value) -> Result<Value, String> {
    rpc_ok(
        json!({"type": "save_user_phrases", "phrases": phrases}),
        RPC_SHORT,
    )
    .await
}

#[tauri::command]
pub async fn import_user_phrases(raw_text: String, merge: bool) -> Result<Value, String> {
    rpc_ok(
        json!({"type": "import_user_phrases", "raw_text": raw_text, "merge": merge}),
        RPC_MEDIUM,
    )
    .await
}

#[tauri::command]
pub async fn get_stats(range: String) -> Result<Value, String> {
    rpc_ok(json!({"type": "get_stats", "range": range}), RPC_SHORT).await
}

#[tauri::command]
pub async fn export_stats(range: String, format: String) -> Result<Value, String> {
    rpc_ok(
        json!({"type": "export_stats", "range": range, "format": format}),
        RPC_SHORT,
    )
    .await
}

#[tauri::command]
pub async fn reset_stats() -> Result<Value, String> {
    rpc_ok(json!({"type": "reset_stats"}), RPC_SHORT).await
}

#[tauri::command]
pub async fn get_learning_status() -> Result<Value, String> {
    rpc_ok(json!({"type": "get_learning_status"}), RPC_SHORT).await
}

#[tauri::command]
pub async fn list_learned_entries(
    query: Option<String>,
    limit: Option<usize>,
    offset: Option<usize>,
) -> Result<Value, String> {
    rpc_ok(
        json!({
            "type": "list_learned_entries",
            "query": query,
            "limit": limit,
            "offset": offset,
        }),
        RPC_SHORT,
    )
    .await
}

#[tauri::command]
pub async fn forget_learned_entry(
    app: AppHandle,
    pinyin_key: String,
    word: String,
) -> Result<Value, String> {
    let res = rpc_ok(
        json!({
            "type": "forget_learned_entry",
            "pinyin_key": pinyin_key,
            "word": word,
        }),
        RPC_SHORT,
    )
    .await?;
    sync_tray_async(&app).await;
    Ok(res)
}

#[tauri::command]
pub async fn clear_learning_data(app: AppHandle, include_stats: bool) -> Result<Value, String> {
    let res = rpc_ok(
        json!({"type": "clear_learning", "include_stats": include_stats}),
        RPC_MEDIUM,
    )
    .await?;
    sync_tray_async(&app).await;
    let _ = app.emit("otoha-state-changed", ());
    Ok(res)
}

#[tauri::command]
pub async fn list_app_modes() -> Result<Value, String> {
    rpc_ok(json!({"type": "list_app_modes"}), RPC_SHORT).await
}

#[tauri::command]
pub async fn set_app_mode_override(
    app: AppHandle,
    target_app: String,
    mode: String,
) -> Result<Value, String> {
    let res = rpc_ok(
        json!({
            "type": "set_app_mode_override",
            "app": target_app,
            "mode": mode,
        }),
        RPC_SHORT,
    )
    .await?;
    sync_tray_async(&app).await;
    let _ = app.emit("otoha-state-changed", ());
    Ok(res)
}

#[tauri::command]
pub async fn reset_app_mode(app: AppHandle, target_app: Option<String>) -> Result<Value, String> {
    let res = rpc_ok(
        json!({"type": "reset_app_mode", "app": target_app}),
        RPC_SHORT,
    )
    .await?;
    let _ = app.emit("otoha-state-changed", ());
    Ok(res)
}

#[tauri::command]
pub async fn run_diagnostics() -> Result<Value, String> {
    rpc_ok(json!({"type": "diagnostics"}), RPC_SHORT).await
}

#[tauri::command]
pub async fn restart_worker(app: AppHandle) -> Result<Value, String> {
    let msg = ctl::restart_runtime_service()
        .await
        .map_err(|e| e.to_string())?;
    sync_tray_async(&app).await;
    let _ = app.emit("otoha-state-changed", ());
    Ok(json!({ "ok": true, "message": msg }))
}

#[tauri::command]
pub async fn load_studio_ui_prefs() -> Result<Value, String> {
    Ok(prefs::load_prefs_value().unwrap_or(Value::Null))
}

#[tauri::command]
pub async fn save_studio_ui_prefs(prefs: Value) -> Result<Value, String> {
    crate::prefs::save_prefs_value(&prefs)?;
    Ok(json!({ "ok": true }))
}

#[tauri::command]
pub async fn refresh_tray(app: AppHandle) -> Result<(), String> {
    sync_tray_async(&app).await;
    Ok(())
}

#[tauri::command]
pub async fn get_updater_state(updater: State<'_, StudioUpdater>) -> Result<Value, String> {
    Ok(updater.snapshot_json())
}

#[tauri::command]
pub async fn submit_network_consent(
    app: AppHandle,
    updater: State<'_, StudioUpdater>,
    consent: Value,
) -> Result<Value, String> {
    let req: ConsentSubmission =
        serde_json::from_value(consent).map_err(|e| format!("无效的联网授权参数：{e}"))?;
    let snap = updater.0.submit_consent(req).map_err(|e| e.to_string())?;
    updater.sync_cfg_to_daemon().await;
    let _ = app.emit("otoha-updater-changed", ());
    if snap.settings.update_check_enabled && snap.endpoint_configured {
        let svc = Arc::clone(&updater.0);
        let host = updater.host();
        let app_c = app.clone();
        tauri::async_runtime::spawn(async move {
            let app_prog = app_c.clone();
            match run_check_and_auto_apply(&svc, host.as_ref(), false, true, move |ev| {
                emit_progress(&app_prog, &ev);
            })
            .await
            {
                Ok(_) => emit_progress_done(&app_c, "catalog", ""),
                Err(err) => emit_progress_error(&app_c, "catalog", "", &err.to_string()),
            }
            let _ = app_c.emit("otoha-state-changed", ());
            let _ = app_c.emit("otoha-updater-changed", ());
            sync_tray_async(&app_c).await;
        });
    }
    serde_json::to_value(snap).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn update_updater_settings(
    app: AppHandle,
    updater: State<'_, StudioUpdater>,
    patch: Value,
) -> Result<Value, String> {
    let req: UpdaterSettingsPatch =
        serde_json::from_value(patch).map_err(|e| format!("无效的更新设置补丁：{e}"))?;
    let snap = updater.0.update_settings(req).map_err(|e| e.to_string())?;
    updater.sync_cfg_to_daemon().await;
    let _ = app.emit("otoha-updater-changed", ());
    sync_tray_async(&app).await;
    serde_json::to_value(snap).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn reset_telemetry_id(
    app: AppHandle,
    updater: State<'_, StudioUpdater>,
) -> Result<Value, String> {
    let snap = updater.0.reset_telemetry_id().map_err(|e| e.to_string())?;
    updater.sync_cfg_to_daemon().await;
    let _ = app.emit("otoha-updater-changed", ());
    serde_json::to_value(snap).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn preview_telemetry_payload(updater: State<'_, StudioUpdater>) -> Result<Value, String> {
    let (active_model, _) = updater.runtime_identity().await;
    Ok(updater.telemetry_preview_json(&active_model))
}

#[tauri::command]
pub async fn check_updates_now(
    app: AppHandle,
    updater: State<'_, StudioUpdater>,
) -> Result<Value, String> {
    let host = updater.host();
    let app_prog = app.clone();
    let res = run_check_and_auto_apply(&updater.0, host.as_ref(), true, true, move |ev| {
        emit_progress(&app_prog, &ev);
    })
    .await;
    match res {
        Ok(_) => {
            let _ = app.emit("otoha-state-changed", ());
            let _ = app.emit("otoha-updater-changed", ());
            sync_tray_async(&app).await;
            serde_json::to_value(updater.0.snapshot()).map_err(|e| e.to_string())
        }
        Err(e) => {
            let _ = app.emit("otoha-updater-changed", ());
            Err(e.to_string())
        }
    }
}

#[tauri::command]
pub async fn download_and_install_model(
    app: AppHandle,
    updater: State<'_, StudioUpdater>,
    model_id: String,
    auto_switch: bool,
) -> Result<Value, String> {
    let (_, runtime_ver) = updater.runtime_identity().await;
    let app_prog = app.clone();
    let dl = updater
        .0
        .download_model_to_cache(&model_id, &runtime_ver, move |ev| {
            emit_progress(&app_prog, &ev);
        })
        .await;
    let (entry, omp_path, _guard) = match dl {
        Ok(res) => res,
        Err(e) => {
            let _ = app.emit("otoha-updater-changed", ());
            return Err(e.to_string());
        }
    };
    emit_progress(
        &app,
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
    let host = updater.host();
    let imported = tokio::task::spawn_blocking(move || {
        let res = host.import_model_file(&omp_path, auto_switch);
        let _ = fs::remove_file(&omp_path);
        res
    })
    .await
    .map_err(|e| format!("导入模型任务异常：{e}"))
    .and_then(|r| r.map_err(|e| e.to_string()));
    match imported {
        Ok(installed_id) => {
            if auto_switch {
                updater.0.note_manual_model_switch(&installed_id);
                updater.sync_cfg_to_daemon().await;
            }
            updater.0.clear_last_error();
            let _ = app.emit("otoha-state-changed", ());
            let _ = app.emit("otoha-updater-changed", ());
            sync_tray_async(&app).await;
            serde_json::to_value(updater.0.snapshot()).map_err(|e| e.to_string())
        }
        Err(err) => {
            let _ = app.emit("otoha-updater-changed", ());
            Err(err)
        }
    }
}

#[tauri::command]
pub async fn rollback_previous_model(
    app: AppHandle,
    updater: State<'_, StudioUpdater>,
) -> Result<Value, String> {
    let prev_id = updater
        .0
        .previous_model_id()
        .ok_or_else(|| "当前没有可回滚的上一版本模型记录".to_owned())?;
    let host = updater.host();
    let pid = prev_id.clone();
    tokio::task::spawn_blocking(move || host.switch_model(&pid))
        .await
        .map_err(|e| format!("模型回滚任务异常：{e}"))?
        .map_err(|e| e.to_string())?;
    updater.0.note_manual_model_switch(&prev_id);
    updater.sync_cfg_to_daemon().await;
    let _ = app.emit("otoha-state-changed", ());
    let _ = app.emit("otoha-updater-changed", ());
    sync_tray_async(&app).await;
    serde_json::to_value(updater.0.snapshot()).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn unpin_model(
    app: AppHandle,
    updater: State<'_, StudioUpdater>,
) -> Result<Value, String> {
    let snap = updater.0.unpin_model().map_err(|e| e.to_string())?;
    updater.sync_cfg_to_daemon().await;
    let _ = app.emit("otoha-updater-changed", ());
    serde_json::to_value(snap).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn download_app_update(
    app: AppHandle,
    updater: State<'_, StudioUpdater>,
    version: String,
) -> Result<Value, String> {
    let app_prog = app.clone();
    let res = updater
        .0
        .download_app_installer(&version, move |ev| {
            emit_progress(&app_prog, &ev);
        })
        .await;
    match res {
        Ok(_) => {
            let _ = app.emit("otoha-updater-changed", ());
            sync_tray_async(&app).await;
            serde_json::to_value(updater.0.snapshot()).map_err(|e| e.to_string())
        }
        Err(e) => {
            let _ = app.emit("otoha-updater-changed", ());
            Err(e.to_string())
        }
    }
}

#[tauri::command]
pub async fn apply_app_update(
    app: AppHandle,
    updater: State<'_, StudioUpdater>,
    version: String,
) -> Result<Value, String> {
    // 1. 由本地控制面 otoha-updater 对照已验签目录二次校验暂存包路径与 SHA-256
    let prepared = updater
        .0
        .prepare_staged_app_update(&version)
        .map_err(|e| e.to_string())?;

    let archive_path = prepared.archive_path;
    let sha256 = prepared.sha256;
    let size_bytes = prepared.size_bytes;

    // 2. 在 Studio 自身桌面 GUI 会话进程中调用前台执行器 `otohactl apply-bundle --gui`
    //    （绕开 otoha-worker.service 的 NoNewPrivileges=true 沙箱，使 KDE/GNOME Polkit 正常弹出一次授权框）
    let ver_for_apply = version.clone();
    let res = tokio::task::spawn_blocking(move || -> Result<Value, String> {
        let ctl_bin = otoha_host::service::locate_ctl_bin();
        let output = std::process::Command::new(&ctl_bin)
            .args([
                "--json",
                "apply-bundle",
                "--archive",
                &archive_path,
                "--version",
                &ver_for_apply,
                "--sha256",
                &sha256,
                "--size-bytes",
                &size_bytes.to_string(),
                "--gui",
                "--relaunch-studio",
            ])
            .stdin(std::process::Stdio::null())
            .output()
            .map_err(|e| format!("调用 {} 执行升级失败：{e}", ctl_bin.display()))?;

        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        if let Ok(val) = serde_json::from_str::<Value>(&stdout) {
            if output.status.success() && val["ok"].as_bool() == Some(true) {
                return Ok(val);
            }
            if let Some(err) = val["error"].as_str() {
                return Err(err.to_owned());
            }
        }
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        if !stderr.is_empty() {
            Err(stderr)
        } else {
            Err(format!("升级执行器退出异常（{}）", output.status))
        }
    })
    .await
    .map_err(|e| format!("等待升级任务异常：{e}"))??;

    let app_exit = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(300)).await;
        app_exit.exit(0);
    });
    Ok(res)
}

#[tauri::command]
pub async fn dismiss_announcement(
    app: AppHandle,
    updater: State<'_, StudioUpdater>,
    id: String,
) -> Result<Value, String> {
    let snap = updater
        .0
        .dismiss_announcement(&id)
        .map_err(|e| e.to_string())?;
    updater.sync_cfg_to_daemon().await;
    let _ = app.emit("otoha-updater-changed", ());
    serde_json::to_value(snap).map_err(|e| e.to_string())
}

pub(crate) fn validate_external_url(url: &str) -> Result<&str, String> {
    let trimmed = url.trim();
    let Some(rest) = trimmed.strip_prefix("https://") else {
        return Err("仅允许打开合法的 https:// 外部链接".to_owned());
    };
    if trimmed.len() > 1024
        || rest.is_empty()
        || rest.starts_with('/')
        || rest.starts_with('?')
        || rest.starts_with('#')
        || trimmed.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err("仅允许打开合法的 https:// 外部链接".to_owned());
    }
    Ok(trimmed)
}

fn spawn_open(target: &std::ffi::OsStr, is_url: bool) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    let mut child = std::process::Command::new("open")
        .arg(target)
        .spawn()
        .map_err(|e| {
            format!(
                "无法调用 open 打开{}：{e}",
                if is_url { "链接" } else { "访达" }
            )
        })?;
    #[cfg(windows)]
    let mut child = if is_url {
        std::process::Command::new("rundll32")
            .arg("url.dll,FileProtocolHandler")
            .arg(target)
            .spawn()
            .map_err(|e| format!("无法打开外部链接：{e}"))?
    } else {
        std::process::Command::new("explorer")
            .arg(target)
            .spawn()
            .map_err(|e| format!("无法打开资源管理器：{e}"))?
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut child = std::process::Command::new("xdg-open")
        .arg(target)
        .spawn()
        .map_err(|e| {
            format!(
                "无法调用 xdg-open 打开{}：{e}",
                if is_url { "链接" } else { "文件管理器" }
            )
        })?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

#[tauri::command]
pub async fn open_external_url(url: String) -> Result<Value, String> {
    let trimmed = validate_external_url(&url)?;
    spawn_open(std::ffi::OsStr::new(trimmed), true)?;
    Ok(json!({ "ok": true }))
}

const MAX_SHARE_CARD_BYTES: usize = 8 * 1024 * 1024;
const PNG_MAGIC: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

fn validate_share_card_payload(filename: &str, bytes: &[u8]) -> Result<(), String> {
    if bytes.is_empty() || bytes.len() > MAX_SHARE_CARD_BYTES {
        return Err("分享卡片体积超出允许范围（需在 1 B 至 8 MiB 之间）".to_owned());
    }
    if filename.len() < 5
        || filename.len() > 120
        || filename.starts_with('.')
        || filename.contains("..")
        || !filename
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.')
    {
        return Err("分享卡片文件名包含非法字符".to_owned());
    }
    if filename.ends_with(".png") {
        if !bytes.starts_with(PNG_MAGIC) {
            return Err("PNG 文件头校验失败".to_owned());
        }
    } else if filename.ends_with(".svg") {
        let text = std::str::from_utf8(bytes).map_err(|_| "SVG 内容不是合法 UTF-8".to_owned())?;
        if !text.trim_start().starts_with("<svg") {
            return Err("SVG 文件头校验失败".to_owned());
        }
    } else {
        return Err("仅允许导出 .png 或 .svg 分享卡片".to_owned());
    }
    Ok(())
}

fn resolve_share_card_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let base = app
        .path()
        .picture_dir()
        .or_else(|_| app.path().download_dir())
        .or_else(|_| app.path().home_dir())
        .map_err(|e| format!("无法定位系统图片或下载目录：{e}"))?;
    Ok(base.join("Otoha"))
}

fn write_unique_share_card(dir: &Path, filename: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    validate_share_card_payload(filename, bytes)?;
    fs::create_dir_all(dir).map_err(|e| format!("创建分享卡片目录失败：{e}"))?;

    let (stem, ext) = filename
        .rsplit_once('.')
        .ok_or_else(|| "缺少文件扩展名".to_owned())?;

    for idx in 1u32..=999 {
        let cand_name = if idx == 1 {
            filename.to_owned()
        } else {
            format!("{stem}-{idx}.{ext}")
        };
        let target = dir.join(&cand_name);
        match OpenOptions::new().write(true).create_new(true).open(&target) {
            Ok(mut file) => {
                if let Err(e) = file.write_all(bytes).and_then(|()| file.sync_all()) {
                    let _ = fs::remove_file(&target);
                    return Err(format!("写入分享卡片文件失败：{e}"));
                }
                return Ok(target);
            }
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("创建分享卡片文件失败：{e}")),
        }
    }
    Err("目标目录同名分享卡片数量过多，请清理后重试".to_owned())
}

#[tauri::command]
pub async fn save_share_card_file(
    app: AppHandle,
    filename: String,
    bytes: Vec<u8>,
) -> Result<Value, String> {
    let dir = resolve_share_card_dir(&app)?;
    let saved = tauri::async_runtime::spawn_blocking(move || {
        write_unique_share_card(&dir, &filename, &bytes)
    })
    .await
    .map_err(|e| format!("后台保存任务异常：{e}"))??;
    Ok(json!({
        "ok": true,
        "path": saved.to_string_lossy(),
        "dir": saved.parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(),
    }))
}

#[tauri::command]
pub async fn open_share_card_dir(app: AppHandle) -> Result<Value, String> {
    let dir = resolve_share_card_dir(&app)?;
    fs::create_dir_all(&dir).map_err(|e| format!("创建分享卡片目录失败：{e}"))?;
    open_local_dir(&dir)?;
    Ok(json!({ "ok": true, "dir": dir.to_string_lossy() }))
}

fn open_local_dir(dir: &Path) -> Result<(), String> {
    spawn_open(dir.as_os_str(), false)
}

#[tauri::command]
pub async fn get_trace_status() -> Result<Value, String> {
    rpc_ok(json!({"type": "get_trace_status"}), RPC_SHORT).await
}

#[tauri::command]
pub async fn validate_trace_public_key(armored_key: String) -> Result<Value, String> {
    rpc_ok(
        json!({"type": "validate_trace_public_key", "armored_key": armored_key}),
        RPC_SHORT,
    )
    .await
}

#[tauri::command]
pub async fn validate_trace_public_key_bytes(bytes: Vec<u8>) -> Result<Value, String> {
    if bytes.is_empty() || bytes.len() > 256 * 1024 {
        return Err("OpenPGP 公钥文件体积超出允许范围（需在 1 B 至 256 KiB 之间）".to_owned());
    }
    let armored = String::from_utf8(bytes)
        .map_err(|_| "请导入 ASCII Armored 格式的 OpenPGP 公钥（.asc / .pub）".to_owned())?;
    rpc_ok(
        json!({"type": "validate_trace_public_key", "armored_key": armored}),
        RPC_SHORT,
    )
    .await
}

#[tauri::command]
pub async fn flush_trace_now(app: AppHandle) -> Result<Value, String> {
    let res = rpc_ok(json!({"type": "flush_trace_now"}), RPC_MEDIUM).await?;
    let _ = app.emit("otoha-state-changed", ());
    Ok(res)
}

#[tauri::command]
pub async fn clear_trace_data(app: AppHandle) -> Result<Value, String> {
    let res = rpc_ok(json!({"type": "clear_trace_data"}), RPC_MEDIUM).await?;
    let _ = app.emit("otoha-state-changed", ());
    Ok(res)
}

#[tauri::command]
pub async fn open_trace_dir() -> Result<Value, String> {
    let st = rpc_ok(json!({"type": "get_trace_status"}), RPC_SHORT).await?;
    let raw_dir = st["status"]["storage_dir"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "无法解析本机加密诊断密文目录路径".to_owned())?;
    let dir = PathBuf::from(raw_dir);
    if let Ok(meta) = fs::symlink_metadata(&dir)
        && meta.file_type().is_symlink()
    {
        return Err("拒绝打开符号链接目录".to_owned());
    }
    fs::create_dir_all(&dir).map_err(|e| format!("创建密文目录失败：{e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&dir, fs::Permissions::from_mode(0o700));
    }
    open_local_dir(&dir)?;
    Ok(json!({ "ok": true, "dir": dir.to_string_lossy() }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn share_card_validation_and_unique_save_work() {
        let valid_png = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR";
        let valid_svg = b"<svg xmlns=\"http://www.w3.org/2000/svg\"></svg>";

        assert!(validate_share_card_payload("otoha-stats-30d.png", valid_png).is_ok());
        assert!(validate_share_card_payload("otoha-stats-30d.svg", valid_svg).is_ok());
        assert!(validate_share_card_payload("../evil.png", valid_png).is_err());
        assert!(validate_share_card_payload("a/b.png", valid_png).is_err());
        assert!(validate_share_card_payload("bad.exe", valid_png).is_err());
        assert!(validate_share_card_payload("fake.png", b"not-a-png").is_err());
        assert!(validate_share_card_payload("fake.svg", b"<html></html>").is_err());
        assert!(validate_share_card_payload("empty.png", b"").is_err());

        assert!(validate_external_url("https://github.com/sakura-madoromi/otoha-ime").is_ok());
        assert!(validate_external_url("  https://api.otoha.madoromi.dev/docs  ").is_ok());
        assert!(validate_external_url("https://").is_err());
        assert!(validate_external_url("https:///path").is_err());
        assert!(validate_external_url("https://?q=1").is_err());
        assert!(validate_external_url("https://#frag").is_err());
        assert!(validate_external_url("https://example.com/a b").is_err());
        assert!(validate_external_url("https://example.com/\nfoo").is_err());
        assert!(validate_external_url("http://example.com").is_err());
        assert!(validate_external_url("file:///etc/passwd").is_err());

        let tmp = std::env::temp_dir().join(format!(
            "otoha_share_card_test_{}_{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let p1 = write_unique_share_card(&tmp, "otoha-stats.png", valid_png).unwrap();
        let p2 = write_unique_share_card(&tmp, "otoha-stats.png", valid_png).unwrap();
        assert_eq!(p1.file_name().unwrap(), "otoha-stats.png");
        assert_eq!(p2.file_name().unwrap(), "otoha-stats-2.png");
        assert_eq!(fs::read(&p1).unwrap(), valid_png);
        assert_eq!(fs::read(&p2).unwrap(), valid_png);

        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            let victim = tmp.join("victim.txt");
            fs::write(&victim, b"keep").unwrap();
            let link_path = tmp.join("otoha-stats-3.png");
            symlink(&victim, &link_path).unwrap();
            let p3 = write_unique_share_card(&tmp, "otoha-stats.png", valid_png).unwrap();
            assert_eq!(p3.file_name().unwrap(), "otoha-stats-4.png");
            assert_eq!(fs::read(&victim).unwrap(), b"keep");
        }

        let _ = fs::remove_dir_all(&tmp);
    }
}
