//! `otoha-runtime infer`：标准输入/输出 JSONL 离线推理模式（支持 `--sae-patch`、`--threads` 共享只读权重并发与 `--compact` 精简输出）。
//!
//! 许可证：GPL-3.0-or-later

use crate::{
    inference::{Model, SaePatchSet, merge_multi_path_hypotheses_with_penalty},
    lexicon::Lexicon,
    omp_archive::StagedModelDir,
    pinyin::{DagBuildTier, PinyinEngine, builtin_double_pinyin_defs},
};
use anyhow::Result;
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufWriter, Write},
    path::Path,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicUsize, Ordering},
    },
    time::Instant,
};

struct SharedDoublePinyin {
    staged_dir: std::path::PathBuf,
    inner: OnceLock<Arc<(Lexicon, PinyinEngine)>>,
    init_lock: Mutex<()>,
}

impl SharedDoublePinyin {
    fn new(staged_dir: &Path) -> Self {
        Self {
            staged_dir: staged_dir.to_path_buf(),
            inner: OnceLock::new(),
            init_lock: Mutex::new(()),
        }
    }

    fn get_or_init(&self) -> Result<Arc<(Lexicon, PinyinEngine)>> {
        if let Some(existing) = self.inner.get() {
            return Ok(Arc::clone(existing));
        }
        let _guard = self.init_lock.lock().unwrap();
        if let Some(existing) = self.inner.get() {
            return Ok(Arc::clone(existing));
        }
        let lex = Lexicon::open(&self.staged_dir.join("lexicon.olex"))?;
        let pe = PinyinEngine::build(&lex, builtin_double_pinyin_defs().remove(0));
        let arc = Arc::new((lex, pe));
        let _ = self.inner.set(Arc::clone(&arc));
        Ok(arc)
    }
}

fn process_one_line(
    raw_line: &str,
    model: &mut Model,
    dp_shared: &SharedDoublePinyin,
    compact: bool,
) -> Result<String> {
    let v: Value = serde_json::from_str(raw_line)?;
    let prefix: Option<String> = v
        .get("prefix")
        .and_then(|p| p.as_str())
        .map(ToOwned::to_owned);
    let context: Option<String> = v
        .get("context")
        .and_then(|c| c.as_str())
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    let session_id: u64 = v.get("session").and_then(|s| s.as_u64()).unwrap_or(0);
    let reset_ctx: bool = v
        .get("reset_context")
        .and_then(|b| b.as_bool())
        .unwrap_or(false);
    if reset_ctx {
        model.clear_context_session(session_id);
    }
    if let Some(gap) = v.get("beam_prune_gap").and_then(|g| g.as_f64()) {
        model.set_beam_prune_gap(gap as f32);
    }
    if let Some(bw) = v.get("beam_width").and_then(|w| w.as_u64()) {
        model.set_beam_width(bw as usize);
    }

    // 若未传 `pinyin` 而传入 `raw`，走 V2.1 原生 DAG 离线推理协议（model_only_dag_v1，支持全拼与双拼）
    if v.get("pinyin").is_none()
        && let Some(raw_str) = v.get("raw").and_then(|r| r.as_str())
    {
        let scheme = v
            .get("scheme")
            .and_then(|s| s.as_str())
            .unwrap_or("full_pinyin");
        let fuzzy_mask = v.get("fuzzy_mask").and_then(|m| m.as_u64()).unwrap_or(0) as u16;
        let allow_typo = v
            .get("allow_typo_1edit")
            .and_then(|b| b.as_bool())
            .unwrap_or(false);
        let start = Instant::now();
        let res = if scheme != "full_pinyin" {
            let dp = dp_shared.get_or_init()?;
            let (lex, pe) = dp.as_ref();
            let user_bitmap = fuzzy_mask & 0x07FF;
            let dag_opt = model.v21_phonetic().and_then(|phonetic| {
                let slots = pe.double_pinyin_slots(scheme, raw_str, lex)?;
                phonetic.build_double_pinyin_dag(raw_str, &slots)
            });
            match dag_opt {
                Some(dag) => model.predict_dag_with_context(
                    session_id,
                    context.as_deref(),
                    &dag,
                    user_bitmap,
                    None,
                    prefix.as_deref(),
                    || false,
                ),
                None => Ok(crate::inference::DagPredictOutput {
                    hypotheses: Vec::new(),
                    segments_by_hyp: Vec::new(),
                    dag_tier: DagBuildTier::None,
                    dag_nodes: 0,
                    beam_steps_total: 0,
                    beam_steps_pruned: 0,
                }),
            }
        } else {
            let user_bitmap = (fuzzy_mask & 0x07FF) | if allow_typo { 1u16 << 11 } else { 0 };
            model.predict_dag_raw(
                session_id,
                context.as_deref(),
                raw_str,
                user_bitmap,
                None,
                prefix.as_deref(),
                || false,
            )
        };
        let output = match res {
            Ok(out) => {
                let hyps_json: Vec<Value> = if compact {
                    out.hypotheses
                        .iter()
                        .map(|h| json!({"text": h.text, "score": h.score}))
                        .collect()
                } else {
                    out.hypotheses
                        .iter()
                        .zip(out.segments_by_hyp.iter())
                        .map(|(h, segs)| {
                            json!({
                                "text": h.text,
                                "score": h.score,
                                "segments": segs,
                            })
                        })
                        .collect()
                };
                if compact {
                    json!({
                        "dag_tier": out.dag_tier.as_str(),
                        "hypotheses": hyps_json,
                    })
                } else {
                    json!({
                        "eval_protocol": "model_only_dag_v1",
                        "scheme": scheme,
                        "dag_tier": out.dag_tier.as_str(),
                        "dag_nodes": out.dag_nodes,
                        "hypotheses": hyps_json,
                        "elapsed_ms": start.elapsed().as_secs_f64() * 1000.0,
                    })
                }
            }
            Err(e) => {
                json!({"eval_protocol": "model_only_dag_v1", "scheme": scheme, "error": e.to_string()})
            }
        };
        return Ok(output.to_string());
    }

    let py: Vec<String> = serde_json::from_value(v["pinyin"].clone())?;
    let alternatives: Vec<Vec<String>> = v
        .get("alternatives")
        .and_then(|a| serde_json::from_value(a.clone()).ok())
        .unwrap_or_default();
    let start = Instant::now();
    let output = if alternatives.is_empty() {
        match model.predict_with_context(
            session_id,
            context.as_deref(),
            &py,
            prefix.as_deref(),
            None,
            || false,
        ) {
            Ok(out) => {
                json!({
                    "eval_protocol": "model_only_v1",
                    "hypotheses": out.hypotheses,
                    "elapsed_ms": start.elapsed().as_secs_f64() * 1000.0,
                })
            }
            Err(e) => json!({"eval_protocol": "model_only_v1", "error": e.to_string()}),
        }
    } else {
        match model.predict_with_context(
            session_id,
            context.as_deref(),
            &py,
            prefix.as_deref(),
            None,
            || false,
        ) {
            Ok(primary_out) => {
                let primary = primary_out.hypotheses;
                let primary_len = py.len();
                let primary_score = primary.first().map(|h| h.score).unwrap_or(-100.0);
                let mp_threshold = model.recommended_multipath_threshold();
                let extra_penalty = model.recommended_extra_syllable_penalty();
                let mut paths = vec![(0usize, primary_len, primary)];
                for (i, alt) in alternatives.iter().enumerate() {
                    if alt.len() > primary_len && primary_score >= mp_threshold {
                        continue;
                    }
                    if let Ok(ah) = model.predict_with_context(
                        session_id,
                        context.as_deref(),
                        alt,
                        prefix.as_deref(),
                        None,
                        || false,
                    ) {
                        paths.push((i + 1, alt.len(), ah.hypotheses));
                    }
                }
                let merged = if paths.len() == 1 {
                    paths.pop().unwrap().2
                } else {
                    merge_multi_path_hypotheses_with_penalty(
                        paths,
                        model.beam_width() + alternatives.len(),
                        extra_penalty,
                    )
                };
                json!({
                    "eval_protocol": "model_only_v1",
                    "hypotheses": merged,
                    "elapsed_ms": start.elapsed().as_secs_f64() * 1000.0,
                })
            }
            Err(e) => json!({"eval_protocol": "model_only_v1", "error": e.to_string()}),
        }
    };
    Ok(output.to_string())
}

pub(super) fn run(
    model_arg: &Path,
    sae_patch_path: Option<&Path>,
    threads: usize,
    compact: bool,
) -> Result<()> {
    let staged = StagedModelDir::open_for_check(model_arg)?;
    let mut base_model = Model::load(staged.path())?;
    if let Some(patch_file) = sae_patch_path {
        let patch = SaePatchSet::load_for_manifest(patch_file, &base_model.manifest)?;
        base_model.set_sae_patch(Some(Arc::new(patch)));
    }
    let dp_shared = SharedDoublePinyin::new(staged.path());

    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut writer = BufWriter::with_capacity(1 << 20, stdout.lock());

    if threads <= 1 {
        for line in stdin.lock().lines() {
            let raw_line = line?;
            if raw_line.trim().is_empty() {
                continue;
            }
            let out = process_one_line(&raw_line, &mut base_model, &dp_shared, compact)?;
            writeln!(writer, "{out}")?;
        }
        writer.flush()?;
        return Ok(());
    }

    // 多线程共享只读权重模式：派生 N 个独立工作副本（零权重复制），分批并发并严格保序输出
    let mut workers: Vec<Model> = Vec::with_capacity(threads);
    for _ in 1..threads {
        workers.push(base_model.fork_shared_worker()?);
    }
    workers.push(base_model);

    const BATCH_LINES: usize = 2048;
    let mut lines_iter = stdin.lock().lines();
    let mut batch: Vec<String> = Vec::with_capacity(BATCH_LINES);

    loop {
        batch.clear();
        while batch.len() < BATCH_LINES {
            match lines_iter.next() {
                Some(Ok(ln)) => {
                    if !ln.trim().is_empty() {
                        batch.push(ln);
                    }
                }
                Some(Err(e)) => return Err(e.into()),
                None => break,
            }
        }
        if batch.is_empty() {
            break;
        }

        let n = batch.len();
        let next_idx = AtomicUsize::new(0);
        let outputs: Vec<Mutex<Option<Result<String>>>> =
            (0..n).map(|_| Mutex::new(None)).collect();

        let batch_ref = &batch;
        let next_ref = &next_idx;
        let out_ref = &outputs;
        let dp_ref = &dp_shared;

        std::thread::scope(|scope| {
            for worker in &mut workers {
                scope.spawn(move || {
                    loop {
                        let i = next_ref.fetch_add(1, Ordering::Relaxed);
                        if i >= n {
                            break;
                        }
                        let res = process_one_line(&batch_ref[i], worker, dp_ref, compact);
                        *out_ref[i].lock().unwrap() = Some(res);
                    }
                });
            }
        });

        for slot in outputs {
            let line_out = slot
                .into_inner()
                .unwrap()
                .expect("并发推理输出槽缺失")?;
            writeln!(writer, "{line_out}")?;
        }
        writer.flush()?;
    }

    Ok(())
}
