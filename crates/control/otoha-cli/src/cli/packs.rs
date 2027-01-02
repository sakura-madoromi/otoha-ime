//! `otohactl lexicon` 与 `rule` 扩展词库/规则包管理子命令处理模块。
//!
//! 职责：本地扩展包的列出、导入与卸载直连离线守护进程；官方目录查询与下载安装由 `otoha-updater` 验签后委派守护进程热挂载。
//! 边界：下载临时文件安装完成后立即清理，不修改守护进程之外的运行配置。
//!
//! 许可证：GPL-3.0-or-later

use super::{
    LexiconCmd, OutputMode, RuleCmd,
    dispatch::{RPC_MEDIUM, RPC_SHORT, block_on_updater, make_ipc_host, open_updater},
    emit_progress, emit_result,
};
use crate::{
    error::{CtlError, CtlResult},
    ipc::call_rpc,
};
use otoha_protocol::types::UpdateProgressEvent;
use otoha_updater::poller::UpdaterHostCallbacks;
use serde_json::{Value, json};
use std::fs;

pub(super) fn handle_lexicon(ep: &str, mode: OutputMode, action: LexiconCmd) -> CtlResult<()> {
    match action {
        LexiconCmd::List => {
            let val = call_rpc(ep, &json!({"type": "list_lexicon_packs"}), RPC_SHORT)?;
            emit_result(mode, &val, None);
            Ok(())
        }
        LexiconCmd::Remote => {
            let upd = open_updater()?;
            let lexicons = upd
                .snapshot()
                .catalog
                .map(|c| json!(c.lexicons))
                .unwrap_or(Value::Null);
            emit_result(mode, &json!({"ok": true, "lexicons": lexicons}), None);
            Ok(())
        }
        LexiconCmd::Import { path, no_enable } => {
            let val = call_rpc(
                ep,
                &json!({"type": "import_lexicon_pack", "source_path": path, "auto_enable": !no_enable}),
                RPC_MEDIUM,
            )?;
            emit_result(mode, &val, None);
            Ok(())
        }
        LexiconCmd::Install {
            lexicon_id,
            no_enable,
        } => {
            let upd = open_updater()?;
            let host = make_ipc_host(ep);
            let (_, runtime_ver) = host.runtime_identity();
            let (entry, olp_path, _guard) = block_on_updater(upd.download_lexicon_to_cache(
                &lexicon_id,
                &runtime_ver,
                |ev| emit_progress(mode, &ev),
            ))?;
            emit_progress(
                mode,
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
            let imported = host.import_lexicon_file(&olp_path, !no_enable);
            let _ = fs::remove_file(&olp_path);
            let imported = imported.map_err(CtlError::from_anyhow)?;
            upd.clear_last_error();
            let val = json!({
                "type": "updater_download_lexicon",
                "ok": true,
                "lexicon_id": imported["lexicon_id"],
                "version": imported["version"],
                "enabled": imported["enabled"],
                "packs": imported["packs"],
                "snapshot": upd.snapshot(),
            });
            emit_result(mode, &val, None);
            Ok(())
        }
        LexiconCmd::Remove { lexicon_id } => {
            let val = call_rpc(
                ep,
                &json!({"type": "remove_lexicon_pack", "lexicon_id": lexicon_id}),
                RPC_MEDIUM,
            )?;
            emit_result(mode, &val, None);
            Ok(())
        }
    }
}

pub(super) fn handle_rule(ep: &str, mode: OutputMode, action: RuleCmd) -> CtlResult<()> {
    match action {
        RuleCmd::List => {
            let val = call_rpc(ep, &json!({"type": "list_rule_packs"}), RPC_SHORT)?;
            emit_result(mode, &val, None);
            Ok(())
        }
        RuleCmd::Remote => {
            let upd = open_updater()?;
            let rules = upd
                .snapshot()
                .catalog
                .map(|c| json!(c.rules))
                .unwrap_or(Value::Null);
            emit_result(mode, &json!({"ok": true, "rules": rules}), None);
            Ok(())
        }
        RuleCmd::Import { path, no_enable } => {
            let val = call_rpc(
                ep,
                &json!({"type": "import_rule_pack", "source_path": path, "auto_enable": !no_enable}),
                RPC_MEDIUM,
            )?;
            emit_result(mode, &val, None);
            Ok(())
        }
        RuleCmd::Install { rule_id, no_enable } => {
            let upd = open_updater()?;
            let host = make_ipc_host(ep);
            let (_, runtime_ver) = host.runtime_identity();
            let (entry, orp_path, _guard) = block_on_updater(upd.download_rule_to_cache(
                &rule_id,
                &runtime_ver,
                |ev| emit_progress(mode, &ev),
            ))?;
            emit_progress(
                mode,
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
            let imported = host.import_rule_file(&orp_path, !no_enable);
            let _ = fs::remove_file(&orp_path);
            let imported = imported.map_err(CtlError::from_anyhow)?;
            upd.clear_last_error();
            let val = json!({
                "type": "updater_download_rule",
                "ok": true,
                "rule_id": imported["rule_id"],
                "version": imported["version"],
                "enabled": imported["enabled"],
                "packs": imported["packs"],
                "snapshot": upd.snapshot(),
            });
            emit_result(mode, &val, None);
            Ok(())
        }
        RuleCmd::Remove { rule_id } => {
            let val = call_rpc(
                ep,
                &json!({"type": "remove_rule_pack", "rule_id": rule_id}),
                RPC_MEDIUM,
            )?;
            emit_result(mode, &val, None);
            Ok(())
        }
    }
}
