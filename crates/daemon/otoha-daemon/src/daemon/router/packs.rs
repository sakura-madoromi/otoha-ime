//! 本地 OLP 扩展词库包与 ORP 规则包列表、离线导入与卸载路由。
//!
//! 职责：处理 `list/import/remove` 词库包与规则包 IPC 请求，同步更新配置启用列表并热重载扩展栈。
//! 边界：仅操作本地包目录与 `ConfigStore`，不涉及远程目录下载或签名验证。
//!
//! 许可证：GPL-3.0-or-later

use crate::{
    daemon::state::{RuntimeState, reply_writer},
    package::pack_store::{
        install_olp_into, install_orp_into, list_installed_lexicon_packs,
        list_installed_rule_packs, remove_lexicon_pack, remove_rule_pack,
    },
};
use serde_json::json;
use std::{
    io::Write,
    path::PathBuf,
    sync::{Arc, Mutex},
};

pub(super) fn handle_list_lexicon_packs<W: Write + Send + 'static>(
    shared: &RuntimeState,
    writer: &Arc<Mutex<W>>,
) {
    let (_, cfg) = shared.config_store.snapshot();
    let packs = list_installed_lexicon_packs(&shared.user_lexicons_dir, &cfg.enabled_lexicon_packs);
    reply_writer(
        writer,
        &json!({ "type": "lexicon_packs", "ok": true, "packs": packs }),
    );
}

pub(super) fn handle_import_lexicon_pack<W: Write + Send + 'static>(
    source_path: String,
    auto_enable: bool,
    shared: &RuntimeState,
    writer: &Arc<Mutex<W>>,
) {
    let src = PathBuf::from(&source_path);
    match install_olp_into(&src, &shared.user_lexicons_dir) {
        Ok((manifest, dst)) => {
            let mut enabled_now = false;
            let (_, cur_cfg) = shared.config_store.snapshot();
            let already_enabled = cur_cfg
                .enabled_lexicon_packs
                .iter()
                .any(|id| id == &manifest.lexicon_id);
            if auto_enable && !already_enabled {
                let mut next_ids = cur_cfg.enabled_lexicon_packs.clone();
                next_ids.push(manifest.lexicon_id.clone());
                let patch = crate::config::ConfigPatch {
                    enabled_lexicon_packs: Some(next_ids),
                    ..Default::default()
                };
                if shared.config_store.apply_patch(patch).is_ok() {
                    enabled_now = true;
                }
            } else {
                enabled_now = already_enabled;
            }
            shared.reload_extension_stacks();
            let (_, updated_cfg) = shared.config_store.snapshot();
            let packs = list_installed_lexicon_packs(
                &shared.user_lexicons_dir,
                &updated_cfg.enabled_lexicon_packs,
            );
            reply_writer(
                writer,
                &json!({
                    "type": "import_lexicon_pack",
                    "ok": true,
                    "lexicon_id": manifest.lexicon_id,
                    "version": manifest.version,
                    "enabled": enabled_now,
                    "path": dst.to_string_lossy(),
                    "packs": packs,
                }),
            );
        }
        Err(e) => reply_writer(
            writer,
            &json!({ "type": "import_lexicon_pack", "ok": false, "error": e.to_string() }),
        ),
    }
}

pub(super) fn handle_remove_lexicon_pack<W: Write + Send + 'static>(
    lexicon_id: String,
    shared: &RuntimeState,
    writer: &Arc<Mutex<W>>,
) {
    let (_, cur_cfg) = shared.config_store.snapshot();
    if cur_cfg
        .enabled_lexicon_packs
        .iter()
        .any(|id| id == &lexicon_id)
    {
        let next_ids: Vec<String> = cur_cfg
            .enabled_lexicon_packs
            .into_iter()
            .filter(|id| id != &lexicon_id)
            .collect();
        let _ = shared.config_store.apply_patch(crate::config::ConfigPatch {
            enabled_lexicon_packs: Some(next_ids),
            ..Default::default()
        });
        shared.reload_extension_stacks();
    }
    match remove_lexicon_pack(&shared.user_lexicons_dir, &lexicon_id) {
        Ok(removed) => {
            let (_, updated_cfg) = shared.config_store.snapshot();
            let packs = list_installed_lexicon_packs(
                &shared.user_lexicons_dir,
                &updated_cfg.enabled_lexicon_packs,
            );
            reply_writer(
                writer,
                &json!({
                    "type": "remove_lexicon_pack",
                    "ok": true,
                    "lexicon_id": lexicon_id,
                    "removed": removed,
                    "packs": packs,
                }),
            );
        }
        Err(e) => reply_writer(
            writer,
            &json!({ "type": "remove_lexicon_pack", "ok": false, "error": e.to_string() }),
        ),
    }
}

pub(super) fn handle_list_rule_packs<W: Write + Send + 'static>(
    shared: &RuntimeState,
    writer: &Arc<Mutex<W>>,
) {
    let (_, cfg) = shared.config_store.snapshot();
    let health = shared.snapshot_rule_health();
    let packs = list_installed_rule_packs(
        &shared.user_rules_dir,
        &cfg.enabled_rule_packs,
        &cfg.rule_pack_settings,
        &health,
    );
    reply_writer(
        writer,
        &json!({ "type": "rule_packs", "ok": true, "packs": packs }),
    );
}

pub(super) fn handle_import_rule_pack<W: Write + Send + 'static>(
    source_path: String,
    auto_enable: bool,
    shared: &RuntimeState,
    writer: &Arc<Mutex<W>>,
) {
    let src = PathBuf::from(&source_path);
    match install_orp_into(&src, &shared.user_rules_dir) {
        Ok((manifest, dst)) => {
            let mut enabled_now = false;
            let (_, cur_cfg) = shared.config_store.snapshot();
            let already_enabled = cur_cfg
                .enabled_rule_packs
                .iter()
                .any(|id| id == &manifest.rule_id);
            if auto_enable && !already_enabled {
                let mut next_ids = cur_cfg.enabled_rule_packs.clone();
                next_ids.push(manifest.rule_id.clone());
                let patch = crate::config::ConfigPatch {
                    enabled_rule_packs: Some(next_ids),
                    ..Default::default()
                };
                if shared.config_store.apply_patch(patch).is_ok() {
                    enabled_now = true;
                }
            } else {
                enabled_now = already_enabled;
            }
            shared.reload_extension_stacks();
            let (_, updated_cfg) = shared.config_store.snapshot();
            let health = shared.snapshot_rule_health();
            let packs = list_installed_rule_packs(
                &shared.user_rules_dir,
                &updated_cfg.enabled_rule_packs,
                &updated_cfg.rule_pack_settings,
                &health,
            );
            reply_writer(
                writer,
                &json!({
                    "type": "import_rule_pack",
                    "ok": true,
                    "rule_id": manifest.rule_id,
                    "version": manifest.version,
                    "enabled": enabled_now,
                    "path": dst.to_string_lossy(),
                    "packs": packs,
                }),
            );
        }
        Err(e) => reply_writer(
            writer,
            &json!({ "type": "import_rule_pack", "ok": false, "error": e.to_string() }),
        ),
    }
}

pub(super) fn handle_remove_rule_pack<W: Write + Send + 'static>(
    rule_id: String,
    shared: &RuntimeState,
    writer: &Arc<Mutex<W>>,
) {
    let (_, cur_cfg) = shared.config_store.snapshot();
    let had_enabled = cur_cfg.enabled_rule_packs.iter().any(|id| id == &rule_id);
    let had_settings = cur_cfg.rule_pack_settings.contains_key(&rule_id);
    if had_enabled || had_settings {
        let mut settings_patch = std::collections::BTreeMap::new();
        if had_settings {
            settings_patch.insert(rule_id.clone(), std::collections::BTreeMap::new());
        }
        let next_ids: Vec<String> = cur_cfg
            .enabled_rule_packs
            .into_iter()
            .filter(|id| id != &rule_id)
            .collect();
        let _ = shared.config_store.apply_patch(crate::config::ConfigPatch {
            enabled_rule_packs: had_enabled.then_some(next_ids),
            rule_pack_settings: had_settings.then_some(settings_patch),
            ..Default::default()
        });
        shared.reload_extension_stacks();
    }
    match remove_rule_pack(&shared.user_rules_dir, &rule_id) {
        Ok(removed) => {
            let (_, updated_cfg) = shared.config_store.snapshot();
            let health = shared.snapshot_rule_health();
            let packs = list_installed_rule_packs(
                &shared.user_rules_dir,
                &updated_cfg.enabled_rule_packs,
                &updated_cfg.rule_pack_settings,
                &health,
            );
            reply_writer(
                writer,
                &json!({
                    "type": "remove_rule_pack",
                    "ok": true,
                    "rule_id": rule_id,
                    "removed": removed,
                    "packs": packs,
                }),
            );
        }
        Err(e) => reply_writer(
            writer,
            &json!({ "type": "remove_rule_pack", "ok": false, "error": e.to_string() }),
        ),
    }
}
