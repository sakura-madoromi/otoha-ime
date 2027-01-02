//! 守护进程主配置读取、预校验与原子补丁写入路由。
//!
//! 职责：处理 `get_config` 与 `update_config`，在落盘前执行诊断公钥/知情同意预校验并同步派生运行态标记与缓存失效。
//! 边界：完整接纳 `patch.updater` 写入 `ConfigStore` 维持单一事实源，但不直接触发任何联网更新器逻辑。
//!
//! 许可证：GPL-3.0-or-later

use crate::{
    daemon::state::{RuntimeState, reply_writer},
    trace::validate_recipient_public_key,
};
use anyhow::{Result, ensure};
use otoha_protocol::types::TRACE_CONSENT_MANIFEST_VERSION;
use serde_json::json;
use std::{
    io::Write,
    sync::{Arc, Mutex},
};

pub(super) fn handle_get_config<W: Write + Send + 'static>(
    shared: &RuntimeState,
    writer: &Arc<Mutex<W>>,
) {
    let (cfg_ver, cfg) = shared.config_store.snapshot();
    let meta = shared.snapshot_meta();
    reply_writer(
        writer,
        &json!({
            "type": "config",
            "config_version": cfg_ver,
            "config": cfg,
            "model_id": meta.model_id,
            "model_version": meta.model_version,
            "vocabulary_version": meta.vocabulary_version,
        }),
    );
}

fn validate_and_enrich_config_patch(
    next: &mut crate::config::RuntimeConfig,
    trace_pubkey_updated: bool,
) -> Result<()> {
    if trace_pubkey_updated || next.trace_capture.enabled {
        if next.trace_capture.recipient_public_key.trim().is_empty() {
            if next.trace_capture.enabled {
                anyhow::bail!("启用加密输入诊断语料采集前，必须导入合法的 OpenPGP 公钥");
            }
            next.trace_capture.recipient_fingerprint.clear();
            next.trace_capture.recipient_uid.clear();
            next.trace_capture.recipient_key_alg.clear();
        } else {
            let validated =
                validate_recipient_public_key(next.trace_capture.recipient_public_key.as_bytes())?;
            next.trace_capture.recipient_public_key = validated.info.armored_public_key;
            next.trace_capture.recipient_fingerprint = validated.info.fingerprint;
            next.trace_capture.recipient_uid = validated.info.primary_uid;
            next.trace_capture.recipient_key_alg = validated.info.encryption_subkey_alg;
        }
    }
    if next.trace_capture.enabled {
        ensure!(
            next.trace_capture.consent_manifest_version == TRACE_CONSENT_MANIFEST_VERSION
                && next.trace_capture.consented_at.is_some(),
            "启用加密输入诊断语料采集前，必须阅读完整采集清单并完成 10 秒知情确认"
        );
    }
    Ok(())
}

pub(super) fn handle_update_config<W: Write + Send + 'static>(
    patch: crate::config::ConfigPatch,
    shared: &RuntimeState,
    writer: &Arc<Mutex<W>>,
) {
    let prev = shared.config_store.snapshot().1;
    let discard_trace_buffer = patch
        .trace_capture
        .as_ref()
        .and_then(|p| p.discard_buffer)
        .unwrap_or(false);
    let trace_pubkey_updated = patch
        .trace_capture
        .as_ref()
        .and_then(|p| p.recipient_public_key.as_ref())
        .is_some();

    // 先在内存预览副本上校验，避免失败补丁部分落盘或污染运行态派生标记。
    {
        let mut preview = prev.clone();
        preview.apply_patch(patch.clone());
        if let Err(e) = validate_and_enrich_config_patch(&mut preview, trace_pubkey_updated) {
            reply_writer(
                writer,
                &json!({ "type": "config", "ok": false, "error": e.to_string() }),
            );
            return;
        }
    }

    match shared.config_store.apply_patch_with(patch, |next| {
        validate_and_enrich_config_patch(next, trace_pubkey_updated)
    }) {
        Ok((_ver, _cfg)) => {
            shared.sync_scheme_semicolon_flag();
            shared.sync_decoding_derived_flags();
            let (cfg_ver, cfg) = shared.config_store.snapshot();
            if cfg.privacy_mode != prev.privacy_mode {
                if cfg.privacy_mode {
                    shared.stats_store.flush_pending();
                    shared.trace_recorder.on_privacy_pause();
                }
                shared.learning_store.set_privacy_mode(cfg.privacy_mode);
            }
            shared
                .trace_recorder
                .reconfigure(&cfg, discard_trace_buffer);
            if cfg.privacy_mode {
                shared.learning_store.clear_manual_app_modes();
            } else if cfg.app_mode_overrides != prev.app_mode_overrides {
                for (app, mode) in &cfg.app_mode_overrides {
                    if prev.app_mode_overrides.get(app) != Some(mode) {
                        shared.learning_store.evict_manual_app_modes_matching(app);
                    }
                }
                for app in prev.app_mode_overrides.keys() {
                    if !cfg.app_mode_overrides.contains_key(app) {
                        shared.learning_store.evict_manual_app_modes_matching(app);
                    }
                }
            }
            if cfg.enabled_lexicon_packs != prev.enabled_lexicon_packs
                || cfg.enabled_rule_packs != prev.enabled_rule_packs
                || cfg.rule_pack_settings != prev.rule_pack_settings
            {
                shared.reload_extension_stacks();
            }
            if cfg.beam_width != prev.beam_width
                || cfg.tab_beam_width != prev.tab_beam_width
                || cfg.effective_beam_width != prev.effective_beam_width
                || cfg.beam_prune_gap_auto != prev.beam_prune_gap_auto
                || (cfg.beam_prune_gap - prev.beam_prune_gap).abs() > 1e-5
                || (cfg.effective_beam_prune_gap - prev.effective_beam_prune_gap).abs() > 1e-5
                || cfg.max_segmentation_paths != prev.max_segmentation_paths
                || cfg.abbr_pinyin_enabled != prev.abbr_pinyin_enabled
                || cfg.input_scheme != prev.input_scheme
                || cfg.learning_enabled != prev.learning_enabled
                || cfg.context_disambiguation_enabled != prev.context_disambiguation_enabled
                || cfg.traditional_chinese != prev.traditional_chinese
                || cfg.privacy_mode != prev.privacy_mode
            {
                shared.clear_all_caches();
            }
            reply_writer(
                writer,
                &json!({ "type": "config", "ok": true, "config_version": cfg_ver, "config": cfg }),
            );
        }
        Err(e) => reply_writer(
            writer,
            &json!({ "type": "config", "ok": false, "error": e.to_string() }),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_and_enrich_config_patch_rejects_missing_key_or_consent() {
        let mut cfg = crate::config::RuntimeConfig::default();
        cfg.trace_capture.enabled = true;
        assert!(validate_and_enrich_config_patch(&mut cfg, false).is_err());

        cfg.trace_capture.enabled = false;
        cfg.trace_capture.recipient_public_key = "not-a-valid-pgp-key".into();
        assert!(validate_and_enrich_config_patch(&mut cfg, true).is_err());
    }

    #[test]
    fn legacy_enabled_false_patch_is_ignored_while_privacy_and_excluded_apps_hold() {
        use crate::daemon::state::tests::make_test_runtime_state;
        use std::io::Cursor;

        let (state, dir) = make_test_runtime_state("router-legacy-enabled");
        let shared = Arc::new(state);
        let input = concat!(
            "{\"type\":\"update_config\",\"patch\":{\"enabled\":false,\"excluded_apps\":[\"keepassxc\"],\"privacy_mode\":true}}\n",
            "{\"type\":\"status\"}\n",
            "{\"type\":\"predict\",\"version\":1,\"session\":1,\"request\":1,\"pinyin\":[\"ni\",\"hao\"],\"spans\":[{\"start\":0,\"end\":2},{\"start\":2,\"end\":5}],\"app\":\"keepassxc\"}\n",
        );
        let reader = Cursor::new(input.as_bytes());
        let writer = Arc::new(Mutex::new(Vec::<u8>::new()));

        super::super::handle_client(reader, writer.clone(), shared.clone(), true);

        let raw_out = String::from_utf8(writer.lock().unwrap().clone()).unwrap();
        let lines: Vec<serde_json::Value> = raw_out
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(lines.len(), 3, "{lines:?}");
        assert_eq!(lines[0]["ok"], true);
        assert!(lines[0]["config"].get("enabled").is_none());
        assert_eq!(lines[0]["config"]["privacy_mode"], true);
        assert_eq!(lines[0]["config"]["excluded_apps"][0], "keepassxc");

        assert_eq!(lines[1]["type"], "status");
        assert!(lines[1].get("enabled").is_none());
        assert_eq!(lines[1]["privacy_mode"], true);

        // 排除应用仍被阻断返回 "private"，而非已移除的 "disabled"
        assert_eq!(lines[2]["error"], "private");

        shared.learning_store.shutdown_flush();
        shared.trace_recorder.shutdown_flush();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
