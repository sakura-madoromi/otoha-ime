//! 纯 Rust SIMD 原生推理后端适配器：实现统一 `Seq2SeqBackend` 与 `ContextEncoderBackend`。
//!
//! 仅支持 OMP v2.0 单文件 SafeTensors 原生权重与可选稀疏 JumpReLU SAE 特征补丁。
//!
//! 许可证：GPL-3.0-or-later

mod engine;
mod ops;
mod pool;
pub mod sae_patch;
mod safetensors;
mod w4a8;
mod weights;

use super::{
    ContextEncoderBackend, DagSeq2SeqBackend, LoadedBackends, LoadedV2Assets, ModelBackend,
    Seq2SeqBackend, read_verified_bytes,
};
use crate::{
    engine::{neural::scratch::LmHead, pinyin::v21_dag::DagGraph},
    package::manifest::OmpManifest,
};
use anyhow::{Context, Result, ensure};
use engine::{
    NativeContextEncoder, NativeDagDecoder, NativeDagEncoder, NativeDagEncoderOutput,
    NativeDecoder, NativeDecoderCache, NativeEncoder, NativeEncoderOutput,
};
use ops::zeroize_thread_local_w8_acc;
use pool::HybridSpinPool;
use pulp::Arch;
use sae_patch::SaePatchSet;
use safetensors::SafeTensorsFile;
use std::{collections::VecDeque, path::Path, sync::{Arc, Mutex}};
use zeroize::Zeroize;

/// 纯 Rust SIMD 原生 Seq2Seq 后端。
struct NativeSeq2SeqBackend {
    pool: Arc<HybridSpinPool>,
    encoder: Box<NativeEncoder>,
    decoder: Box<NativeDecoder>,
    enc_out: NativeEncoderOutput,
    dec_cache: NativeDecoderCache,
    hidden_out: Vec<f32>,
    hidden: usize,
}

impl Seq2SeqBackend for NativeSeq2SeqBackend {
    fn name(&self) -> &'static str {
        "native"
    }

    fn begin_inference_burst(&mut self) {
        self.pool.begin_burst();
    }

    fn end_inference_burst(&mut self) {
        self.pool.end_burst();
    }

    fn encode(
        &mut self,
        arch: Arch,
        source_ids: &[i64],
        encoder_hashes: &[i64],
        enc_ctx: Option<(&[Vec<f32>], usize)>,
    ) -> Result<()> {
        self.encoder.run(
            arch,
            Some(&self.pool),
            source_ids,
            encoder_hashes,
            enc_ctx,
            &mut self.enc_out,
        )
    }

    fn aligned_step(&self, step: usize, hidden: usize) -> &[f32] {
        &self.enc_out.aligned_proj[step * hidden..(step + 1) * hidden]
    }

    fn decode_step(
        &mut self,
        arch: Arch,
        x_buf: &[f32],
        width: usize,
        step: usize,
        shared_prefix_len: usize,
        hash_ids: &[i64],
        seq_len: usize,
        dec_ctx: Option<(&[Vec<f32>], usize)>,
        skip_hidden: bool,
    ) -> Result<&[f32]> {
        if step == 0 {
            self.dec_cache.reset_shared_prefix();
        }
        self.decoder.run_step(
            arch,
            Some(&self.pool),
            x_buf,
            width,
            step,
            shared_prefix_len,
            hash_ids,
            &self.enc_out,
            seq_len,
            dec_ctx,
            skip_hidden,
            &mut self.dec_cache,
            &mut self.hidden_out,
        )?;
        Ok(&self.hidden_out[..width * self.hidden])
    }

    fn reorder_decode_cache(
        &mut self,
        parents: &[usize],
        prev_width: usize,
        next_step: usize,
        next_shared_prefix_len: usize,
    ) -> Result<()> {
        self.dec_cache
            .reorder(parents, prev_width, next_step, next_shared_prefix_len);
        Ok(())
    }

    fn ensure_beam_capacity(&mut self, beam_width: usize) {
        self.dec_cache.ensure_beam_capacity(beam_width);
    }

    fn set_sae_patch(&mut self, patch: Option<Arc<SaePatchSet>>) {
        self.encoder.set_sae_patch(patch.clone());
        self.decoder.set_sae_patch(patch);
    }

    fn clear_caches_zeroize(&mut self) {
        self.encoder.clear_scratch_zeroize();
        self.decoder.clear_scratch_zeroize();
        self.enc_out.aligned_proj.zeroize();
        for k in &mut self.enc_out.cross_k {
            k.zeroize();
        }
        for v in &mut self.enc_out.cross_v {
            v.zeroize();
        }
        self.dec_cache.zeroize_all();
        self.hidden_out.zeroize();
        self.hidden_out.clear();
        // 广播至全部工作线程，物理擦除各线程私有的 W8 分片累加临时缓冲。
        self.pool.run_all(|_, _| zeroize_thread_local_w8_acc());
    }
}

const DAG_ENC_LRU_EXTRA_CAP: usize = 3; // +1 当前活跃槽位 = 合计 4 条缓存

#[derive(Clone, PartialEq, Eq)]
struct DagEncCacheKey {
    session_id: u64,
    ctx_hash: u64,
    user_bitmap: u16,
    dag: DagGraph,
}

impl DagEncCacheKey {
    fn zeroize_sensitive(&mut self) {
        self.dag.raw.zeroize();
    }
}

struct CachedDagEncoderEntry {
    key: DagEncCacheKey,
    out: NativeDagEncoderOutput,
}

/// 纯 Rust SIMD 原生 V2.1 Syllable-Lattice DAG 后端。
struct NativeDagSeq2SeqBackend {
    pool: Arc<HybridSpinPool>,
    encoder: Box<NativeDagEncoder>,
    decoder: Box<NativeDagDecoder>,
    enc_out: NativeDagEncoderOutput,
    active_enc_key: Option<DagEncCacheKey>,
    enc_lru: Mutex<VecDeque<CachedDagEncoderEntry>>,
    enc_cache_hits: u64,
    enc_cache_misses: u64,
    dec_cache: NativeDecoderCache,
    dec_layers: usize,
    max_nodes_cap: usize,
    hidden_dim: usize,
}

impl DagSeq2SeqBackend for NativeDagSeq2SeqBackend {
    fn name(&self) -> &'static str {
        "native-v21-dag"
    }

    fn begin_inference_burst(&mut self) {
        self.pool.begin_burst();
    }

    fn end_inference_burst(&mut self) {
        self.pool.end_burst();
    }

    fn encode_dag(
        &mut self,
        arch: Arch,
        dag: &DagGraph,
        user_bitmap: u16,
        enc_ctx: Option<(&[Vec<f32>], usize)>,
    ) -> Result<()> {
        if let Some(mut old_k) = self.active_enc_key.take() {
            old_k.zeroize_sensitive();
        }
        self.encoder.run(
            arch,
            Some(&self.pool),
            dag,
            user_bitmap,
            enc_ctx,
            &mut self.enc_out,
        )
    }

    fn encode_dag_cached(
        &mut self,
        arch: Arch,
        session_id: u64,
        ctx_hash: u64,
        dag: &DagGraph,
        user_bitmap: u16,
        enc_ctx: Option<(&[Vec<f32>], usize)>,
    ) -> Result<bool> {
        // 1. 零拷贝命中当前活跃槽位
        if let Some(ref cur) = self.active_enc_key
            && cur.session_id == session_id
            && cur.ctx_hash == ctx_hash
            && cur.user_bitmap == user_bitmap
            && cur.dag == *dag
        {
            self.enc_cache_hits = self.enc_cache_hits.saturating_add(1);
            return Ok(true);
        }

        // 2. 命中 LRU 备选槽位：swap 缓冲实现零 memcpy 切换
        let mut hit_entry = {
            let mut lru = self.enc_lru.lock().unwrap();
            let pos = lru.iter().position(|e| {
                e.key.session_id == session_id
                    && e.key.ctx_hash == ctx_hash
                    && e.key.user_bitmap == user_bitmap
                    && e.key.dag == *dag
            });
            pos.and_then(|idx| lru.remove(idx))
        };
        if let Some(mut entry) = hit_entry.take() {
            std::mem::swap(&mut self.enc_out, &mut entry.out);
            let new_key = entry.key;
            if let Some(old_key) = self.active_enc_key.replace(new_key) {
                let mut lru = self.enc_lru.lock().unwrap();
                entry.key = old_key;
                lru.push_front(entry);
                while lru.len() > DAG_ENC_LRU_EXTRA_CAP {
                    if let Some(mut evicted) = lru.pop_back() {
                        evicted.key.zeroize_sensitive();
                        evicted.out.zeroize_all();
                    }
                }
            }
            self.enc_cache_hits = self.enc_cache_hits.saturating_add(1);
            return Ok(true);
        }

        // 3. 未命中：把旧活跃槽位迁入 LRU（优先复用被淘汰缓冲），执行一次编码器前向
        if let Some(old_key) = self.active_enc_key.take() {
            let mut lru = self.enc_lru.lock().unwrap();
            let recycled = if lru.len() >= DAG_ENC_LRU_EXTRA_CAP {
                lru.pop_back().map(|mut ev| {
                    ev.key.zeroize_sensitive();
                    ev.out.zeroize_all();
                    ev.out
                })
            } else {
                None
            };
            let next_out = recycled.unwrap_or_else(|| {
                NativeDagEncoderOutput::new(self.dec_layers, self.max_nodes_cap, self.hidden_dim)
            });
            let old_out = std::mem::replace(&mut self.enc_out, next_out);
            lru.push_front(CachedDagEncoderEntry {
                key: old_key,
                out: old_out,
            });
        }

        if let Err(e) = self.encoder.run(
            arch,
            Some(&self.pool),
            dag,
            user_bitmap,
            enc_ctx,
            &mut self.enc_out,
        ) {
            self.enc_out.zeroize_all();
            self.enc_cache_misses = self.enc_cache_misses.saturating_add(1);
            return Err(e);
        }
        self.active_enc_key = Some(DagEncCacheKey {
            session_id,
            ctx_hash,
            user_bitmap,
            dag: dag.clone(),
        });
        self.enc_cache_misses = self.enc_cache_misses.saturating_add(1);
        Ok(false)
    }

    fn clear_encoder_cache_session(&mut self, session_id: u64) {
        if self
            .active_enc_key
            .as_ref()
            .is_some_and(|k| k.session_id == session_id)
        {
            if let Some(mut k) = self.active_enc_key.take() {
                k.zeroize_sensitive();
            }
            self.enc_out.zeroize_all();
        }
        let mut lru = self.enc_lru.lock().unwrap();
        let mut kept = VecDeque::with_capacity(lru.len());
        while let Some(mut entry) = lru.pop_front() {
            if entry.key.session_id == session_id {
                entry.key.zeroize_sensitive();
                entry.out.zeroize_all();
            } else {
                kept.push_back(entry);
            }
        }
        *lru = kept;
    }

    fn encoder_cache_stats(&self) -> (u64, u64) {
        (self.enc_cache_hits, self.enc_cache_misses)
    }

    fn decode_backbone_step(
        &mut self,
        arch: Arch,
        prev_tokens: &[usize],
        prev2_tokens: &[usize],
        cursor_positions: &[usize],
        q_positions: &[usize],
        out_edges: &[&[usize]],
        step: usize,
        shared_prefix_len: usize,
        dag: &DagGraph,
        lm_head: &LmHead,
        dec_ctx: Option<(&[Vec<f32>], usize)>,
    ) -> Result<()> {
        if step == 0 {
            self.dec_cache.reset_shared_prefix();
        }
        self.decoder.run_backbone_step(
            arch,
            Some(&self.pool),
            prev_tokens,
            prev2_tokens,
            cursor_positions,
            q_positions,
            out_edges,
            step,
            shared_prefix_len,
            dag,
            lm_head,
            &self.enc_out,
            dec_ctx,
            &mut self.dec_cache,
        )
    }

    fn score_edges(
        &mut self,
        arch: Arch,
        out_edges: &[&[usize]],
        pair_bi: &[usize],
        edge_log_probs_out: &mut Vec<f32>,
    ) -> Result<()> {
        self.decoder.score_edges(
            arch,
            Some(&self.pool),
            out_edges,
            pair_bi,
            &self.enc_out,
            edge_log_probs_out,
        )
    }

    fn fuse_pairs(
        &mut self,
        arch: Arch,
        pair_bi: &[usize],
        pair_ni: &[usize],
        prev_tokens: &[usize],
        dag: &DagGraph,
    ) -> Result<&[f32]> {
        self.decoder.fuse_pairs(
            arch,
            Some(&self.pool),
            pair_bi,
            pair_ni,
            prev_tokens,
            dag,
            &self.enc_out,
        )
    }

    fn reorder_decode_cache(
        &mut self,
        parents: &[usize],
        prev_width: usize,
        next_step: usize,
        next_shared_prefix_len: usize,
    ) -> Result<()> {
        self.dec_cache
            .reorder(parents, prev_width, next_step, next_shared_prefix_len);
        Ok(())
    }

    fn ensure_beam_capacity(&mut self, beam_cap: usize) {
        self.dec_cache.ensure_beam_capacity(beam_cap);
    }

    fn set_sae_patch(&mut self, patch: Option<Arc<SaePatchSet>>) {
        self.encoder.set_sae_patch(patch.clone());
        self.decoder.set_sae_patch(patch);
    }

    fn clear_caches_zeroize(&mut self) {
        self.encoder.clear_scratch_zeroize();
        self.decoder.clear_scratch_zeroize();
        if let Some(mut k) = self.active_enc_key.take() {
            k.zeroize_sensitive();
        }
        {
            let mut lru = self.enc_lru.lock().unwrap();
            while let Some(mut entry) = lru.pop_front() {
                entry.key.zeroize_sensitive();
                entry.out.zeroize_all();
            }
        }
        self.enc_cache_hits = 0;
        self.enc_cache_misses = 0;
        self.enc_out.zeroize_all();
        self.dec_cache.zeroize_all();
        self.pool.run_all(|_, _| zeroize_thread_local_w8_acc());
    }

    fn fork_shared(&self) -> Option<Box<dyn DagSeq2SeqBackend>> {
        // 离线多线程每个 worker 各自独立运行单核池，零跨线程栅栏竞争且 100% 共享只读权重
        let pool = Arc::new(HybridSpinPool::new(1));
        let encoder = Box::new(self.encoder.fork_shared());
        let decoder = Box::new(self.decoder.fork_shared());
        let enc_out = NativeDagEncoderOutput::new(self.dec_layers, self.max_nodes_cap, self.hidden_dim);
        let dec_cache = NativeDecoderCache::new(
            self.dec_layers,
            12,
            self.decoder.heads(),
            self.max_nodes_cap.max(66) + 8,
            self.decoder.hd(),
        );
        Some(Box::new(Self {
            pool,
            encoder,
            decoder,
            enc_out,
            active_enc_key: None,
            enc_lru: Mutex::new(VecDeque::with_capacity(4)),
            enc_cache_hits: 0,
            enc_cache_misses: 0,
            dec_cache,
            dec_layers: self.dec_layers,
            max_nodes_cap: self.max_nodes_cap,
            hidden_dim: self.hidden_dim,
        }))
    }
}

/// 纯 Rust SIMD 原生增量前文编码器后端。
struct NativeContextBackend {
    pool: Arc<HybridSpinPool>,
    engine: Box<NativeContextEncoder>,
}

impl ContextEncoderBackend for NativeContextBackend {
    fn run_incremental(
        &mut self,
        arch: Arch,
        emb_buf: &[f32],
        delta_ids: &[i64],
        lcp: usize,
        self_kv: &mut [Vec<f32>],
        kv_scratch: &mut Vec<f32>,
        out_enc_kvs: &mut [Vec<f32>],
        out_dec_kvs: &mut [Vec<f32>],
    ) -> Result<()> {
        self.engine.run_incremental(
            arch,
            Some(&self.pool),
            emb_buf,
            delta_ids,
            lcp,
            self_kv,
            kv_scratch,
            out_enc_kvs,
            out_dec_kvs,
        )
    }

    fn set_sae_patch(&mut self, patch: Option<Arc<SaePatchSet>>) {
        self.engine.set_sae_patch(patch);
    }

    fn clear_scratch_zeroize(&mut self) {
        self.engine.clear_scratch_zeroize();
    }

    fn fork_shared(&self) -> Option<Box<dyn ContextEncoderBackend>> {
        Some(Box::new(Self {
            pool: Arc::new(HybridSpinPool::new(1)),
            engine: Box::new(self.engine.fork_shared()),
        }))
    }
}

/// 从 OMP v2.0 单文件 `weights.safetensors` 一次校验并并行装载全部原生组件（编码器、解码器、前文编码器、`LmHead` 与 `context_null_k`）。
pub(super) fn load_native_v2_safetensors(
    m: &OmpManifest,
    weights_path: &Path,
    expected_size: u64,
    expected_sha: &str,
    beam_width: usize,
) -> Result<LoadedV2Assets> {
    let raw =
        read_verified_bytes(weights_path, expected_size, expected_sha, "weights.safetensors")?;
    let st = SafeTensorsFile::parse(&raw).context("解析 OMP v2.0 weights.safetensors 失败")?;
    let pool = Arc::new(HybridSpinPool::for_model_hidden(m.config.hidden));
    let num_shards = pool.num_threads();
    let ctx_spec_opt = m.context.as_ref();

    if m.is_v21_dag() {
        let arch = m
            .arch
            .as_ref()
            .context("V2.1 DAG 模型包缺少 arch 架构块")?;
        let active_cap = m
            .recommended_decoding
            .as_ref()
            .and_then(|r| r.active_beam_cap)
            .unwrap_or(beam_width * 2)
            .max(beam_width);

        let ((dag_enc, syl_bits), dag_dec, context_encoder, lm_head, context_null_k) =
            std::thread::scope(|scope| -> Result<_> {
                let enc_handle = scope.spawn(|| {
                    NativeDagEncoder::from_safetensors(
                        &st,
                        arch,
                        m.encoder_engram.as_ref(),
                        ctx_spec_opt,
                        num_shards,
                    )
                });
                let dec_handle = scope.spawn(|| {
                    NativeDagDecoder::from_safetensors(
                        &st,
                        arch,
                        &m.engram,
                        ctx_spec_opt,
                        active_cap,
                        num_shards,
                    )
                });
                let ctx_res: Option<Box<dyn ContextEncoderBackend>> =
                    if let Some(ctx_spec) = ctx_spec_opt {
                        let native_ctx = NativeContextEncoder::from_safetensors(
                            &st,
                            ctx_spec,
                            m.config.hidden,
                            m.config.heads,
                            m.config.rope_base,
                            m.config.norm_eps,
                            num_shards,
                        )?;
                        Some(Box::new(NativeContextBackend {
                            pool: Arc::clone(&pool),
                            engine: Box::new(native_ctx),
                        }))
                    } else {
                        None
                    };

                let lm_w = st.get_f32("lm_head.weight", &[m.config.tokens, m.config.hidden])?;
                let lm_b = st.get_f32("lm_head.bias", &[m.config.tokens])?;
                let lm_head = LmHead {
                    weights: lm_w,
                    bias: lm_b,
                };

                let null_k = if let Some(ctx_spec) = ctx_spec_opt {
                    let total_layers =
                        ctx_spec.enc_ctx_layers.len() + ctx_spec.dec_ctx_layers.len();
                    let hd = m.config.hidden / m.config.heads;
                    let nk =
                        st.get_f32("ctx_cenc.null_k", &[total_layers, m.config.heads, hd])?;
                    ensure!(
                        nk.len() == total_layers * m.config.heads * hd,
                        "OMP v2.0 ctx_cenc.null_k 元素数不匹配"
                    );
                    Some(nk)
                } else {
                    None
                };

                let dag_enc = enc_handle
                    .join()
                    .map_err(|_| anyhow::anyhow!("V2.1 DAG 编码器并行加载线程异常中止"))??;
                let dag_dec = dec_handle
                    .join()
                    .map_err(|_| anyhow::anyhow!("V2.1 DAG 解码器并行加载线程异常中止"))??;
                Ok((dag_enc, dag_dec, ctx_res, lm_head, null_k))
            })?;

        let head_dim = m.config.hidden / m.config.heads;
        let max_nodes = arch.max_dag_nodes.max(arch.max_length).max(96);
        let enc_out =
            NativeDagEncoderOutput::new(m.config.decoder_layers, max_nodes, m.config.hidden);
        let dec_cache = NativeDecoderCache::new(
            m.config.decoder_layers,
            active_cap,
            m.config.heads,
            max_nodes.max(66) + 8,
            head_dim,
        );

        return Ok(LoadedV2Assets {
            backends: LoadedBackends {
                seq2seq: ModelBackend::DagV21(Box::new(NativeDagSeq2SeqBackend {
                    pool,
                    encoder: Box::new(dag_enc),
                    decoder: Box::new(dag_dec),
                    enc_out,
                    active_enc_key: None,
                    enc_lru: Mutex::new(VecDeque::with_capacity(DAG_ENC_LRU_EXTRA_CAP)),
                    enc_cache_hits: 0,
                    enc_cache_misses: 0,
                    dec_cache,
                    dec_layers: m.config.decoder_layers,
                    max_nodes_cap: max_nodes,
                    hidden_dim: m.config.hidden,
                })),
                context_encoder,
            },
            lm_head,
            context_null_k,
            v21_syl_applicable_bits: Some(syl_bits),
        });
    }

    let (native_enc, native_dec, context_encoder, lm_head, context_null_k) =
        std::thread::scope(|scope| -> Result<_> {
            let enc_handle = scope.spawn(|| {
                NativeEncoder::from_safetensors(
                    &st,
                    &m.config,
                    m.encoder_engram.as_ref(),
                    ctx_spec_opt,
                    num_shards,
                )
            });
            let dec_handle = scope.spawn(|| {
                NativeDecoder::from_safetensors(
                    &st,
                    &m.config,
                    &m.engram,
                    ctx_spec_opt,
                    beam_width,
                    num_shards,
                )
            });
            let ctx_res: Option<Box<dyn ContextEncoderBackend>> =
                if let Some(ctx_spec) = ctx_spec_opt {
                    let native_ctx = NativeContextEncoder::from_safetensors(
                        &st,
                        ctx_spec,
                        m.config.hidden,
                        m.config.heads,
                        m.config.rope_base,
                        m.config.norm_eps,
                        num_shards,
                    )?;
                    Some(Box::new(NativeContextBackend {
                        pool: Arc::clone(&pool),
                        engine: Box::new(native_ctx),
                    }))
                } else {
                    None
                };

            let lm_w = st.get_f32("lm_head.weight", &[m.config.tokens, m.config.hidden])?;
            let lm_b = st.get_f32("lm_head.bias", &[m.config.tokens])?;
            let lm_head = LmHead {
                weights: lm_w,
                bias: lm_b,
            };

            let null_k = if let Some(ctx_spec) = ctx_spec_opt {
                let total_layers = ctx_spec.enc_ctx_layers.len() + ctx_spec.dec_ctx_layers.len();
                let hd = m.config.hidden / m.config.heads;
                let nk = st.get_f32("ctx_cenc.null_k", &[total_layers, m.config.heads, hd])?;
                ensure!(
                    nk.len() == total_layers * m.config.heads * hd,
                    "OMP v2.0 ctx_cenc.null_k 元素数不匹配"
                );
                Some(nk)
            } else {
                None
            };

            let native_enc = enc_handle
                .join()
                .map_err(|_| anyhow::anyhow!("OMP v2.0 编码器并行加载线程异常中止"))??;
            let native_dec = dec_handle
                .join()
                .map_err(|_| anyhow::anyhow!("OMP v2.0 解码器并行加载线程异常中止"))??;
            Ok((native_enc, native_dec, ctx_res, lm_head, null_k))
        })?;

    let head_dim = m.config.hidden / m.config.heads;
    let enc_out = NativeEncoderOutput::new(
        m.config.decoder_layers,
        m.config.max_length,
        m.config.hidden,
    );
    let dec_cache = NativeDecoderCache::new(
        m.config.decoder_layers,
        beam_width,
        m.config.heads,
        m.config.max_length + 1,
        head_dim,
    );

    Ok(LoadedV2Assets {
        backends: LoadedBackends {
            seq2seq: ModelBackend::Seq2SeqV2(Box::new(NativeSeq2SeqBackend {
                pool,
                encoder: Box::new(native_enc),
                decoder: Box::new(native_dec),
                enc_out,
                dec_cache,
                hidden_out: Vec::with_capacity(beam_width * m.config.hidden),
                hidden: m.config.hidden,
            })),
            context_encoder,
        },
        lm_head,
        context_null_k,
        v21_syl_applicable_bits: None,
    })
}
