//! 守护进程客户端连接主循环与 IPC 消息分发入口。
//!
//! 许可证：GPL-3.0-or-later

mod admin;
mod session;
mod updater_rpc;

use crate::{
    daemon::state::{ReplySink, RuntimeState, SessionPrivacy, cancel_client_job, reply_writer},
    ipc::wake_server_endpoint,
    protocol::Message,
};
use serde_json::json;
use std::{
    collections::HashMap,
    io::{BufRead, BufReader, Read, Write},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};
use zeroize::Zeroize;

/// 处理单个已建立的本地 IPC 客户端会话，直至连接关闭或收到 `shutdown`。
pub fn handle_client<R: Read, W: Write + Send + 'static>(
    reader: R,
    writer: Arc<Mutex<W>>,
    shared: Arc<RuntimeState>,
    sync_predict_reply: bool,
) {
    let sink: Arc<dyn ReplySink> = writer.clone();
    let mut reader = BufReader::new(reader);
    let mut sessions: HashMap<u64, SessionPrivacy> = HashMap::new();
    let client_alive = Arc::new(AtomicBool::new(true));
    let mut last_job_cancel: Option<Arc<AtomicBool>> = None;

    // 单行请求上限设为 4 MiB，既可承载大批量用户自定义短语导入，又防止恶意长帧耗尽内存。
    const MAX_REQUEST_LINE_BYTES: usize = 4 * 1024 * 1024;
    loop {
        let mut bytes = Vec::new();
        match reader
            .by_ref()
            .take((MAX_REQUEST_LINE_BYTES + 1) as u64)
            .read_until(b'\n', &mut bytes)
        {
            Ok(0) | Err(_) => break,
            _ => {}
        }
        if bytes.len() > MAX_REQUEST_LINE_BYTES || bytes.last() != Some(&b'\n') {
            bytes.zeroize();
            break;
        }
        let message = match serde_json::from_slice::<Message>(&bytes) {
            Ok(m) => {
                bytes.zeroize();
                m
            }
            Err(err) => {
                let is_oneway_event = serde_json::from_slice::<serde_json::Value>(&bytes)
                    .ok()
                    .and_then(|v| v.get("type").and_then(|t| t.as_str()).map(str::to_owned))
                    .is_some_and(|ty| {
                        matches!(
                            ty.as_str(),
                            "context_warmup"
                                | "session_clear"
                                | "cancel"
                                | "commit_stats"
                                | "commit_learn"
                                | "key_telemetry"
                                | "trace_commit"
                                | "app_mode_event"
                                | "app_mode_manual"
                                | "privacy"
                        )
                    });
                bytes.zeroize();
                if !is_oneway_event {
                    reply_writer(
                        &writer,
                        &json!({
                            "type": "error",
                            "ok": false,
                            "code": "INVALID_ARGUMENT",
                            "error": format!("无效的 IPC 请求：{err}"),
                        }),
                    );
                }
                continue;
            }
        };

        match message {
            Message::Predict { request } => session::handle_predict(
                request,
                &shared,
                &writer,
                &sink,
                &mut sessions,
                &client_alive,
                &mut last_job_cancel,
                sync_predict_reply,
            ),
            Message::Compose { request } => session::handle_compose(
                request,
                &shared,
                &writer,
                &sink,
                &mut sessions,
                &client_alive,
                &mut last_job_cancel,
                sync_predict_reply,
            ),
            Message::ContextWarmup {
                session,
                app,
                context_before_cursor,
            } => session::handle_context_warmup(
                session,
                app,
                context_before_cursor,
                &shared,
                &sessions,
            ),
            Message::SessionClear { session } => {
                shared.clear_session_compose(session);
                shared.clear_context_session(session);
                shared.learning_store.clear_session_context(session);
                shared.trace_recorder.clear_session(session);
            }
            Message::Cancel { session } => {
                sessions.entry(session).or_default();
                cancel_client_job(&shared, &mut last_job_cancel);
            }
            Message::CommitStats { event } => {
                session::handle_commit_stats(event, &shared, &sessions);
            }
            Message::CommitLearn { event } => {
                session::handle_commit_learn(event, &shared, &sessions);
            }
            Message::KeyTelemetry { event } => {
                session::handle_key_telemetry(event, &shared, &sessions);
            }
            Message::TraceCommit { event } => {
                session::handle_trace_commit(event, &shared, &sessions);
            }
            Message::AppModeEvent { app, mode, strong } => {
                let (_, cfg) = shared.config_store.snapshot();
                if cfg.auto_app_mode_active() && !app.trim().is_empty() && !cfg.is_excluded(&app) {
                    let is_en = mode.eq_ignore_ascii_case("en");
                    let is_zh = mode.eq_ignore_ascii_case("zh");
                    if is_en || is_zh {
                        shared
                            .learning_store
                            .record_app_mode_event(&app, is_en, strong);
                    }
                }
            }
            Message::AppModeManual { app, mode } => {
                let (_, cfg) = shared.config_store.snapshot();
                let is_en = mode.eq_ignore_ascii_case("en");
                let is_zh = mode.eq_ignore_ascii_case("zh");
                if is_en || is_zh {
                    shared
                        .learning_store
                        .record_manual_app_mode(&app, is_en, &cfg);
                }
            }
            Message::Privacy {
                session,
                sensitive,
                excluded,
                allow_compose,
            } => {
                session::handle_privacy(
                    session,
                    sensitive,
                    excluded,
                    allow_compose,
                    &shared,
                    &mut sessions,
                    &mut last_job_cancel,
                );
            }
            Message::Shutdown => {
                shared.shutdown_flag.store(true, Ordering::SeqCst);
                shared.stats_store.shutdown_flush();
                shared.learning_store.shutdown_flush();
                shared.trace_recorder.shutdown_flush();
                shared.clear_all_caches();
                shared.queue.1.notify_all();
                reply_writer(&writer, &json!({ "type": "shutdown", "ok": true }));
                wake_server_endpoint(shared.endpoint.clone());
                break;
            }
            other => admin::handle_admin_message(other, &shared, &writer),
        }
    }

    client_alive.store(false, Ordering::Relaxed);
    cancel_client_job(&shared, &mut last_job_cancel);
    for sid in sessions.keys() {
        shared.clear_session_compose(*sid);
        shared.clear_context_session(*sid);
        shared.learning_store.clear_session_context(*sid);
        shared.trace_recorder.clear_session(*sid);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::daemon::state::tests::make_test_runtime_state;
    use std::io::Cursor;

    #[test]
    fn malformed_rpc_replies_invalid_argument_while_oneway_stays_silent() {
        let (state, dir) = make_test_runtime_state("router-malformed");
        let shared = Arc::new(state);
        let input = concat!(
            "{not valid json}\n",
            "{\"type\":\"update_config\",\"patch\":{\"beam_width\":\"bad\"}}\n",
            "{\"type\":\"commit_stats\",\"event\":{\"chars\":\"bad\"}}\n",
            "{\"type\":\"status\"}\n",
        );
        let reader = Cursor::new(input.as_bytes());
        let writer = Arc::new(Mutex::new(Vec::<u8>::new()));

        handle_client(reader, writer.clone(), shared.clone(), true);

        let raw_out = String::from_utf8(writer.lock().unwrap().clone()).unwrap();
        let lines: Vec<serde_json::Value> = raw_out
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(lines.len(), 3, "应返回 2 条错误响应 + 1 条 status，忽略 1 条单向事件：{lines:?}");
        assert_eq!(lines[0]["ok"], false);
        assert_eq!(lines[0]["code"], "INVALID_ARGUMENT");
        assert_eq!(lines[1]["ok"], false);
        assert_eq!(lines[1]["code"], "INVALID_ARGUMENT");
        assert_eq!(lines[2]["type"], "status");

        shared.learning_store.shutdown_flush();
        shared.trace_recorder.shutdown_flush();
        let _ = std::fs::remove_dir_all(&dir);
    }

    const TEST_TRACE_PUBLIC_KEY: &str = "\
-----BEGIN PGP PUBLIC KEY BLOCK-----

mDMEazDXJxYJKwYBBAHaRw8BAQdARO4O/uPSR3X+A1VxF/FTD/TiNjnnKRMxGOf3
3pYTRAK0NU90b2hhIFNlbnNpdGl2ZSBUZXN0IDxzZW5zaXRpdmUtdGVzdEBleGFt
cGxlLmludmFsaWQ+iJAEExYKADgWIQSMhw3aktkKpeD7ycleY3I9SPUFYgUCazDX
JwIbAQULCQgHAgYVCgkICwIEFgIDAQIeAQIXgAAKCRBeY3I9SPUFYhcdAQDxtizJ
eyb+jaoldrhgkat+NRmcFYMhZGAiM20/Ltq+HQEAuqbzveJDNzBN8PK/2hnIKF+l
LApXY2a+H272/d6c5wG4OARrMNcnEgorBgEEAZdVAQUBAQdAmXwbN5aNRplTnc1c
MpaYj1KOWivAOVyADK+YJfaxOyIDAQgHiHgEGBYKACAWIQSMhw3aktkKpeD7ycle
Y3I9SPUFYgUCazDXJwIbDAAKCRBeY3I9SPUFYk1EAP41AmJgBAahHfzfQg2Yk4a1
niy+uATDw/RvIs45b29EOQD/ZhF0HZlU+Wdl4QABPR8jzugZNlURggZC7LZKQivo
hgc=
=AOrb
-----END PGP PUBLIC KEY BLOCK-----
";

    fn write_synthetic_omp_pack(dir: &std::path::Path) {
        use sha2::{Digest, Sha256};

        std::fs::create_dir_all(dir).unwrap();
        // 构造最小合规 OLEX v1（音节 yin/yu，单字 银:1000 > 音:500, 鱼:1000 > 羽:500）
        const HEADER_SIZE: usize = 64;
        const DIR_ENTRY_SIZE: usize = 24;
        let mut pool = Vec::<u8>::new();
        let mut add_str = |s: &str| -> (u32, u16) {
            let off = pool.len() as u32;
            pool.extend_from_slice(s.as_bytes());
            (off, s.len() as u16)
        };
        let s_yin = add_str("yin");
        let s_yu = add_str("yu");
        let c_yin1 = add_str("银");
        let c_yin2 = add_str("音");
        let c_yu1 = add_str("鱼");
        let c_yu2 = add_str("羽");
        let mut sec1 = vec![0u8; 8];
        for (off, len) in [s_yin, s_yu] {
            sec1.extend_from_slice(&off.to_le_bytes());
            sec1.extend_from_slice(&(len as u32).to_le_bytes());
        }
        let mut sec2 = vec![0u8; 8];
        for (start, count) in [(0u32, 2u32), (2, 2)] {
            sec2.extend_from_slice(&start.to_le_bytes());
            sec2.extend_from_slice(&count.to_le_bytes());
        }
        let mut sec3 = Vec::new();
        for ((off, len), weight) in [(c_yin1, 1000u32), (c_yin2, 500), (c_yu1, 1000), (c_yu2, 500)] {
            sec3.extend_from_slice(&off.to_le_bytes());
            sec3.extend_from_slice(&len.to_le_bytes());
            sec3.extend_from_slice(&0u16.to_le_bytes());
            sec3.extend_from_slice(&weight.to_le_bytes());
        }
        let mut body = vec![0u8; 4 * DIR_ENTRY_SIZE];
        let mut push_sec = |data: &[u8]| -> (u64, u64) {
            let off = (HEADER_SIZE + body.len()) as u64;
            body.extend_from_slice(data);
            (off, data.len() as u64)
        };
        let (s1_off, s1_len) = push_sec(&sec1);
        let (s2_off, s2_len) = push_sec(&sec2);
        let (s3_off, s3_len) = push_sec(&sec3);
        let (pool_off, pool_len) = push_sec(&pool);
        for (i, (k, off, len, cnt)) in [
            (1u32, s1_off, s1_len, 3u32),
            (2, s2_off, s2_len, 3),
            (3, s3_off, s3_len, 4),
            (7, pool_off, pool_len, pool.len() as u32),
        ]
        .into_iter()
        .enumerate()
        {
            let b = i * DIR_ENTRY_SIZE;
            body[b..b + 4].copy_from_slice(&k.to_le_bytes());
            body[b + 4..b + 12].copy_from_slice(&off.to_le_bytes());
            body[b + 12..b + 20].copy_from_slice(&len.to_le_bytes());
            body[b + 20..b + 24].copy_from_slice(&cnt.to_le_bytes());
        }
        let digest = Sha256::digest(&body);
        let mut olex_bytes = Vec::with_capacity(HEADER_SIZE + body.len());
        olex_bytes.extend_from_slice(b"OLEX");
        olex_bytes.extend_from_slice(&1u32.to_le_bytes());
        olex_bytes.extend_from_slice(&0u32.to_le_bytes());
        olex_bytes.extend_from_slice(&2u32.to_le_bytes());
        olex_bytes.extend_from_slice(&4u32.to_le_bytes());
        olex_bytes.extend_from_slice(&[0u8; 12]);
        olex_bytes.extend_from_slice(digest.as_slice());
        olex_bytes.extend_from_slice(&body);
        std::fs::write(dir.join("lexicon.olex"), &olex_bytes).unwrap();
        let lex_sha = format!("{:x}", Sha256::digest(&olex_bytes));

        let hidden = 4usize;
        let heads = 2usize;
        let hd = hidden / heads;
        let ffn = 4usize;
        let vocab = 16usize;
        let syllables = 4usize;
        let mut tensors: Vec<(String, Vec<usize>, Vec<f32>)> = Vec::new();
        let mut add = |name: &str, shape: &[usize], vals: Vec<f32>| {
            tensors.push((name.to_owned(), shape.to_vec(), vals));
        };
        let zeros = |n: usize| vec![0.0f32; n];
        let ones = |n: usize| vec![1.0f32; n];
        add("enc.embed.weight", &[syllables, hidden], zeros(syllables * hidden));
        add("enc.source_in.weight", &[hidden, hidden], zeros(hidden * hidden));
        add("enc.final_norm.weight", &[hidden], ones(hidden));
        add("enc.final_norm.bias", &[hidden], zeros(hidden));
        add("enc.layers.0.norm1.weight", &[hidden], ones(hidden));
        add("enc.layers.0.norm1.bias", &[hidden], zeros(hidden));
        add("enc.layers.0.attn.qkv.weight", &[hidden, 3 * hidden], zeros(hidden * 3 * hidden));
        add("enc.layers.0.attn.out.weight", &[hidden, hidden], zeros(hidden * hidden));
        add("enc.layers.0.norm2.weight", &[hidden], ones(hidden));
        add("enc.layers.0.norm2.bias", &[hidden], zeros(hidden));
        add("enc.layers.0.ffn.gate_up.weight", &[hidden, 2 * ffn], zeros(hidden * 2 * ffn));
        add("enc.layers.0.ffn.down.weight", &[ffn, hidden], zeros(ffn * hidden));
        add("enc.ctx_inj.0.norm_q.weight", &[hidden], ones(hidden));
        add("enc.ctx_inj.0.norm_q.bias", &[hidden], zeros(hidden));
        add("enc.ctx_inj.0.q_proj.weight", &[hidden, hidden], zeros(hidden * hidden));
        add("enc.ctx_inj.0.out_proj.weight", &[hidden, hidden], zeros(hidden * hidden));
        add("enc.cross_kv.0.weight", &[hidden, 2 * hidden], zeros(hidden * 2 * hidden));
        add("dec.final_norm.weight", &[hidden], ones(hidden));
        add("dec.final_norm.bias", &[hidden], zeros(hidden));
        add("dec.layers.0.norm1.weight", &[hidden], ones(hidden));
        add("dec.layers.0.norm1.bias", &[hidden], zeros(hidden));
        add("dec.layers.0.self_attn.qkv.weight", &[hidden, 3 * hidden], zeros(hidden * 3 * hidden));
        add("dec.layers.0.self_attn.out.weight", &[hidden, hidden], zeros(hidden * hidden));
        add("dec.layers.0.norm_ca.weight", &[hidden], ones(hidden));
        add("dec.layers.0.norm_ca.bias", &[hidden], zeros(hidden));
        add("dec.layers.0.cross_attn.q.weight", &[hidden, hidden], zeros(hidden * hidden));
        add("dec.layers.0.cross_attn.out.weight", &[hidden, hidden], zeros(hidden * hidden));
        add("dec.layers.0.norm2.weight", &[hidden], ones(hidden));
        add("dec.layers.0.norm2.bias", &[hidden], zeros(hidden));
        add("dec.layers.0.ffn.gate_up.weight", &[hidden, 2 * ffn], zeros(hidden * 2 * ffn));
        add("dec.layers.0.ffn.down.weight", &[ffn, hidden], zeros(ffn * hidden));
        add("ctx_cenc.extra_embed", &[2, hidden], zeros(2 * hidden));
        add("ctx_cenc.layers.0.norm1.weight", &[hidden], ones(hidden));
        add("ctx_cenc.layers.0.norm1.bias", &[hidden], zeros(hidden));
        add("ctx_cenc.layers.0.attn.qkv.weight", &[hidden, 3 * hidden], zeros(hidden * 3 * hidden));
        add("ctx_cenc.layers.0.attn.gate.weight", &[hidden, hidden], zeros(hidden * hidden));
        add("ctx_cenc.layers.0.attn.out.weight", &[hidden, hidden], zeros(hidden * hidden));
        add("ctx_cenc.layers.0.norm2.weight", &[hidden], ones(hidden));
        add("ctx_cenc.layers.0.norm2.bias", &[hidden], zeros(hidden));
        add("ctx_cenc.layers.0.ffn.gate_up.weight", &[hidden, 2 * ffn], zeros(hidden * 2 * ffn));
        add("ctx_cenc.layers.0.ffn.down.weight", &[ffn, hidden], zeros(ffn * hidden));
        add("ctx_cenc.final_norm.weight", &[hidden], ones(hidden));
        add("ctx_cenc.final_norm.bias", &[hidden], zeros(hidden));
        add("ctx_cenc.enc_kv_projs.0.weight", &[hidden, 2 * hidden], zeros(hidden * 2 * hidden));
        add("ctx_cenc.null_k", &[1, heads, hd], zeros(heads * hd));
        add("lm_head.weight", &[vocab, hidden], zeros(vocab * hidden));
        // 模型轻度偏向「银」(1.2) > 「音」(1.0) 且「鱼」(1.2) > 「羽」(1.0)，
        // 无学习时默认神经输出「银鱼」，开启已毕业学习词「音羽」后浅层融合可稳定提升至首位。
        let mut lm_bias = zeros(vocab);
        lm_bias[4] = 1.2;
        lm_bias[5] = 1.0;
        lm_bias[6] = 1.2;
        lm_bias[7] = 1.0;
        add("lm_head.bias", &[vocab], lm_bias);

        let mut header = serde_json::Map::new();
        let mut data = Vec::<u8>::new();
        for (name, shape, vals) in &tensors {
            let start = data.len();
            for &v in vals {
                data.extend_from_slice(&v.to_le_bytes());
            }
            let end = data.len();
            header.insert(
                name.clone(),
                json!({ "dtype": "F32", "shape": shape, "data_offsets": [start, end] }),
            );
        }
        let header_bytes = serde_json::to_vec(&serde_json::Value::Object(header)).unwrap();
        let mut st_bytes = Vec::with_capacity(8 + header_bytes.len() + data.len());
        st_bytes.extend_from_slice(&(header_bytes.len() as u64).to_le_bytes());
        st_bytes.extend_from_slice(&header_bytes);
        st_bytes.extend_from_slice(&data);
        std::fs::write(dir.join("weights.safetensors"), &st_bytes).unwrap();
        let st_sha = format!("{:x}", Sha256::digest(&st_bytes));

        let mut tokens = vec![
            "[PAD]".to_owned(),
            "[BOS]".to_owned(),
            "[EOS]".to_owned(),
            "[UNK]".to_owned(),
            "银".to_owned(),
            "音".to_owned(),
            "鱼".to_owned(),
            "羽".to_owned(),
        ];
        while tokens.len() < vocab {
            tokens.push(format!("字{}", tokens.len()));
        }
        let manifest = json!({
            "spec_version": "2.0",
            "package_kind": "model",
            "min_runtime_version": "0.4.2-rc.1",
            "required_capabilities": ["omp_v2_safetensors", "context_v2", "olex_v1"],
            "syllable_scheme": "otoha_pinyin_v1",
            "metadata": {
                "model_id": "otoha-v2-sensitive-zdr-test",
                "display_name": "V2 Sensitive ZDR Test",
                "license": "Apache-2.0"
            },
            "checkpoint_sha256": "0".repeat(64),
            "components": {
                "neural_license": "Apache-2.0",
                "weights": {
                    "path": "weights.safetensors",
                    "sha256": st_sha,
                    "size_bytes": st_bytes.len(),
                    "format": "safetensors"
                }
            },
            "lexicon": {
                "path": "lexicon.olex",
                "sha256": lex_sha,
                "size_bytes": olex_bytes.len(),
                "olex_version": 1,
                "required_sections": [1, 2, 3, 7],
                "syllable_normalization": "otoha_pinyin_v1",
                "license": "GPL-3.0-or-later"
            },
            "recommended_decoding": { "beam_width": 2 },
            "arch": {
                "family": "otoha_seq2seq_v2",
                "hidden": hidden,
                "vocab_size": vocab,
                "syllable_vocab_size": syllables,
                "max_length": 16,
                "encoder": {
                    "layers": 1, "heads": heads, "ffn_dim": ffn,
                    "gated_attention": false, "value_residual": false, "engram_layer": -1
                },
                "decoder": {
                    "layers": 1, "heads": heads, "ffn_dim": ffn,
                    "gated_attention": false, "value_residual": false, "engram_layer": -1
                }
            },
            "context": {
                "ctx_layers": 1, "ctx_hidden": hidden, "ctx_heads": heads, "max_ctx_len": 16,
                "enc_ctx_layers": [0], "dec_ctx_layers": [], "cross_attn_null_kv": true,
                "base_vocab_size": vocab, "extra_tokens": ["<TURN>", "<UNK_CTX>"]
            },
            "tokens": tokens,
            "syllables": ["<pad>", "<eos>", "yin", "yu"],
            "legal": { "2": [4, 5], "3": [6, 7] }
        });
        let m_bytes = serde_json::to_vec_pretty(&manifest).unwrap();
        let m_sha = format!("{:x}", Sha256::digest(&m_bytes));
        std::fs::write(dir.join("manifest.json"), &m_bytes).unwrap();
        std::fs::write(
            dir.join("COMPLETE"),
            format!("spec=omp/2.0\nmanifest_sha256={m_sha}\n"),
        )
        .unwrap();
    }

    #[test]
    fn sensitive_compose_no_record_enforces_runtime_zdr() {
        use crate::{
            daemon::{state::unpack_loaded_pack, worker::spawn_inference_worker},
            inference::LoadedPack,
        };
        use otoha_protocol::types::TRACE_CONSENT_MANIFEST_VERSION;

        let (state, dir) = make_test_runtime_state("sensitive-compose-zdr");
        let model_dir = dir.join("synthetic-model");
        write_synthetic_omp_pack(&model_dir);
        let pack = LoadedPack::load(&model_dir).unwrap();
        let (model, active_pack) = unpack_loaded_pack(
            pack,
            "otoha-v2-sensitive-zdr-test".into(),
            &state.custom_keymap_path,
        )
        .unwrap();
        let meta = active_pack.meta.clone();
        *state.active_pack.write().unwrap() = Some(active_pack);
        state.learning_store.set_privacy_mode(false);
        let shared = Arc::new(state);
        spawn_inference_worker(Some(model), meta, shared.clone());

        let run_session = |msgs: &[serde_json::Value]| -> Vec<serde_json::Value> {
            let mut input = String::new();
            for m in msgs {
                input.push_str(&serde_json::to_string(m).unwrap());
                input.push('\n');
            }
            let reader = Cursor::new(input.into_bytes());
            let writer = Arc::new(Mutex::new(Vec::<u8>::new()));
            handle_client(reader, writer.clone(), shared.clone(), true);
            String::from_utf8(writer.lock().unwrap().clone())
                .unwrap()
                .lines()
                .map(|l| serde_json::from_str(l).unwrap())
                .collect()
        };

        // 1. 开启加密诊断采集（全局 privacy_mode=false）并在普通会话学习「音羽」至毕业态
        let setup_replies = run_session(&[
            json!({
                "type": "update_config",
                "patch": {
                    "privacy_mode": false,
                    "learning_enabled": true,
                    "stats_enabled": true,
                    "trace_capture": {
                        "enabled": true,
                        "recipient_public_key": TEST_TRACE_PUBLIC_KEY,
                        "consent_manifest_version": TRACE_CONSENT_MANIFEST_VERSION,
                        "consented_at": "2026-12-27T00:00:00Z"
                    }
                }
            }),
            json!({"type": "get_trace_status"}),
            json!({
                "type": "commit_learn",
                "event": {
                    "session": 100,
                    "pieces": [
                        {"preedit": "yin", "text": "音", "candidate_index": 1, "source": "otoha_word"},
                        {"preedit": "yu", "text": "羽", "candidate_index": 1, "source": "otoha_word"}
                    ]
                }
            }),
            json!({
                "type": "commit_learn",
                "event": {
                    "session": 100,
                    "pieces": [
                        {"preedit": "yin yu", "text": "音羽", "candidate_index": 1, "source": "otoha_lex"}
                    ]
                }
            }),
            json!({"type": "list_learned_entries", "query": "音羽"}),
            json!({"type": "reset_stats"}),
        ]);
        assert_eq!(setup_replies[0]["ok"], true, "update_config 失败: {:?}", setup_replies[0]);
        assert_eq!(setup_replies[1]["status"]["active"], true, "trace_capture 应处于激活态");
        assert_eq!(setup_replies[2]["entries"][0]["stage"], "active");
        assert_eq!(setup_replies[3]["ok"], true);
        shared.clear_all_caches();

        // 辅助读取器：按行顺序喂给 handle_client，并在指定消息处理完后（连接断开前）执行断言钩子
        struct SteppedReader<F: FnMut(usize)> {
            lines: Vec<Vec<u8>>,
            idx: usize,
            offset: usize,
            on_after_line: F,
        }
        impl<F: FnMut(usize)> Read for SteppedReader<F> {
            fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
                if self.idx > 0 && self.offset == 0 {
                    (self.on_after_line)(self.idx - 1);
                }
                if self.idx >= self.lines.len() {
                    return Ok(0);
                }
                let cur = &self.lines[self.idx];
                let n = (cur.len() - self.offset).min(buf.len());
                buf[..n].copy_from_slice(&cur[self.offset..self.offset + n]);
                self.offset += n;
                if self.offset == cur.len() {
                    self.idx += 1;
                    self.offset = 0;
                }
                Ok(n)
            }
        }

        // 2. 非密码 Sensitive 会话（allow_compose=true）：允许组词，但禁止学习/追踪/统计/前文与跨会话缓存；
        //    同时在活跃连接内验证：敏感组词不建立 pending_turn，离开敏感态时立刻清理 compose_sessions。
        let sens_msgs = [
            json!({
                "type": "privacy",
                "session": 1,
                "sensitive": true,
                "excluded": false,
                "allow_compose": true
            }),
            json!({
                "type": "context_warmup",
                "session": 1,
                "app": "chromium",
                "context_before_cursor": "隐私前文"
            }),
            json!({
                "type": "compose",
                "version": 1,
                "session": 1,
                "request": 10,
                "raw": "yinyu",
                "seg_start": 0,
                "confirmed": "",
                "full_raw": "yinyu",
                "cycle_index": 0,
                "allow_hint": false,
                "app": "chromium",
                "context_before_cursor": "银",
                "client_config_version": 0
            }),
            // 即使客户端错误补发 commit_learn / commit_stats / trace_commit，运行时也必须拦截
            json!({
                "type": "commit_learn",
                "event": {
                    "session": 1,
                    "app": "chromium",
                    "pieces": [
                        {"preedit": "yin", "text": "音", "candidate_index": 1, "source": "otoha_word"},
                        {"preedit": "yu", "text": "鱼", "candidate_index": 1, "source": "otoha_word"}
                    ]
                }
            }),
            json!({
                "type": "commit_stats",
                "event": {
                    "session": 1,
                    "chars": 2,
                    "syllables": 2,
                    "source": "otoha",
                    "candidate_index": 0,
                    "input_scheme": "full_pinyin",
                    "app": "chromium"
                }
            }),
            json!({
                "type": "trace_commit",
                "event": {
                    "session": 1,
                    "app": "chromium",
                    "input_scheme": "full_pinyin",
                    "commit_kind": "candidate",
                    "committed_text": "银鱼"
                }
            }),
            // 离开敏感态切回 Normal，验证运行时立刻清空会话组词状态
            json!({
                "type": "privacy",
                "session": 1,
                "sensitive": false,
                "excluded": false,
                "allow_compose": false
            }),
            json!({"type": "get_stats", "range": "all"}),
            json!({"type": "list_learned_entries"}),
        ];
        let sens_pending_after_compose = Arc::new(AtomicBool::new(true));
        let sens_session_cleared_on_leave = Arc::new(AtomicBool::new(false));
        let sens_replies: Vec<serde_json::Value> = {
            let lines: Vec<Vec<u8>> = sens_msgs
                .iter()
                .map(|m| format!("{}\n", serde_json::to_string(m).unwrap()).into_bytes())
                .collect();
            let sh = shared.clone();
            let p_flag = sens_pending_after_compose.clone();
            let c_flag = sens_session_cleared_on_leave.clone();
            let reader = SteppedReader {
                lines,
                idx: 0,
                offset: 0,
                on_after_line: move |line_idx| {
                    if line_idx == 2 {
                        // 等待推理线程执行完回包后的后置统计钩子（若未屏蔽则会在此窗口内落盘）
                        std::thread::sleep(std::time::Duration::from_millis(20));
                        p_flag.store(sh.trace_recorder.has_pending_turn(1), Ordering::SeqCst);
                    } else if line_idx == 6 {
                        c_flag.store(
                            !sh.compose_sessions.lock().unwrap().contains_key(&1),
                            Ordering::SeqCst,
                        );
                    }
                },
            };
            let writer = Arc::new(Mutex::new(Vec::<u8>::new()));
            handle_client(reader, writer.clone(), shared.clone(), true);
            String::from_utf8(writer.lock().unwrap().clone())
                .unwrap()
                .lines()
                .map(|l| serde_json::from_str(l).unwrap())
                .collect()
        };
        assert!(sens_replies[0]["error"].is_null(), "非密码 Sensitive 应允许组词: {:?}", sens_replies[0]);
        assert_eq!(
            sens_replies[0]["candidates"][0]["text"], "银鱼",
            "敏感态组词不得读取已毕业学习词「音羽」，应回落基线神经输出「银鱼」"
        );
        assert!(
            sens_replies[0]["candidates"]
                .as_array()
                .unwrap()
                .iter()
                .all(|c| c.get("learned_word").is_none()),
            "敏感态组词候选不得携带自学习词条标记: {:?}",
            sens_replies[0]["candidates"]
        );
        assert_eq!(
            sens_replies[0]["config"]["privacy_mode"], false,
            "回包配置必须保持真实全局 privacy_mode=false"
        );
        assert!(
            !sens_pending_after_compose.load(Ordering::SeqCst),
            "敏感态组词在活跃连接内也不得在 trace_recorder 中保留待提交回合"
        );
        assert!(
            sens_session_cleared_on_leave.load(Ordering::SeqCst),
            "离开敏感态切回 Normal 时必须立即清空该会话的 compose_sessions"
        );
        assert_eq!(
            sens_replies[1]["report"]["overview"]["predict_calls"], 0,
            "敏感态组词不得写入预测统计"
        );
        assert_eq!(
            sens_replies[1]["report"]["overview"]["commits_total"], 0,
            "敏感态提交不得写入上屏统计"
        );
        assert_eq!(
            sens_replies[2]["total"], 1,
            "敏感态不得向学习库写入新词条"
        );
        assert!(
            shared
                .cache
                .lock()
                .unwrap()
                .get(0, 0, &["yin".into(), "yu".into()], None)
                .is_none(),
            "敏感态组词不得写入跨会话 LRU 缓存"
        );

        // 3. 密码框（allow_compose 省略/false）与排除应用仍整句阻断返回 "private"
        let block_replies = run_session(&[
            json!({"type": "privacy", "session": 2, "sensitive": true, "excluded": false}),
            json!({
                "type": "compose",
                "version": 1,
                "session": 2,
                "request": 20,
                "raw": "yinyu",
                "seg_start": 0,
                "confirmed": "",
                "full_raw": "yinyu",
                "cycle_index": 0,
                "allow_hint": false,
                "client_config_version": 0
            }),
            json!({
                "type": "privacy",
                "session": 3,
                "sensitive": true,
                "excluded": true,
                "allow_compose": true
            }),
            json!({
                "type": "compose",
                "version": 1,
                "session": 3,
                "request": 21,
                "raw": "yinyu",
                "seg_start": 0,
                "confirmed": "",
                "full_raw": "yinyu",
                "cycle_index": 0,
                "allow_hint": false,
                "client_config_version": 0
            }),
        ]);
        assert_eq!(block_replies[0]["error"], "private");
        assert_eq!(block_replies[1]["error"], "private");

        // 4. 对照：普通会话（Normal）正常使用学习词「音羽」、写入预测统计、保留待提交诊断回合与跨会话 LRU 缓存
        let norm_pending = Arc::new(AtomicBool::new(false));
        let norm_msgs = [
            json!({
                "type": "compose",
                "version": 1,
                "session": 4,
                "request": 30,
                "raw": "yinyu",
                "seg_start": 0,
                "confirmed": "",
                "full_raw": "yinyu",
                "cycle_index": 0,
                "allow_hint": false,
                "app": "editor",
                "client_config_version": 0
            }),
            json!({"type": "get_stats", "range": "all"}),
            json!({"type": "forget_learned_entry", "pinyin_key": "yin yu", "word": "音羽"}),
            json!({
                "type": "compose",
                "version": 1,
                "session": 5,
                "request": 31,
                "raw": "yinyu",
                "seg_start": 0,
                "confirmed": "",
                "full_raw": "yinyu",
                "cycle_index": 0,
                "allow_hint": false,
                "app": "editor",
                "client_config_version": 0
            }),
        ];
        let norm_replies: Vec<serde_json::Value> = {
            let lines: Vec<Vec<u8>> = norm_msgs
                .iter()
                .map(|m| format!("{}\n", serde_json::to_string(m).unwrap()).into_bytes())
                .collect();
            let sh = shared.clone();
            let np = norm_pending.clone();
            let reader = SteppedReader {
                lines,
                idx: 0,
                offset: 0,
                on_after_line: move |line_idx| {
                    if line_idx == 0 {
                        std::thread::sleep(std::time::Duration::from_millis(20));
                        np.store(sh.trace_recorder.has_pending_turn(4), Ordering::SeqCst);
                    }
                },
            };
            let writer = Arc::new(Mutex::new(Vec::<u8>::new()));
            handle_client(reader, writer.clone(), shared.clone(), true);
            String::from_utf8(writer.lock().unwrap().clone())
                .unwrap()
                .lines()
                .map(|l| serde_json::from_str(l).unwrap())
                .collect()
        };
        assert!(norm_replies[0]["error"].is_null());
        assert_eq!(
            norm_replies[0]["candidates"][0]["text"], "音羽",
            "普通会话应正常命中已毕业学习词「音羽」"
        );
        assert!(
            norm_pending.load(Ordering::SeqCst),
            "普通会话在活跃连接内应记录 trace_recorder pending_turn"
        );
        assert!(
            norm_replies[1]["report"]["overview"]["predict_calls"]
                .as_u64()
                .unwrap_or(0)
                >= 1,
            "普通会话应正常记录预测统计"
        );
        assert!(norm_replies[3]["error"].is_null());
        assert!(
            shared
                .cache
                .lock()
                .unwrap()
                .get(0, 0, &["yin".into(), "yu".into()], None)
                .is_some(),
            "普通会话（无学习偏置）应正常写入跨会话 LRU 缓存"
        );

        shared.shutdown_flag.store(true, Ordering::SeqCst);
        shared.queue.1.notify_all();
        shared.learning_store.shutdown_flush();
        shared.trace_recorder.shutdown_flush();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
