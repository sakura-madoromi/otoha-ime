//! `otoha-runtime infer` 与 `otoha-runtime compose-eval` 双评测口径隔离及沙箱集成测试。
//!
//! 许可证：GPL-3.0-or-later

use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

fn find_test_model() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("OTOHA_TEST_OMP_MODEL").filter(|v| !v.is_empty()) {
        let pb = PathBuf::from(p);
        if pb.exists() {
            return Some(pb);
        }
    }
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf();
    let bundled = root.join("packaging/dist/otoha-v2-flash.omp");
    if bundled.exists() {
        return Some(bundled);
    }
    if let Some(home) = std::env::var_os("HOME") {
        let models_dir = PathBuf::from(home).join(".local/share/otoha/models");
        if let Ok(rd) = fs::read_dir(&models_dir) {
            let mut candidates: Vec<PathBuf> = rd
                .flatten()
                .map(|ent| ent.path())
                .filter(|p| {
                    p.is_dir()
                        && fs::read_to_string(p.join("COMPLETE"))
                            .is_ok_and(|c| c.contains("spec=omp/2.0"))
                })
                .collect();
            // 优先选轻量 flash 模型，避免 debug 构建下 100M 模型触发交互超时预算
            candidates.sort_by_key(|p| {
                let name = p
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                (!name.contains("flash"), name)
            });
            if let Some(p) = candidates.into_iter().next() {
                return Some(p);
            }
        }
    }
    None
}

fn run_jsonl_cmd(args: &[&str], input_lines: &[Value], sandbox_dir: &Path) -> Vec<Value> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_otoha-runtime"))
        .args(args)
        .env("OTOHA_CONFIG_PATH", sandbox_dir.join("config.json"))
        .env("OTOHA_STATS_PATH", sandbox_dir.join("stats.sqlite3"))
        .env("OTOHA_LEARNING_DB_PATH", sandbox_dir.join("user_learning.db"))
        .env("OTOHA_USER_PHRASES_PATH", sandbox_dir.join("user_phrases.json"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("启动 otoha-runtime 失败");

    {
        let mut stdin = child.stdin.take().unwrap();
        for row in input_lines {
            writeln!(stdin, "{row}").unwrap();
        }
    }
    let out = child.wait_with_output().expect("等待 otoha-runtime 退出失败");
    assert!(
        out.status.success(),
        "命令 {:?} 失败：stderr={}",
        args,
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str::<Value>(l).expect("输出应为合法 JSON 行"))
        .collect()
}

#[test]
fn infer_and_compose_eval_protocols_and_sandbox_isolation() {
    let Some(model) = find_test_model() else {
        return;
    };
    let model_str = model.to_str().unwrap();

    let sandbox = std::env::temp_dir().join(format!(
        "otoha-compose-eval-sandbox-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&sandbox);
    fs::create_dir_all(&sandbox).unwrap();

    // 1. 纯模型口 `infer` 必须带 eval_protocol = model_only_v1
    let infer_rows = run_jsonl_cmd(
        &["infer", model_str],
        &[json!({"pinyin": ["wo", "ai", "xie", "dai", "ma"]})],
        &sandbox,
    );
    assert_eq!(infer_rows.len(), 1);
    assert_eq!(infer_rows[0]["eval_protocol"], "model_only_v1");
    assert!(!infer_rows[0]["hypotheses"].as_array().unwrap().is_empty());

    // 2. 真实端到端回放口 `compose-eval`（default 档：全拼、小鹤双拼、奇数尾键、模糊音诚实上报、逐键流）
    let compose_inputs = vec![
        json!({"id": "qp-1", "raw": "woaixiedaima", "scheme": "full_pinyin"}),
        json!({"id": "dp-1", "raw": "woaixpddma", "scheme": "flypy"}),
        json!({"id": "dp-partial", "raw": "veuiy", "scheme": "flypy"}),
        json!({"id": "fuzzy-1", "raw": "beijin", "scheme": "full_pinyin", "fuzzy_mask": 32}),
        json!({
            "id": "stream-1",
            "scheme": "full_pinyin",
            "keystrokes": ["wo", "woa", "woai", "woaix", "woaixie", "woaixiedaima"]
        }),
    ];
    let default_rows = run_jsonl_cmd(
        &["compose-eval", model_str, "--profile", "default", "--no-cache"],
        &compose_inputs,
        &sandbox,
    );
    assert_eq!(default_rows.len(), compose_inputs.len());
    for row in &default_rows {
        assert_eq!(row["eval_protocol"], "runtime_e2e_v1");
        assert_eq!(row["runtime_profile"], "default");
    }
    assert_eq!(default_rows[0]["candidates"][0]["text"], "我爱写代码");
    assert!(default_rows[0]["neural_top1"].as_str().is_some());
    assert_eq!(default_rows[1]["candidates"][0]["text"], "我爱写代码");
    assert_eq!(default_rows[2]["is_partial"], true);
    assert_eq!(default_rows[3]["fuzzy_applied"], false);
    assert_eq!(default_rows[4]["steps"].as_array().unwrap().len(), 6);
    assert_eq!(default_rows[4]["candidates"][0]["text"], "我爱写代码");
    assert!(default_rows[4]["flicker_count"].as_u64().is_some());

    // 3. `neural-clean` 档验证
    let clean_rows = run_jsonl_cmd(
        &["compose-eval", model_str, "--profile", "neural-clean"],
        &[json!({"id": "nc-1", "raw": "woaixiedaima", "scheme": "full_pinyin"})],
        &sandbox,
    );
    assert_eq!(clean_rows.len(), 1);
    assert_eq!(clean_rows[0]["eval_protocol"], "runtime_e2e_v1");
    assert_eq!(clean_rows[0]["runtime_profile"], "neural_clean");
    assert_eq!(clean_rows[0]["candidates"][0]["text"], "我爱写代码");

    // 4. 沙箱硬约束：compose-eval 绝不得在磁盘写入配置、统计或自学习数据库
    assert!(!sandbox.join("config.json").exists());
    assert!(!sandbox.join("stats.sqlite3").exists());
    assert!(!sandbox.join("user_learning.db").exists());
    let _ = fs::remove_dir_all(&sandbox);
}
