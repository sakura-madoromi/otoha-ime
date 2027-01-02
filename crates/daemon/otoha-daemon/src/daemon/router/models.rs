//! 本地 OMP v2.0 模型包列表、热切换与离线导入路由。
//!
//! 职责：处理 `list_models`、`switch_model` 与 `import_model` 本地 IPC 请求。
//! 边界：仅操作本地模型目录并经 `RuntimeState::apply_swap_blocking` 热切换，不涉及在线目录、下载或模型钉选更新状态。
//!
//! 许可证：GPL-3.0-or-later

use crate::{
    daemon::state::{ActiveModelMeta, RuntimeState, reply_writer},
    inference::{LoadedPack, list_models_multi},
    package::{
        manifest::is_valid_model_id,
        store::{find_model_dir_by_id, install_omp_into},
    },
};
use anyhow::{Result, ensure};
use serde_json::json;
use std::{
    io::Write,
    path::PathBuf,
    sync::{Arc, Mutex},
};

pub(super) fn handle_list_models<W: Write + Send + 'static>(
    shared: &RuntimeState,
    writer: &Arc<Mutex<W>>,
) {
    let meta = shared.snapshot_meta();
    let models = list_models_multi(
        &shared.model_search_dirs,
        &meta.model_id,
        &meta.model_version,
    );
    reply_writer(
        writer,
        &json!({ "type": "models", "active_model_id": meta.model_id, "models": models }),
    );
}

pub(super) fn handle_switch_model<W: Write + Send + 'static>(
    model_id: String,
    shared: &RuntimeState,
    writer: &Arc<Mutex<W>>,
) {
    if !is_valid_model_id(&model_id) {
        reply_writer(
            writer,
            &json!({ "type": "switch_model", "ok": false, "error": "非法模型标识" }),
        );
        return;
    }
    let result = (|| -> Result<ActiveModelMeta> {
        let target_dir = find_model_dir_by_id(&shared.model_search_dirs, &model_id)
            .ok_or_else(|| anyhow::anyhow!("未找到指定模型目录：{model_id}"))?;
        let pack = LoadedPack::load(&target_dir)?;
        shared.apply_swap_blocking(pack, model_id.clone(), &target_dir)
    })();
    match result {
        Ok(meta) => reply_writer(
            writer,
            &json!({
                "type": "switch_model",
                "ok": true,
                "model_id": meta.model_id,
                "display_name": meta.display_name,
                "spec_version": meta.spec_version,
                "min_runtime_version": meta.min_runtime_version,
                "model_version": meta.model_version,
                "vocabulary_version": meta.vocabulary_version,
                "format_version": meta.format_version,
                "step": meta.step,
            }),
        ),
        Err(e) => reply_writer(
            writer,
            &json!({ "type": "switch_model", "ok": false, "error": e.to_string() }),
        ),
    }
}

pub(super) fn handle_import_model<W: Write + Send + 'static>(
    source_path: String,
    shared: &RuntimeState,
    writer: &Arc<Mutex<W>>,
) {
    let res = (|| -> Result<(String, bool)> {
        let src = PathBuf::from(source_path.trim());
        ensure!(
            src.exists(),
            "所选路径不存在，请提供有效的 .omp 模型包文件或解压后的 OMP 模型目录"
        );
        let (pack, model_id, dst) = install_omp_into(&src, &shared.user_models_dir)?;
        let was_standby = !shared.is_model_ready();
        if was_standby {
            shared.apply_swap_blocking(pack, model_id.clone(), &dst)?;
        }
        Ok((model_id, was_standby))
    })();
    match res {
        Ok((id, auto_activated)) => reply_writer(
            writer,
            &json!({
                "type": "import_model",
                "ok": true,
                "model_id": id,
                "auto_activated": auto_activated,
            }),
        ),
        Err(e) => reply_writer(
            writer,
            &json!({ "type": "import_model", "ok": false, "error": e.to_string() }),
        ),
    }
}
