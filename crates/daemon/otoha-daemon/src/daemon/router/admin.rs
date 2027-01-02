//! 守护进程管理面薄分发器与本地统计/学习/应用模式/诊断追踪路由。
//!
//! 职责：将非热路径管理面 IPC 消息派发至各单一职责子模块，并就地处理轻量本地状态查询与清理指令。
//! 边界：严格离线零网络；所有联网更新与签名目录交互均已从守护进程剥离。
//!
//! 许可证：GPL-3.0-or-later

use super::{config, models, packs, sae, schemes, snapshot};
use crate::{
    daemon::{
        diagnostics::build_diagnostics,
        state::{RuntimeState, reply_writer},
    },
    protocol::Message,
    trace::validate_recipient_public_key,
};
use anyhow::Result;
use serde_json::json;
use std::{
    io::Write,
    sync::{Arc, Mutex},
};

pub(super) fn handle_admin_message<W: Write + Send + 'static>(
    message: Message,
    shared: &Arc<RuntimeState>,
    writer: &Arc<Mutex<W>>,
) {
    match message {
        Message::Status => snapshot::handle_status(shared, writer),
        Message::GetStudioSnapshot { tray: _ } => snapshot::handle_get_studio_snapshot(shared, writer),
        Message::GetConfig => config::handle_get_config(shared, writer),
        Message::UpdateConfig { patch } => config::handle_update_config(*patch, shared, writer),
        Message::ListModels => models::handle_list_models(shared, writer),
        Message::SwitchModel { model_id } => models::handle_switch_model(model_id, shared, writer),
        Message::ImportModel { source_path } => {
            models::handle_import_model(source_path, shared, writer)
        }
        Message::ListLexiconPacks => packs::handle_list_lexicon_packs(shared, writer),
        Message::ImportLexiconPack {
            source_path,
            auto_enable,
        } => packs::handle_import_lexicon_pack(source_path, auto_enable, shared, writer),
        Message::RemoveLexiconPack { lexicon_id } => {
            packs::handle_remove_lexicon_pack(lexicon_id, shared, writer)
        }
        Message::ListRulePacks => packs::handle_list_rule_packs(shared, writer),
        Message::ImportRulePack {
            source_path,
            auto_enable,
        } => packs::handle_import_rule_pack(source_path, auto_enable, shared, writer),
        Message::RemoveRulePack { rule_id } => {
            packs::handle_remove_rule_pack(rule_id, shared, writer)
        }
        Message::ListSaePatches { model_id } => {
            sae::handle_list_sae_patches(model_id, shared, writer)
        }
        Message::ImportSaePatch {
            model_id,
            source_path,
            auto_activate,
        } => sae::handle_import_sae_patch(model_id, source_path, auto_activate, shared, writer),
        Message::ActivateSaePatch { model_id, patch_id } => {
            sae::handle_activate_sae_patch(model_id, patch_id, shared, writer)
        }
        Message::RemoveSaePatch { model_id, patch_id } => {
            sae::handle_remove_sae_patch(model_id, patch_id, shared, writer)
        }
        Message::ListSchemes => schemes::handle_list_schemes(shared, writer),
        Message::GetCustomKeymap => schemes::handle_get_custom_keymap(shared, writer),
        Message::SaveCustomKeymap { keymap } => {
            schemes::handle_save_custom_keymap(keymap, shared, writer)
        }
        Message::GetUserPhrases => schemes::handle_get_user_phrases(shared, writer),
        Message::SaveUserPhrases { phrases } => {
            schemes::handle_save_user_phrases(phrases, shared, writer)
        }
        Message::ImportUserPhrases { raw_text, merge } => {
            schemes::handle_import_user_phrases(&raw_text, merge, shared, writer)
        }
        Message::GetStats { range } => match shared.stats_store.query_report(&range) {
            Ok(report) => reply_writer(writer, &json!({ "type": "stats", "report": report })),
            Err(e) => reply_writer(
                writer,
                &json!({ "type": "stats", "ok": false, "error": e.to_string() }),
            ),
        },
        Message::ExportStats { range, format } => {
            match shared.stats_store.export_report(&range, &format) {
                Ok(content) => reply_writer(
                    writer,
                    &json!({
                        "type": "export_stats",
                        "ok": true,
                        "format": format,
                        "content": content,
                    }),
                ),
                Err(e) => reply_writer(
                    writer,
                    &json!({ "type": "export_stats", "ok": false, "error": e.to_string() }),
                ),
            }
        }
        Message::ResetStats => match shared.stats_store.reset_all() {
            Ok(()) => reply_writer(writer, &json!({ "type": "reset_stats", "ok": true })),
            Err(e) => reply_writer(
                writer,
                &json!({ "type": "reset_stats", "ok": false, "error": e.to_string() }),
            ),
        },
        Message::GetLearningStatus => {
            let (_, cfg) = shared.config_store.snapshot();
            let status = shared
                .learning_store
                .status(cfg.learning_enabled, cfg.privacy_mode);
            reply_writer(
                writer,
                &json!({ "type": "learning_status", "ok": true, "status": status }),
            );
        }
        Message::ListLearnedEntries {
            query,
            limit,
            offset,
        } => {
            let (_, cfg) = shared.config_store.snapshot();
            if cfg.privacy_mode {
                reply_writer(
                    writer,
                    &json!({
                        "type": "learned_entries",
                        "ok": true,
                        "privacy_mode": true,
                        "total": 0,
                        "entries": [],
                    }),
                );
            } else {
                let (priv_blocked, total, entries) = shared.learning_store.list_entries(
                    query.as_deref(),
                    limit.unwrap_or(100),
                    offset.unwrap_or(0),
                );
                reply_writer(
                    writer,
                    &json!({
                        "type": "learned_entries",
                        "ok": true,
                        "privacy_mode": priv_blocked,
                        "total": total,
                        "entries": entries,
                    }),
                );
            }
        }
        Message::ForgetLearnedEntry { pinyin_key, word } => {
            match shared.learning_store.forget_entry(&pinyin_key, &word) {
                Ok(removed) => {
                    shared.clear_all_caches();
                    reply_writer(
                        writer,
                        &json!({
                            "type": "forget_learned_entry",
                            "ok": true,
                            "removed": removed,
                        }),
                    );
                }
                Err(e) => reply_writer(
                    writer,
                    &json!({
                        "type": "forget_learned_entry",
                        "ok": false,
                        "error": e.to_string(),
                    }),
                ),
            }
        }
        Message::ClearLearning { include_stats } => {
            let res = (|| -> Result<()> {
                shared.learning_store.clear_all()?;
                shared.clear_all_caches();
                if include_stats {
                    shared.stats_store.reset_all()?;
                }
                Ok(())
            })();
            match res {
                Ok(()) => reply_writer(
                    writer,
                    &json!({
                        "type": "clear_learning",
                        "ok": true,
                        "include_stats": include_stats,
                    }),
                ),
                Err(e) => reply_writer(
                    writer,
                    &json!({
                        "type": "clear_learning",
                        "ok": false,
                        "error": e.to_string(),
                    }),
                ),
            }
        }
        Message::AppModeQuery { app } => {
            let (_, cfg) = shared.config_store.snapshot();
            let (mode, source) = shared.learning_store.query_app_mode(&app, &cfg);
            reply_writer(
                writer,
                &json!({
                    "type": "app_mode_query",
                    "ok": true,
                    "app": app,
                    "mode": mode,
                    "source": source,
                }),
            );
        }
        Message::ListAppModes => {
            let (_, cfg) = shared.config_store.snapshot();
            let entries = shared.learning_store.list_app_modes(&cfg);
            reply_writer(
                writer,
                &json!({
                    "type": "app_modes",
                    "ok": true,
                    "privacy_mode": cfg.privacy_mode,
                    "auto_app_mode_enabled": cfg.auto_app_mode_enabled,
                    "entries": entries,
                }),
            );
        }
        Message::ResetAppMode { app } => {
            match shared.learning_store.reset_app_mode(app.as_deref()) {
                Ok(removed) => reply_writer(
                    writer,
                    &json!({
                        "type": "reset_app_mode",
                        "ok": true,
                        "removed": removed,
                    }),
                ),
                Err(e) => reply_writer(
                    writer,
                    &json!({
                        "type": "reset_app_mode",
                        "ok": false,
                        "error": e.to_string(),
                    }),
                ),
            }
        }
        Message::SetAppModeOverride { app, mode } => {
            match shared
                .config_store
                .set_app_mode_override(&app, mode.as_deref())
            {
                Ok((cfg_ver, cfg, app_key, normalized_mode)) => {
                    if !cfg.privacy_mode {
                        shared
                            .learning_store
                            .evict_manual_app_modes_matching(&app_key);
                    }
                    reply_writer(
                        writer,
                        &json!({
                            "type": "set_app_mode_override",
                            "ok": true,
                            "app": app_key,
                            "mode": normalized_mode,
                            "config_version": cfg_ver,
                            "config": cfg,
                        }),
                    );
                }
                Err(e) => reply_writer(
                    writer,
                    &json!({
                        "type": "set_app_mode_override",
                        "ok": false,
                        "code": "INVALID_ARGUMENT",
                        "error": e.to_string(),
                    }),
                ),
            }
        }
        Message::GetTraceStatus => {
            let (_, cfg) = shared.config_store.snapshot();
            let status = shared.trace_recorder.status(&cfg);
            reply_writer(
                writer,
                &json!({ "type": "trace_status", "ok": true, "status": status }),
            );
        }
        Message::ValidateTracePublicKey { armored_key } => {
            match validate_recipient_public_key(armored_key.as_bytes()) {
                Ok(validated) => reply_writer(
                    writer,
                    &json!({
                        "type": "validate_trace_public_key",
                        "ok": true,
                        "key_info": validated.info,
                    }),
                ),
                Err(e) => reply_writer(
                    writer,
                    &json!({
                        "type": "validate_trace_public_key",
                        "ok": false,
                        "error": e.to_string(),
                    }),
                ),
            }
        }
        Message::FlushTraceNow => match shared.trace_recorder.flush_blocking() {
            Ok(()) => {
                let (_, cfg) = shared.config_store.snapshot();
                let status = shared.trace_recorder.status(&cfg);
                reply_writer(
                    writer,
                    &json!({ "type": "flush_trace_now", "ok": true, "status": status }),
                );
            }
            Err(e) => reply_writer(
                writer,
                &json!({ "type": "flush_trace_now", "ok": false, "error": e.to_string() }),
            ),
        },
        Message::ClearTraceData => match shared.trace_recorder.clear_all_blocking() {
            Ok(()) => {
                let (_, cfg) = shared.config_store.snapshot();
                let status = shared.trace_recorder.status(&cfg);
                reply_writer(
                    writer,
                    &json!({ "type": "clear_trace_data", "ok": true, "status": status }),
                );
            }
            Err(e) => reply_writer(
                writer,
                &json!({ "type": "clear_trace_data", "ok": false, "error": e.to_string() }),
            ),
        },
        Message::Diagnostics => {
            reply_writer(writer, &build_diagnostics(shared));
        }
        // 热路径与停机消息已在 `router::handle_client` 中先行分流，此处防御性忽略。
        Message::Predict { .. }
        | Message::Compose { .. }
        | Message::ContextWarmup { .. }
        | Message::SessionClear { .. }
        | Message::Cancel { .. }
        | Message::CommitStats { .. }
        | Message::CommitLearn { .. }
        | Message::KeyTelemetry { .. }
        | Message::TraceCommit { .. }
        | Message::AppModeEvent { .. }
        | Message::AppModeManual { .. }
        | Message::Privacy { .. }
        | Message::Shutdown => {}
    }
}
