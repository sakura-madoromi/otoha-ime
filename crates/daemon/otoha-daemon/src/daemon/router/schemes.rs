//! 输入方案、自定义双拼键位与用户短语管理路由。
//!
//! 职责：处理 `list_schemes`、`get/save_custom_keymap` 与 `get/save/import_user_phrases` 本地 IPC 请求。
//! 边界：更新自定义双拼或短语后即时同步分号占用标记并清空跨会话组句缓存，不涉及网络或模型切换。
//!
//! 许可证：GPL-3.0-or-later

use crate::{
    daemon::state::{RuntimeState, reply_writer},
    pinyin::{list_builtin_scheme_metas, load_custom_double_pinyin, save_custom_double_pinyin},
    user_dict::UserPhraseStore,
};
use otoha_protocol::types::UserPhrase;
use serde_json::json;
use std::{
    io::Write,
    sync::{Arc, Mutex},
};

pub(super) fn handle_list_schemes<W: Write + Send + 'static>(
    shared: &RuntimeState,
    writer: &Arc<Mutex<W>>,
) {
    let (_, cfg) = shared.config_store.snapshot();
    let guard = shared.active_pack.read().unwrap();
    let schemes = match guard.as_ref() {
        Some(p) => p.pinyin.list_schemes().to_vec(),
        None => {
            let custom = load_custom_double_pinyin(&shared.custom_keymap_path);
            list_builtin_scheme_metas(&custom)
        }
    };
    drop(guard);
    reply_writer(
        writer,
        &json!({
            "type": "schemes",
            "ok": true,
            "active_scheme": cfg.input_scheme,
            "schemes": schemes,
        }),
    );
}

pub(super) fn handle_get_custom_keymap<W: Write + Send + 'static>(
    shared: &RuntimeState,
    writer: &Arc<Mutex<W>>,
) {
    let guard = shared.active_pack.read().unwrap();
    let def = match guard.as_ref() {
        Some(p) => p.pinyin.custom_def().clone(),
        None => load_custom_double_pinyin(&shared.custom_keymap_path),
    };
    drop(guard);
    reply_writer(
        writer,
        &json!({ "type": "custom_keymap", "ok": true, "keymap": def }),
    );
}

pub(super) fn handle_save_custom_keymap<W: Write + Send + 'static>(
    keymap: crate::pinyin::DoublePinyinDef,
    shared: &RuntimeState,
    writer: &Arc<Mutex<W>>,
) {
    match save_custom_double_pinyin(&shared.custom_keymap_path, keymap) {
        Ok(saved) => {
            if let Some(p) = shared.active_pack.write().unwrap().as_mut() {
                p.pinyin.reload_custom(&p.lexicon, saved.clone());
            }
            shared.sync_scheme_semicolon_flag();
            shared.clear_all_caches();
            reply_writer(
                writer,
                &json!({ "type": "custom_keymap", "ok": true, "keymap": saved }),
            );
        }
        Err(e) => reply_writer(
            writer,
            &json!({ "type": "custom_keymap", "ok": false, "error": e.to_string() }),
        ),
    }
}

pub(super) fn handle_get_user_phrases<W: Write + Send + 'static>(
    shared: &RuntimeState,
    writer: &Arc<Mutex<W>>,
) {
    let list = shared.user_phrases.list();
    reply_writer(
        writer,
        &json!({ "type": "user_phrases", "ok": true, "phrases": list }),
    );
}

pub(super) fn handle_save_user_phrases<W: Write + Send + 'static>(
    phrases: Vec<UserPhrase>,
    shared: &RuntimeState,
    writer: &Arc<Mutex<W>>,
) {
    match shared.user_phrases.replace_all(phrases) {
        Ok(saved) => {
            shared.clear_all_caches();
            reply_writer(
                writer,
                &json!({ "type": "user_phrases", "ok": true, "phrases": saved }),
            );
        }
        Err(e) => reply_writer(
            writer,
            &json!({ "type": "user_phrases", "ok": false, "error": e.to_string() }),
        ),
    }
}

pub(super) fn handle_import_user_phrases<W: Write + Send + 'static>(
    raw_text: &str,
    merge: bool,
    shared: &RuntimeState,
    writer: &Arc<Mutex<W>>,
) {
    let imported = UserPhraseStore::parse_import_text(raw_text);
    let imported_count = imported.len();
    let mut next = if merge {
        shared.user_phrases.list()
    } else {
        Vec::new()
    };
    next.extend(imported);
    match shared.user_phrases.replace_all(next) {
        Ok(saved) => {
            shared.clear_all_caches();
            reply_writer(
                writer,
                &json!({
                    "type": "user_phrases",
                    "ok": true,
                    "imported_count": imported_count,
                    "phrases": saved,
                }),
            );
        }
        Err(e) => reply_writer(
            writer,
            &json!({ "type": "user_phrases", "ok": false, "error": e.to_string() }),
        ),
    }
}
