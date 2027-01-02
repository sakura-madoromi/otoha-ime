//! Per-OMP 稀疏 JumpReLU SAE 特征补丁本地管理路由。
//!
//! 职责：处理 `list_sae_patches`、`import_sae_patch`、`activate_sae_patch` 与 `remove_sae_patch` 本地 IPC 请求。
//! 边界：仅操作本地补丁目录并经 `RuntimeState::apply_sae_patch_blocking` 热挂载；严格校验 `checkpoint_sha256` 绑定，禁止跨模型复用。
//!
//! 许可证：GPL-3.0-or-later

use crate::{
    daemon::state::{RuntimeState, reply_writer},
    inference::{SaePatchSet, list_models_multi},
    model_spec::read_and_verify_manifest,
    package::{manifest::is_valid_model_id, store::find_model_dir_by_id},
    sae_patches::{
        SAE_PATCH_DISABLED, SAE_PATCH_EMBEDDED, import_sae_patch, list_sae_patches,
        load_sae_patch_by_id, remove_sae_patch,
    },
};
use anyhow::{Result, ensure};
use serde_json::json;
use std::{
    io::Write,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

pub(super) fn handle_list_sae_patches<W: Write + Send + 'static>(
    model_id: Option<String>,
    shared: &Arc<RuntimeState>,
    writer: &Arc<Mutex<W>>,
) {
    let (_, cfg) = shared.config_store.snapshot();
    let filter_id = model_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let patches = list_sae_patches(
        &shared.user_sae_patches_dir,
        &shared.model_search_dirs,
        &cfg.active_sae_patches,
        filter_id,
    );
    reply_writer(
        writer,
        &json!({
            "type": "sae_patches",
            "ok": true,
            "patches": patches,
        }),
    );
}

fn auto_resolve_model_for_patch(shared: &RuntimeState, patch_path: &Path) -> Result<String> {
    let (inspected, _) = SaePatchSet::inspect_file(patch_path)?;
    let meta = shared.snapshot_meta();
    let models = list_models_multi(
        &shared.model_search_dirs,
        &meta.model_id,
        &meta.model_version,
    );
    if meta.ready && !meta.model_id.is_empty() && meta.model_version == inspected.checkpoint_sha256
    {
        return Ok(meta.model_id);
    }
    for m in models {
        if m.compatible
            && let Ok(manifest) = read_and_verify_manifest(Path::new(&m.path))
            && manifest.checkpoint_sha256 == inspected.checkpoint_sha256
        {
            return Ok(m.id);
        }
    }
    anyhow::bail!(
        "本地未找到与补丁 checkpoint_sha256={} 匹配的 OMP v2.0 模型包，请先安装对应模型或显式指定 --model",
        inspected.checkpoint_sha256
    );
}

pub(super) fn handle_import_sae_patch<W: Write + Send + 'static>(
    model_id: String,
    source_path: String,
    auto_activate: bool,
    shared: &Arc<RuntimeState>,
    writer: &Arc<Mutex<W>>,
) {
    let res = (|| -> Result<(
        otoha_protocol::types::InstalledSaePatch,
        Vec<otoha_protocol::types::InstalledSaePatch>,
    )> {
        let src = PathBuf::from(source_path.trim());
        ensure!(src.is_file(), "SAE 补丁文件不存在：{}", src.display());
        let resolved_model_id = if model_id.trim().is_empty() {
            auto_resolve_model_for_patch(shared, &src)?
        } else {
            model_id.trim().to_owned()
        };
        ensure!(
            is_valid_model_id(&resolved_model_id),
            "非法模型标识：{resolved_model_id}"
        );
        let (mut installed, loaded_patch) = import_sae_patch(
            &shared.user_sae_patches_dir,
            &shared.model_search_dirs,
            &resolved_model_id,
            &src,
        )?;
        if auto_activate {
            let meta = shared.snapshot_meta();
            if meta.ready && meta.model_id == resolved_model_id {
                shared.apply_sae_patch_blocking(Some(loaded_patch))?;
            }
            shared
                .config_store
                .set_active_sae_patch(&resolved_model_id, Some(installed.patch_id.clone()))?;
            installed.active = true;
        }
        let (_, cfg) = shared.config_store.snapshot();
        let patches = list_sae_patches(
            &shared.user_sae_patches_dir,
            &shared.model_search_dirs,
            &cfg.active_sae_patches,
            None,
        );
        Ok((installed, patches))
    })();

    match res {
        Ok((patch, patches)) => reply_writer(
            writer,
            &json!({
                "type": "import_sae_patch",
                "ok": true,
                "patch": patch,
                "patches": patches,
            }),
        ),
        Err(e) => reply_writer(
            writer,
            &json!({
                "type": "import_sae_patch",
                "ok": false,
                "error": e.to_string(),
            }),
        ),
    }
}

pub(super) fn handle_activate_sae_patch<W: Write + Send + 'static>(
    model_id: String,
    patch_id: Option<String>,
    shared: &Arc<RuntimeState>,
    writer: &Arc<Mutex<W>>,
) {
    let res = (|| -> Result<(
        Option<String>,
        Vec<otoha_protocol::types::InstalledSaePatch>,
    )> {
        let mid = model_id.trim();
        ensure!(is_valid_model_id(mid), "非法模型标识：{mid}");
        let _model_dir = find_model_dir_by_id(&shared.model_search_dirs, mid)
            .ok_or_else(|| anyhow::anyhow!("未找到指定 OMP 模型目录：{mid}"))?;
        let req_pid = patch_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());

        let (stored_value, loaded_patch, effective_active_id) = match req_pid {
            None | Some(SAE_PATCH_DISABLED) => (Some(SAE_PATCH_DISABLED.to_owned()), None, None),
            Some(pid) => {
                let loaded = load_sae_patch_by_id(
                    &shared.user_sae_patches_dir,
                    &shared.model_search_dirs,
                    mid,
                    pid,
                )?;
                (Some(pid.to_owned()), Some(loaded), Some(pid.to_owned()))
            }
        };

        let meta = shared.snapshot_meta();
        if meta.ready && meta.model_id == mid {
            shared.apply_sae_patch_blocking(loaded_patch)?;
        }

        shared.config_store.set_active_sae_patch(mid, stored_value)?;

        let (_, cfg) = shared.config_store.snapshot();
        let patches = list_sae_patches(
            &shared.user_sae_patches_dir,
            &shared.model_search_dirs,
            &cfg.active_sae_patches,
            None,
        );
        Ok((effective_active_id, patches))
    })();

    match res {
        Ok((active_patch_id, patches)) => reply_writer(
            writer,
            &json!({
                "type": "activate_sae_patch",
                "ok": true,
                "model_id": model_id,
                "patch_id": patch_id,
                "active_patch_id": active_patch_id,
                "patches": patches,
            }),
        ),
        Err(e) => reply_writer(
            writer,
            &json!({
                "type": "activate_sae_patch",
                "ok": false,
                "error": e.to_string(),
            }),
        ),
    }
}

pub(super) fn handle_remove_sae_patch<W: Write + Send + 'static>(
    model_id: String,
    patch_id: String,
    shared: &Arc<RuntimeState>,
    writer: &Arc<Mutex<W>>,
) {
    let res = (|| -> Result<(bool, Vec<otoha_protocol::types::InstalledSaePatch>)> {
        let mid = model_id.trim();
        let pid = patch_id.trim();
        ensure!(is_valid_model_id(mid), "非法模型标识：{mid}");
        ensure!(
            pid != SAE_PATCH_EMBEDDED,
            "模型包内嵌的 SAE 补丁（{SAE_PATCH_EMBEDDED}）为只读资产，不可删除（可停用）"
        );
        let removed = remove_sae_patch(&shared.user_sae_patches_dir, mid, pid)?;
        let (_, cfg_before) = shared.config_store.snapshot();
        let was_active = cfg_before.active_sae_patches.get(mid).map(String::as_str) == Some(pid);
        if was_active {
            shared
                .config_store
                .set_active_sae_patch(mid, Some(SAE_PATCH_DISABLED.to_owned()))?;
            let meta = shared.snapshot_meta();
            if meta.ready && meta.model_id == mid {
                shared.apply_sae_patch_blocking(None)?;
            }
        }
        let (_, cfg_after) = shared.config_store.snapshot();
        let patches = list_sae_patches(
            &shared.user_sae_patches_dir,
            &shared.model_search_dirs,
            &cfg_after.active_sae_patches,
            None,
        );
        Ok((removed, patches))
    })();

    match res {
        Ok((removed, patches)) => reply_writer(
            writer,
            &json!({
                "type": "remove_sae_patch",
                "ok": true,
                "model_id": model_id,
                "patch_id": patch_id,
                "removed": removed,
                "patches": patches,
            }),
        ),
        Err(e) => reply_writer(
            writer,
            &json!({
                "type": "remove_sae_patch",
                "ok": false,
                "error": e.to_string(),
            }),
        ),
    }
}
