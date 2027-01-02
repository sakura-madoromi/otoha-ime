//! 本地资源包导入、SAE 补丁所属模型解析与扩展包启停辅助。
//!
//! 从 `data::rpc::client` 拆出以保持每个模块 ≤ 350 行。

use std::time::Duration;

use anyhow::{Result, anyhow, bail};
use otoha_host::ipc;
use serde_json::{Value, json};

use super::parse::non_empty_str;

const IPC_SHORT: Duration = Duration::from_secs(4);
const IPC_MEDIUM: Duration = Duration::from_secs(20);

/// 识别本地资源文件后缀（支持 `.safetensors` / `.sae_patch.safetensors` / `.sae` / `.sae.json`）。
pub(crate) fn is_sae_patch_path(path: &str) -> bool {
    let lower = path.trim().to_ascii_lowercase();
    lower.ends_with(".sae")
        || lower.ends_with(".sae.json")
        || lower.ends_with(".safetensors")
}

pub(crate) fn import_local_asset(endpoint: &str, source_path: &str) -> Result<()> {
    let p = source_path.trim();
    if p.is_empty() {
        bail!("本地导入路径不能为空");
    }
    let lower = p.to_ascii_lowercase();
    if is_sae_patch_path(p) {
        let st = ipc::call_rpc(endpoint, &json!({"type": "status"}), IPC_SHORT)
            .map_err(anyhow::Error::new)?;
        let model_id = non_empty_str(&st, "model_id")
            .ok_or_else(|| anyhow!("未激活模型，无法导入 SAE 补丁"))?;
        rpc_ok(
            endpoint,
            &json!({"type": "import_sae_patch", "model_id": model_id, "source_path": p, "auto_activate": true}),
            IPC_MEDIUM,
        )
    } else if lower.ends_with(".olp") {
        rpc_ok(
            endpoint,
            &json!({"type": "import_lexicon_pack", "source_path": p, "auto_enable": true}),
            IPC_MEDIUM,
        )
    } else if lower.ends_with(".orp") {
        rpc_ok(
            endpoint,
            &json!({"type": "import_rule_pack", "source_path": p, "auto_enable": true}),
            IPC_MEDIUM,
        )
    } else {
        rpc_ok(endpoint, &json!({"type": "import_model", "source_path": p}), IPC_MEDIUM)
    }
}

pub(crate) fn active_model_for_patch(endpoint: &str, patch_id: &str) -> Result<String> {
    let list = ipc::call_rpc(endpoint, &json!({"type": "list_sae_patches"}), IPC_SHORT)
        .map_err(anyhow::Error::new)?;
    if let Some(arr) = list["patches"].as_array() {
        for p in arr {
            if p["patch_id"].as_str() == Some(patch_id)
                && let Some(mid) = p["model_id"].as_str()
            {
                return Ok(mid.to_owned());
            }
        }
    }
    let st = ipc::call_rpc(endpoint, &json!({"type": "status"}), IPC_SHORT)
        .map_err(anyhow::Error::new)?;
    non_empty_str(&st, "model_id").ok_or_else(|| anyhow!("无法定位 SAE 补丁所属模型"))
}

pub(crate) fn toggle_pack(endpoint: &str, id: &str, enabled: bool) -> Result<()> {
    let cfg = ipc::call_rpc(endpoint, &json!({"type": "get_config"}), IPC_SHORT)
        .map_err(anyhow::Error::new)?;
    let lex_list = ipc::call_rpc(endpoint, &json!({"type": "list_lexicon_packs"}), IPC_SHORT).ok();
    let is_lex = lex_list
        .and_then(|v| v["packs"].as_array().cloned())
        .is_some_and(|arr| arr.iter().any(|p| p["lexicon_id"].as_str() == Some(id)));
    let field = if is_lex { "enabled_lexicon_packs" } else { "enabled_rule_packs" };
    let mut cur: Vec<String> = cfg["config"][field]
        .as_array()
        .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect())
        .unwrap_or_default();
    if enabled {
        if !cur.iter().any(|x| x == id) {
            cur.push(id.to_owned());
        }
    } else {
        cur.retain(|x| x != id);
    }
    rpc_ok(endpoint, &json!({"type": "update_config", "patch": { field: cur }}), IPC_SHORT)
}

fn rpc_ok(endpoint: &str, req: &Value, timeout: Duration) -> Result<()> {
    let _ = ipc::call_rpc(endpoint, req, timeout).map_err(anyhow::Error::new)?;
    Ok(())
}
