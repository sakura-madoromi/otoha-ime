//! Studio 本地适配。只接受固定操作，本地模型路径只用于导入。
//! 许可证：GPL-3.0-or-later
use super::{Preferences, memory, preferences};
use anyhow::{Context, Result, ensure};
use otoha_inference::pinyin::{
    DoublePinyinDef, list_builtin_scheme_metas, load_custom_double_pinyin,
    save_custom_double_pinyin,
};
use serde_json::{Value, json};
use std::{
    io::{self, Read},
    path::Path,
};

#[derive(serde::Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Request {
    Read,
    Import { source: String },
    Switch { id: String },
    Save { prefs: Box<Preferences> },
    Keymap { keymap: Box<DoublePinyinDef> },
    Words,
    Forget { key: String, word: String },
    Clear,
}

fn handle(dir: &Path, req: Request) -> Result<Value> {
    let settings = dir.join("settings.json");
    let custom = dir.join("custom_double_pinyin.json");
    let mut prefs = match req {
        Request::Import { source } => {
            super::models::import(dir, Path::new(source.trim()))?;
            return handle(dir, Request::Read);
        }
        Request::Switch { id } => {
            super::worker::Client::switch(id)?;
            return handle(dir, Request::Read);
        }
        Request::Words => return Ok(json!(memory::studio_words(dir, None)?)),
        Request::Forget { key, word } => {
            return Ok(json!(memory::studio_words(dir, Some((&key, &word)))?));
        }
        Request::Clear => {
            memory::studio_clear(dir)?;
            return Ok(json!([]));
        }
        Request::Keymap { keymap } => {
            ensure!(
                serde_json::to_vec_pretty(&keymap)?.len() < 64000,
                "键位文件过大"
            );
            let keymap = save_custom_double_pinyin(&custom, *keymap)?;
            return Ok(json!({"keymap":keymap,"schemes":list_builtin_scheme_metas(&keymap)}));
        }
        Request::Save { prefs } => {
            for p in &prefs.phrases {
                ensure!(
                    !p.code.is_empty()
                        && p.code.len() <= 32
                        && p.code
                            .bytes()
                            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b';')
                        && !p.text.is_empty()
                        && p.text.len() <= 512
                        && !p.text.chars().any(char::is_control),
                    "无效的短语"
                );
            }
            let bytes = serde_json::to_vec(&prefs)?;
            ensure!(bytes.len() <= 262144, "设置文件过大");
            otoha_protocol::fs_util::atomic_write_bytes(&settings, &bytes, 0o600, true)?;
            *prefs
        }
        Request::Read if settings.try_exists()? => {
            let mut bytes = Vec::new();
            std::fs::File::open(settings)?
                .take(262145)
                .read_to_end(&mut bytes)?;
            ensure!(bytes.len() <= 262144, "设置文件过大");
            serde_json::from_slice(&bytes)?
        }
        Request::Read => Preferences::default(),
    };
    prefs.tools_enabled = prefs.tools();
    prefs.no_tools = false;
    let mut config = prefs.runtime();
    let (models, active_model_id, supports_dag, prefix_limit) =
        super::models::catalog(dir, &mut config)?;
    for (i, p) in prefs.phrases.iter_mut().enumerate() {
        if p.id.is_empty() {
            p.id = format!("legacy-{i}");
        }
    }
    let keymap = load_custom_double_pinyin(&custom);
    Ok(
        json!({"prefix_limit":prefix_limit,"models":models,"active_model_id":active_model_id,"supports_dag":supports_dag,"prefs":prefs,"config":config,"keymap":keymap,"schemes":list_builtin_scheme_metas(&keymap)}),
    )
}
pub fn serve() -> Result<()> {
    let dir = preferences::home().context("找不到本地配置目录")?;
    let mut bytes = Vec::new();
    io::stdin().lock().take(1048577).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= 1048576, "请求过大");
    let response = handle(&dir, serde_json::from_slice(&bytes)?)?;
    serde_json::to_writer(io::stdout().lock(), &response)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn matrix_and_decoding_preferences_survive_round_trip() {
        let p: Preferences = serde_json::from_str(r#"{"advanced":{"chunk_grid_trigger_key":"shift_tab","chunk_repredict_mode":"lock_left_auto","chunk_low_margin_threshold":2.5,"beam_width":7,"stats_enabled":true,"context_disambiguation_enabled":true}}"#).unwrap();
        let p: Preferences = serde_json::from_slice(&serde_json::to_vec(&p).unwrap()).unwrap();
        let cfg = p.runtime();
        assert_eq!(cfg.chunk_grid_trigger_key, "shift_tab");
        assert_eq!(cfg.chunk_low_margin_threshold, 2.5);
        assert_eq!(cfg.beam_width, 7);
        assert!(!cfg.stats_enabled && !cfg.context_disambiguation_enabled);
        assert!(!super::super::matrix::config(&cfg, false).chunk_grid_enabled);
    }
    #[test]
    fn switches_match_runtime_and_migrate_old_settings() {
        let legacy: Preferences = serde_json::from_str(r#"{"no_tools":true}"#).unwrap();
        assert!(
            serde_json::to_value(legacy.tools())
                .unwrap()
                .as_object()
                .unwrap()
                .values()
                .all(|v| v == false)
        );
        let mut tools = serde_json::to_value(Preferences::default().tools()).unwrap();
        assert_eq!(tools.as_object().unwrap().len(), 9);
        for key in tools
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect::<Vec<_>>()
        {
            tools[&key] = json!(false);
            let prefs: Preferences =
                serde_json::from_value(json!({"tools_enabled":tools})).unwrap();
            assert_eq!(
                serde_json::to_value(prefs.runtime().tools_enabled).unwrap(),
                tools
            );
            tools[&key] = json!(true);
        }
    }
}
