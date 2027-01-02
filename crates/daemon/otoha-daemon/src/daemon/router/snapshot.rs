//! 守护进程状态摘要与 Studio 聚合快照构建路由。
//!
//! 职责：响应 `status` 与 `get_studio_snapshot` 请求，汇总本地引擎、配置、资产包与服务托管状态。
//! 边界：严格只读且零网络；`studio_snapshot` 中的 `updater` 与 `telemetry_preview` 固定置为 `null`，由控制面合并补充。
//!
//! 许可证：GPL-3.0-or-later

use crate::{
    BUILD_VERSION,
    daemon::state::{RuntimeState, reply_writer},
    inference::list_models_multi,
    package::pack_store::{list_installed_lexicon_packs, list_installed_rule_packs},
    pinyin::{list_builtin_scheme_metas, load_custom_double_pinyin},
    sae_patches::list_sae_patches,
};
use otoha_protocol::types::{DEFAULT_UPDATE_POLL_INTERVAL_SECS, ServiceStatus};
use serde_json::{Value, json};
#[cfg(target_os = "linux")]
use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use std::{
    io::Write,
    sync::{Arc, Mutex},
};

fn build_service_status_in_daemon() -> ServiceStatus {
    let runtime_bin = std::env::current_exe()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|_| "otoha-runtime".to_owned());
    let ctl_name = if cfg!(windows) {
        "otohactl.exe"
    } else {
        "otohactl"
    };
    let ctl_bin = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join(ctl_name)))
        .filter(|p| p.is_file())
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|| "otohactl".to_owned());

    #[cfg(target_os = "linux")]
    let (platform, manager, unit_installed, unit_enabled) = {
        let has_bus = std::env::var("XDG_RUNTIME_DIR")
            .ok()
            .filter(|s| !s.is_empty())
            .is_some_and(|rt| PathBuf::from(rt).join("systemd/private").exists());
        let installed = {
            let user_unit = std::env::var("XDG_CONFIG_HOME")
                .ok()
                .filter(|s| !s.is_empty())
                .map(PathBuf::from)
                .or_else(|| std::env::var("HOME").ok().map(|h| PathBuf::from(h).join(".config")))
                .is_some_and(|d| d.join("systemd/user/otoha-worker.service").is_file());
            user_unit
                || Path::new("/usr/lib/systemd/user/otoha-worker.service").is_file()
                || Path::new("/etc/systemd/user/otoha-worker.service").is_file()
        };
        let enabled = has_bus
            && Command::new("systemctl")
                .args(["--user", "is-enabled", "otoha-worker.service"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|s| s.success());
        (
            "linux".to_owned(),
            if has_bus {
                "systemd-user".to_owned()
            } else {
                "direct".to_owned()
            },
            installed,
            enabled,
        )
    };
    #[cfg(not(target_os = "linux"))]
    let (platform, manager, unit_installed, unit_enabled) = (
        std::env::consts::OS.to_owned(),
        "none".to_owned(),
        false,
        false,
    );

    ServiceStatus {
        platform,
        manager,
        runtime_online: true,
        runtime_service_installed: unit_installed,
        runtime_service_enabled: unit_enabled,
        // 守护进程严格离线，不再运行后台更新轮询器；在线检查由控制面按需驱动。
        background_updater_active: false,
        update_poll_interval_secs: DEFAULT_UPDATE_POLL_INTERVAL_SECS,
        runtime_bin,
        ctl_bin,
    }
}

pub(super) fn build_status_value(shared: &RuntimeState) -> Value {
    let (cfg_ver, cfg) = shared.config_store.snapshot();
    let meta = shared.snapshot_meta();
    let (lex_info, _) = shared.snapshot_lexicon_info();
    let learning_status = shared
        .learning_store
        .status(cfg.learning_enabled, cfg.privacy_mode);
    let active_sae_patch_id = if meta.ready && !meta.model_id.is_empty() {
        list_sae_patches(
            &shared.user_sae_patches_dir,
            &shared.model_search_dirs,
            &cfg.active_sae_patches,
            Some(&meta.model_id),
        )
        .into_iter()
        .find(|p| p.active)
        .map(|p| p.patch_id)
    } else {
        None
    };
    json!({
        "type": "status",
        "runtime_version": BUILD_VERSION,
        "model_ready": meta.ready,
        "lexicon_ready": lex_info.is_some(),
        "lexicon": lex_info,
        "model_id": meta.model_id,
        "display_name": meta.display_name,
        "spec_version": meta.spec_version,
        "min_runtime_version": meta.min_runtime_version,
        "model_version": meta.model_version,
        "vocabulary_version": meta.vocabulary_version,
        "format_version": meta.format_version,
        "step": meta.step,
        "supports_dag": meta.supports_dag,
        "active_sae_patch_id": active_sae_patch_id,
        "enabled": cfg.enabled,
        "input_scheme": cfg.input_scheme,
        "scheme_uses_semicolon": cfg.scheme_uses_semicolon,
        "traditional_chinese": cfg.traditional_chinese,
        "config_version": cfg_ver,
        "stats_enabled": cfg.stats_enabled,
        "learning_enabled": cfg.learning_enabled,
        "privacy_mode": cfg.privacy_mode,
        "trace_capture_active": cfg.trace_capture_active(),
        "auto_app_mode_enabled": cfg.auto_app_mode_enabled,
        "learning": learning_status,
        "partial_completion_enabled": cfg.partial_completion_enabled,
        "abbr_pinyin_enabled": cfg.abbr_pinyin_enabled,
        "sentence_cycle_key": cfg.sentence_cycle_key,
        "sentence_cycle_diff_badge": cfg.sentence_cycle_diff_badge,
        "sentence_cycle_hint_margin": cfg.sentence_cycle_hint_margin,
        "sentence_cycle_hint_delay_ms": cfg.sentence_cycle_hint_delay_ms,
    })
}

pub(super) fn handle_status<W: Write + Send + 'static>(
    shared: &RuntimeState,
    writer: &Arc<Mutex<W>>,
) {
    reply_writer(writer, &build_status_value(shared));
}

pub(super) fn handle_get_studio_snapshot<W: Write + Send + 'static>(
    shared: &Arc<RuntimeState>,
    writer: &Arc<Mutex<W>>,
) {
    let (cfg_ver, cfg) = shared.config_store.snapshot();
    let meta = shared.snapshot_meta();
    let models = list_models_multi(
        &shared.model_search_dirs,
        &meta.model_id,
        &meta.model_version,
    );
    let sae_patches = list_sae_patches(
        &shared.user_sae_patches_dir,
        &shared.model_search_dirs,
        &cfg.active_sae_patches,
        None,
    );
    let lexicon_packs =
        list_installed_lexicon_packs(&shared.user_lexicons_dir, &cfg.enabled_lexicon_packs);
    let rule_health = shared.snapshot_rule_health();
    let rule_packs = list_installed_rule_packs(
        &shared.user_rules_dir,
        &cfg.enabled_rule_packs,
        &cfg.rule_pack_settings,
        &rule_health,
    );
    let schemes = {
        let guard = shared.active_pack.read().unwrap();
        match guard.as_ref() {
            Some(p) => p.pinyin.list_schemes().to_vec(),
            None => {
                let custom = load_custom_double_pinyin(&shared.custom_keymap_path);
                list_builtin_scheme_metas(&custom)
            }
        }
    };
    let learning_status = shared
        .learning_store
        .status(cfg.learning_enabled, cfg.privacy_mode);
    let service = build_service_status_in_daemon();
    let status_val = build_status_value(shared);

    reply_writer(
        writer,
        &json!({
            "type": "studio_snapshot",
            "ok": true,
            "runtime_online": true,
            "service": service,
            "status": status_val,
            "config": {
                "type": "config",
                "config_version": cfg_ver,
                "config": cfg,
                "model_id": meta.model_id,
                "model_version": meta.model_version,
                "vocabulary_version": meta.vocabulary_version,
            },
            "models": {
                "type": "models",
                "active_model_id": meta.model_id,
                "models": models,
            },
            "sae_patches": {
                "ok": true,
                "patches": sae_patches,
            },
            "lexicon_packs": {
                "ok": true,
                "packs": lexicon_packs,
            },
            "rule_packs": {
                "ok": true,
                "packs": rule_packs,
            },
            "schemes": {
                "type": "schemes",
                "ok": true,
                "active_scheme": cfg.input_scheme,
                "schemes": schemes,
            },
            "learning": learning_status,
            "updater": Value::Null,
            "telemetry_preview": Value::Null,
        }),
    );
}
