//! `otohactl` 本地配置、方案、短语、统计、隐私与习惯学习子命令处理模块。
//!
//! 职责：将离线本地数据类子命令直接映射为 `otoha-runtime` 本地 Unix Socket RPC 调用。
//! 边界：严格离线，不调用 `otoha-updater` 或网络接口。
//!
//! 许可证：GPL-3.0-or-later

use super::{
    AppModeCmd, ConfigCmd, KeymapCmd, LearningCmd, OutputMode, PhrasesCmd, PrivacyCmd, SchemeCmd,
    StatsCmd,
    dispatch::{RPC_MEDIUM, RPC_SHORT, read_stdin_json, read_stdin_string},
    emit_result,
};
use crate::{
    error::{CtlError, CtlResult},
    ipc::call_rpc,
};
use serde_json::{Value, json};

pub(super) fn handle_config(ep: &str, mode: OutputMode, action: ConfigCmd) -> CtlResult<()> {
    match action {
        ConfigCmd::Get { key } => {
            let val = call_rpc(ep, &json!({"type": "get_config"}), RPC_SHORT)?;
            if let Some(k) = key {
                let field = val["config"].get(&k).cloned().unwrap_or(Value::Null);
                emit_result(mode, &json!({"ok": true, "key": k, "value": field}), None);
            } else {
                emit_result(mode, &val, None);
            }
            Ok(())
        }
        ConfigCmd::Set { key, value } => {
            let parsed_val: Value =
                serde_json::from_str(&value).unwrap_or(Value::String(value));
            let mut map = serde_json::Map::new();
            map.insert(key, parsed_val);
            let val = call_rpc(
                ep,
                &json!({"type": "update_config", "patch": Value::Object(map)}),
                RPC_MEDIUM,
            )?;
            emit_result(mode, &val, None);
            Ok(())
        }
        ConfigCmd::Patch { stdin } => {
            if !stdin {
                return Err(CtlError::invalid_argument(
                    "请使用 --stdin 从标准输入传入 JSON 配置补丁",
                ));
            }
            let patch = read_stdin_json()?;
            let val = call_rpc(
                ep,
                &json!({"type": "update_config", "patch": patch}),
                RPC_MEDIUM,
            )?;
            emit_result(mode, &val, None);
            Ok(())
        }
    }
}

pub(super) fn handle_scheme(ep: &str, mode: OutputMode, action: SchemeCmd) -> CtlResult<()> {
    match action {
        SchemeCmd::List => {
            let val = call_rpc(ep, &json!({"type": "list_schemes"}), RPC_SHORT)?;
            emit_result(mode, &val, None);
            Ok(())
        }
        SchemeCmd::Use { scheme_id } => {
            let val = call_rpc(
                ep,
                &json!({"type": "update_config", "patch": {"input_scheme": scheme_id}}),
                RPC_SHORT,
            )?;
            emit_result(mode, &val, None);
            Ok(())
        }
        SchemeCmd::Keymap { action } => match action {
            KeymapCmd::Get => {
                let val = call_rpc(ep, &json!({"type": "get_custom_keymap"}), RPC_SHORT)?;
                emit_result(mode, &val, None);
                Ok(())
            }
            KeymapCmd::Set { stdin } => {
                if !stdin {
                    return Err(CtlError::invalid_argument("请使用 --stdin 传入键位 JSON"));
                }
                let keymap = read_stdin_json()?;
                let val = call_rpc(
                    ep,
                    &json!({"type": "save_custom_keymap", "keymap": keymap}),
                    RPC_SHORT,
                )?;
                emit_result(mode, &val, None);
                Ok(())
            }
        },
    }
}

pub(super) fn handle_phrases(ep: &str, mode: OutputMode, action: PhrasesCmd) -> CtlResult<()> {
    match action {
        PhrasesCmd::List => {
            let val = call_rpc(ep, &json!({"type": "get_user_phrases"}), RPC_SHORT)?;
            emit_result(mode, &val, None);
            Ok(())
        }
        PhrasesCmd::Save { stdin } => {
            if !stdin {
                return Err(CtlError::invalid_argument(
                    "请使用 --stdin 传入短语 JSON 数组",
                ));
            }
            let phrases = read_stdin_json()?;
            let val = call_rpc(
                ep,
                &json!({"type": "save_user_phrases", "phrases": phrases}),
                RPC_SHORT,
            )?;
            emit_result(mode, &val, None);
            Ok(())
        }
        PhrasesCmd::Import { stdin, merge } => {
            if !stdin {
                return Err(CtlError::invalid_argument("请使用 --stdin 传入短语文本"));
            }
            let raw_text = read_stdin_string()?;
            let val = call_rpc(
                ep,
                &json!({"type": "import_user_phrases", "raw_text": raw_text, "merge": merge}),
                RPC_SHORT,
            )?;
            emit_result(mode, &val, None);
            Ok(())
        }
    }
}

pub(super) fn handle_stats(ep: &str, mode: OutputMode, action: StatsCmd) -> CtlResult<()> {
    match action {
        StatsCmd::Show { range } => {
            let val = call_rpc(ep, &json!({"type": "get_stats", "range": range}), RPC_SHORT)?;
            emit_result(mode, &val, None);
            Ok(())
        }
        StatsCmd::Export { range, format } => {
            let val = call_rpc(
                ep,
                &json!({"type": "export_stats", "range": range, "format": format}),
                RPC_SHORT,
            )?;
            emit_result(mode, &val, None);
            Ok(())
        }
        StatsCmd::Reset => {
            let val = call_rpc(ep, &json!({"type": "reset_stats"}), RPC_SHORT)?;
            emit_result(mode, &val, Some("已清空本地脱敏打字统计"));
            Ok(())
        }
    }
}

pub(super) fn handle_privacy(ep: &str, mode: OutputMode, action: PrivacyCmd) -> CtlResult<()> {
    match action {
        PrivacyCmd::Status => {
            let val = call_rpc(ep, &json!({"type": "get_learning_status"}), RPC_SHORT)?;
            emit_result(mode, &val, None);
            Ok(())
        }
        PrivacyCmd::On => {
            let val = call_rpc(
                ep,
                &json!({"type": "update_config", "patch": {"privacy_mode": true}}),
                RPC_SHORT,
            )?;
            emit_result(mode, &val, Some("已开启全局严格无痕隐私模式（ZDR）"));
            Ok(())
        }
        PrivacyCmd::Off => {
            let val = call_rpc(
                ep,
                &json!({"type": "update_config", "patch": {"privacy_mode": false}}),
                RPC_SHORT,
            )?;
            emit_result(mode, &val, Some("已关闭全局隐私模式"));
            Ok(())
        }
    }
}

pub(super) fn handle_learning(ep: &str, mode: OutputMode, action: LearningCmd) -> CtlResult<()> {
    match action {
        LearningCmd::Status => {
            let val = call_rpc(ep, &json!({"type": "get_learning_status"}), RPC_SHORT)?;
            emit_result(mode, &val, None);
            Ok(())
        }
        LearningCmd::Enable => {
            let val = call_rpc(
                ep,
                &json!({"type": "update_config", "patch": {"learning_enabled": true}}),
                RPC_SHORT,
            )?;
            emit_result(mode, &val, Some("已启用用户输入习惯学习"));
            Ok(())
        }
        LearningCmd::Disable => {
            let val = call_rpc(
                ep,
                &json!({"type": "update_config", "patch": {"learning_enabled": false}}),
                RPC_SHORT,
            )?;
            emit_result(mode, &val, Some("已停用用户输入习惯学习"));
            Ok(())
        }
        LearningCmd::List {
            query,
            limit,
            offset,
        } => {
            let val = call_rpc(
                ep,
                &json!({"type": "list_learned_entries", "query": query, "limit": limit, "offset": offset}),
                RPC_SHORT,
            )?;
            emit_result(mode, &val, None);
            Ok(())
        }
        LearningCmd::Forget { pinyin_key, word } => {
            let val = call_rpc(
                ep,
                &json!({"type": "forget_learned_entry", "pinyin_key": pinyin_key, "word": word}),
                RPC_SHORT,
            )?;
            emit_result(mode, &val, None);
            Ok(())
        }
        LearningCmd::Clear { include_stats, yes } => {
            if !yes && !mode.is_machine() {
                return Err(CtlError::invalid_argument(
                    "清除操作不可逆，请追加 --yes / -y 确认",
                ));
            }
            let val = call_rpc(
                ep,
                &json!({"type": "clear_learning", "include_stats": include_stats}),
                RPC_MEDIUM,
            )?;
            emit_result(mode, &val, Some("已物理清除全部自动学习记录"));
            Ok(())
        }
        LearningCmd::AppModes { action } => match action {
            AppModeCmd::List => {
                let val = call_rpc(ep, &json!({"type": "list_app_modes"}), RPC_SHORT)?;
                emit_result(mode, &val, None);
                Ok(())
            }
            AppModeCmd::Set { app, mode: m } => {
                let app_trimmed = app.trim();
                if app_trimmed.is_empty()
                    || app_trimmed.len() > 128
                    || app_trimmed.chars().any(char::is_control)
                {
                    return Err(CtlError::invalid_argument("无效的应用标识"));
                }
                let normalized_mode = m.trim().to_ascii_lowercase();
                if !matches!(normalized_mode.as_str(), "zh" | "en" | "auto") {
                    return Err(CtlError::invalid_argument(format!(
                        "非法初始模式：{m}（仅支持 auto、zh 或 en）"
                    )));
                }
                let val = call_rpc(
                    ep,
                    &json!({"type": "set_app_mode_override", "app": app_trimmed, "mode": normalized_mode}),
                    RPC_SHORT,
                )?;
                emit_result(mode, &val, None);
                Ok(())
            }
            AppModeCmd::Reset { app } => {
                let val = call_rpc(ep, &json!({"type": "reset_app_mode", "app": app}), RPC_SHORT)?;
                emit_result(mode, &val, None);
                Ok(())
            }
        },
    }
}
