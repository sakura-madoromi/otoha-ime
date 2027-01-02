//! 基于 `otoha-host` 本地 IPC 桥接离线 `otoha-daemon` 的更新器宿主回调实现。
//!
//! 职责：供 `otoha-cli` 与 `otoha-studio` 共用，将下载验签后的 `.omp`/`.olp`/`.orp` 经本机 Unix Socket 交给
//! 离线守护进程完成热导入与热切换，并在守护进程在线时把 `config.json::updater` 变更同步回其内存配置镜像。
//! 边界：仅发本机离线 IPC（`status`/`list_*_packs`/`import_*`/`switch_model`/`update_config`），不直接接触模型推理权重。
//!
//! 许可证：GPL-3.0-or-later

use crate::poller::{InstalledPackVersions, UpdaterHostCallbacks};
use anyhow::{Result, anyhow};
use otoha_host::ipc;
use otoha_protocol::types::{UpdaterConfig, UpdaterConfigPatch};
use serde_json::{Value, json};
use std::{path::Path, time::Duration};

const IPC_SHORT: Duration = Duration::from_secs(5);
const IPC_MEDIUM: Duration = Duration::from_secs(30);

/// 通过本机 Unix Socket 对接离线 `otoha-daemon` 的 [`UpdaterHostCallbacks`] 实现。
#[derive(Debug, Clone)]
pub struct DaemonIpcUpdaterHost {
    endpoint: String,
    fallback_app_version: String,
}

impl DaemonIpcUpdaterHost {
    /// 构造指向指定本机 IPC 端点的宿主桥接实例。
    pub fn new(endpoint: impl Into<String>, fallback_app_version: impl Into<String>) -> Self {
        Self {
            endpoint: endpoint.into(),
            fallback_app_version: fallback_app_version.into(),
        }
    }

    /// 返回当前绑定的本机 IPC 端点路径。
    pub fn endpoint(&self) -> &str {
        &self.endpoint
    }

    /// 查询离线守护进程当前活跃模型 ID（守护进程离线时返回空串）。
    pub fn active_model_id(&self) -> String {
        ipc::call_rpc(&self.endpoint, &json!({"type": "status"}), IPC_SHORT)
            .ok()
            .and_then(|v| v["model_id"].as_str().map(str::to_owned))
            .unwrap_or_default()
    }

    /// 当离线守护进程在线时，将更新器配置补丁同步写入其内存 `ConfigStore`（离线时静默忽略，因本地已落盘）。
    pub fn sync_updater_config(&self, cfg: &UpdaterConfig) {
        let patch = UpdaterConfigPatch {
            consent_decided: Some(cfg.consent_decided),
            update_check_enabled: Some(cfg.update_check_enabled),
            telemetry_enabled: Some(cfg.telemetry_enabled),
            auto_update_model: Some(cfg.auto_update_model),
            auto_update_packs: Some(cfg.auto_update_packs),
            model_update_scope: Some(cfg.model_update_scope.clone()),
            auto_download_app_update: Some(cfg.auto_download_app_update),
            channel: Some(cfg.channel.clone()),
            pinned_model_id: Some(cfg.pinned_model_id.clone()),
            custom_endpoint: Some(cfg.custom_endpoint.clone()),
        };
        let _ = ipc::call_rpc(
            &self.endpoint,
            &json!({"type": "update_config", "patch": {"updater": patch}}),
            IPC_SHORT,
        );
    }

    /// 委托离线守护进程导入已校验 `.omp` 模型包，并按 `auto_switch` 决定是否热切换激活。
    pub fn import_model_file(&self, omp_path: &Path, auto_switch: bool) -> Result<String> {
        let imported = ipc::call_rpc(
            &self.endpoint,
            &json!({
                "type": "import_model",
                "source_path": omp_path.to_string_lossy(),
            }),
            IPC_MEDIUM,
        )
        .map_err(anyhow::Error::new)?;
        let model_id = imported["model_id"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| anyhow!("守护进程未返回已导入模型 ID"))?
            .to_owned();
        if auto_switch && imported["auto_activated"].as_bool() != Some(true) {
            self.switch_model(&model_id)?;
        }
        Ok(model_id)
    }

    /// 委托离线守护进程热切换至已安装的指定模型 ID。
    pub fn switch_model(&self, model_id: &str) -> Result<Value> {
        ipc::call_rpc(
            &self.endpoint,
            &json!({"type": "switch_model", "model_id": model_id}),
            IPC_MEDIUM,
        )
        .map_err(anyhow::Error::new)
    }

    /// 委托离线守护进程导入已校验 `.olp` 词库包并按 `auto_enable` 热挂载，返回原始响应。
    pub fn import_lexicon_file(&self, olp_path: &Path, auto_enable: bool) -> Result<Value> {
        ipc::call_rpc(
            &self.endpoint,
            &json!({
                "type": "import_lexicon_pack",
                "source_path": olp_path.to_string_lossy(),
                "auto_enable": auto_enable,
            }),
            IPC_MEDIUM,
        )
        .map_err(anyhow::Error::new)
    }

    /// 委托离线守护进程导入已校验 `.orp` 规则包并按 `auto_enable` 热挂载，返回原始响应。
    pub fn import_rule_file(&self, orp_path: &Path, auto_enable: bool) -> Result<Value> {
        ipc::call_rpc(
            &self.endpoint,
            &json!({
                "type": "import_rule_pack",
                "source_path": orp_path.to_string_lossy(),
                "auto_enable": auto_enable,
            }),
            IPC_MEDIUM,
        )
        .map_err(anyhow::Error::new)
    }
}

impl UpdaterHostCallbacks for DaemonIpcUpdaterHost {
    fn runtime_identity(&self) -> (String, String) {
        match ipc::call_rpc(&self.endpoint, &json!({"type": "status"}), IPC_SHORT) {
            Ok(st) => {
                let model_id = st["model_id"].as_str().unwrap_or("").to_owned();
                let runtime_ver = st["runtime_version"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .unwrap_or_else(|| self.fallback_app_version.clone());
                (model_id, runtime_ver)
            }
            Err(_) => (String::new(), self.fallback_app_version.clone()),
        }
    }

    fn installed_pack_versions(&self) -> InstalledPackVersions {
        let lex = ipc::call_rpc(
            &self.endpoint,
            &json!({"type": "list_lexicon_packs"}),
            IPC_SHORT,
        )
        .ok()
        .and_then(|v| v["packs"].as_array().cloned())
        .unwrap_or_default()
        .into_iter()
        .filter_map(|p| {
            Some((
                p["lexicon_id"].as_str()?.to_owned(),
                p["version"].as_str()?.to_owned(),
            ))
        })
        .collect();

        let rules = ipc::call_rpc(
            &self.endpoint,
            &json!({"type": "list_rule_packs"}),
            IPC_SHORT,
        )
        .ok()
        .and_then(|v| v["packs"].as_array().cloned())
        .unwrap_or_default()
        .into_iter()
        .filter_map(|p| {
            Some((
                p["rule_id"].as_str()?.to_owned(),
                p["version"].as_str()?.to_owned(),
            ))
        })
        .collect();

        (lex, rules)
    }

    fn import_and_switch_model(&self, omp_path: &Path) -> Result<(Option<String>, String)> {
        let prev = {
            let cur = self.active_model_id();
            (!cur.is_empty()).then_some(cur)
        };
        let new_id = self.import_model_file(omp_path, true)?;
        Ok((prev, new_id))
    }

    fn import_lexicon_pack(&self, olp_path: &Path) -> Result<()> {
        let _ = self.import_lexicon_file(olp_path, true)?;
        Ok(())
    }

    fn import_rule_pack(&self, orp_path: &Path) -> Result<()> {
        let _ = self.import_rule_file(orp_path, true)?;
        Ok(())
    }
}
