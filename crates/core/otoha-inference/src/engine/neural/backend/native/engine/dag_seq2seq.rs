//! Otoha V2.1 纯 Rust SIMD 原生 Syllable-Lattice DAG 编解码器（`late_fusion` 架构）。
//!
//! 核心算子严格对齐 `Otoha-5M/otoha/v2_1/model.py` 与 `engram_dag.py`：
//! - 编码器：折叠音节嵌入 + 边类型/跨度/12-bit 模糊投影 + 可选 `x0` 残差 + QK-Norm + 拓扑深度 RoPE
//!   + 8 桶结构关系偏置 + 键侧边类型偏置 + 稀疏沿边 5-tap Graph-Conv5 + 2g-DAG 编码器 Engram
//!   + 编码端前文跨注意力 + `encoder_layer_mix` + 离线预计算 `router_k_cached` / `frontier_node_scores`；
//! - 解码器：因果前沿池（`frontier_pool` + `frontier_attn_pool`）+ 选路前纯汉字 2-gram Engram
//!   + 4 桶 `cursor_rel_bias` + QK-Norm + 指针选路头 `EdgeRouterHead`（含可选 softcap）
//!   + 选路后跨模态 Engram + `_LateNodeFusionHead`（SwiGLU 或 MLP）。
//!
//! 许可证：GPL-3.0-or-later

use super::{CtxInjector, LN_EPS, LayerNormParams, RMS_EPS, seq2seq::NativeDecoderCache};
use crate::{
    engine::{
        neural::{
            backend::native::{
                ops::{
                    GemmScratch, agg_dag_sparse_simd, blend_v_residual_heads,
                    blend_x0_residual_simd, dot_f32_rows_vec_simd, fused_engram_gate_add_rows,
                    gather_engram_row_into, glu_rows, graph_conv5_mix_silu_simd, layer_norm_rows,
                    mul_sigmoid_strided_inplace, scale_slice_simd, score_dag_router_edges_simd,
                    sdpa_dag_decoder_ca_all_heads, sdpa_dag_self_multihead,
                    sdpa_decoder_self_all_heads, sdpa_multihead_shared_kv, sigmoid,
                    split_and_rope_dag_cross_kv_simd, split_and_rope_dag_qkv_simd, swiglu_rows,
                    weighted_sum_layers_simd, with_int8_gemm_executor,
                },
                pool::HybridSpinPool,
                sae_patch::SaePatchSet,
                safetensors::{SafeTensorsFile, build_rope_tables},
                weights::{EngramTable, QLinear, RawQLinear},
            },
            profile::{self, ProfileBucket},
            scratch::LmHead,
        },
        pinyin::v21_dag::DagGraph,
    },
    package::manifest::{ContextSpec, EncoderEngramSpec, EngramSpec, OmpV2Arch},
};
use anyhow::{Context, Result, ensure};
use pulp::Arch;
use std::{collections::HashMap, sync::Arc};
use zeroize::Zeroize;

const REL_SELF: u8 = 0;
const REL_PREV1: u8 = 1;
const REL_NEXT1: u8 = 2;
const REL_PREV2: u8 = 3;
const REL_NEXT2: u8 = 4;
const REL_OVERLAP: u8 = 5;
const REL_DIST_LEFT: u8 = 6;
const REL_DIST_RIGHT: u8 = 7;

#[inline]
fn silu_scalar(x: f32) -> f32 {
    x * sigmoid(x)
}

struct DagEncoderConv {
    norm: LayerNormParams,
    up: QLinear,
    /// `[5, hidden]` 行优先，依次对应 `[-2, -1, 0, +1, +2]` 五抽头。
    dw_w: Vec<f32>,
    dw_b: Vec<f32>,
    down: QLinear,
    /// 可选 `exp(clamp(edge_type_logw, -3, 3))` 三元组，对应 `FULL / ABBR / TYPO`。
    edge_type_w: Option<[f32; 3]>,
}

struct DagEncoderBlock {
    norm1: LayerNormParams,
    qkv_gate: QLinear,
    has_gate: bool,
    v_res_alpha: Option<Vec<f32>>,
    out: QLinear,
    /// `[8, heads]` 8 桶结构关系偏置。
    rel_bias: Vec<f32>,
    /// 可选 `[3, heads]` 键侧边类型偏置。
    key_edge_bias: Option<Vec<f32>>,
    conv: Option<DagEncoderConv>,
    norm2: LayerNormParams,
    ffn_gate_up: QLinear,
    ffn_down: QLinear,
    ffn_dim: usize,
    ctx_inj: Option<(usize, CtxInjector)>,
}

struct DagEncoderEngramWeights {
    inject_layer: usize,
    embedding: EngramTable,
    table_rows: usize,
    head_dim: usize,
    heads: usize,
    branch_dim: usize,
    max_deg: usize,
    syllables: usize,
    bucket_sizes: Vec<i64>,
    offsets: Vec<i64>,
    coefficients: Vec<[i64; 2]>,
    /// 纵向融合 `[prev, next]` 两个窗口的 `key + value`（输出宽度 `2H`）。
    kv: [QLinear; 2],
    query_norms: [Vec<f32>; 2],
    key_norms: [Vec<f32>; 2],
}

#[derive(Clone)]
struct DagLayerMix {
    aligned_weights: Vec<f32>,
    decoder_weights: Vec<Vec<f32>>,
}

/// V2.1 DAG 编码器输出缓存（跨多步解码全程复用）。
pub(crate) struct NativeDagEncoderOutput {
    pub(crate) m: usize,
    pub(crate) source_states: Vec<f32>,
    pub(crate) enc_top: Vec<f32>,
    pub(crate) cross_k: Vec<Vec<f32>>,
    pub(crate) cross_v: Vec<Vec<f32>>,
    /// 预计算的 `edge_router.k_proj(edge_router.k_norm(enc_top)) * (1 / sqrt(H))`，形状 `[m, hidden]`。
    pub(crate) router_k_scaled: Vec<f32>,
    /// 预计算的 `dot(frontier_score_w, source_states[i])`，形状 `[m]`。
    pub(crate) frontier_node_scores: Vec<f32>,
}

impl NativeDagEncoderOutput {
    pub(crate) fn new(n_dec: usize, max_nodes: usize, hidden: usize) -> Self {
        Self {
            m: 0,
            source_states: Vec::with_capacity(max_nodes * hidden),
            enc_top: Vec::with_capacity(max_nodes * hidden),
            cross_k: (0..n_dec)
                .map(|_| Vec::with_capacity(max_nodes * hidden))
                .collect(),
            cross_v: (0..n_dec)
                .map(|_| Vec::with_capacity(max_nodes * hidden))
                .collect(),
            router_k_scaled: Vec::with_capacity(max_nodes * hidden),
            frontier_node_scores: Vec::with_capacity(max_nodes),
        }
    }

    pub(crate) fn zeroize_all(&mut self) {
        self.m = 0;
        self.source_states.zeroize();
        self.enc_top.zeroize();
        for k in &mut self.cross_k {
            k.zeroize();
        }
        for v in &mut self.cross_v {
            v.zeroize();
        }
        self.router_k_scaled.zeroize();
        self.frontier_node_scores.zeroize();
    }
}

/// 纯 Rust SIMD V2.1 Syllable-Lattice DAG 编码器。
pub(crate) struct NativeDagEncoder {
    hidden: usize,
    heads: usize,
    hd: usize,
    qk_norm: bool,
    norm_eps: f32,
    rms_eps: f32,
    n_enc: usize,
    n_dec: usize,
    syllables: usize,
    rope_cos: Vec<f32>,
    rope_sin: Vec<f32>,
    rope_max_pos: usize,
    syllable_embedding: Arc<Vec<f32>>,
    edge_type_emb: Vec<f32>,
    span_len_emb: Vec<f32>,
    /// `[12, hidden]` 行优先，按置位 bit 稀疏行累加。
    fuzzy_proj_bh: Vec<f32>,
    syl_applicable_bits: Vec<i32>,
    x_lambda: Option<Vec<f32>>,
    x0_lambda: Option<Vec<f32>>,
    engram: Option<Arc<DagEncoderEngramWeights>>,
    blocks: Arc<Vec<DagEncoderBlock>>,
    encoder_norm: LayerNormParams,
    layer_mix: Option<DagLayerMix>,
    cross_kv_projs: Arc<Vec<QLinear>>,
    /// 编码结束后一次性预计算的选路键投影与前沿节点打分。
    router_k_norm: LayerNormParams,
    router_k_proj: Arc<QLinear>,
    frontier_score_w: Option<Vec<f32>>,
    sae_patch: Option<Arc<SaePatchSet>>,
    // 复用工作缓冲（零热路径堆分配 CSR 邻接表）
    prev_offsets: Vec<usize>,
    prev_edges: Vec<usize>,
    next_offsets: Vec<usize>,
    next_edges: Vec<usize>,
    pos_counts: Vec<usize>,
    pos_offsets: Vec<usize>,
    pos_nodes: Vec<usize>,
    rel_ids: Vec<u8>,
    x_buf: Vec<f32>,
    x0_buf: Vec<f32>,
    h_buf: Vec<f32>,
    qkv_gate_buf: Vec<f32>,
    q_heads: Vec<f32>,
    k_heads: Vec<f32>,
    v_heads: Vec<f32>,
    v0_heads: Vec<f32>,
    attn_out: Vec<f32>,
    proj_buf: Vec<f32>,
    conv_up_buf: Vec<f32>,
    conv_glu_buf: Vec<f32>,
    conv_zm1: Vec<f32>,
    conv_zm2: Vec<f32>,
    conv_zp1: Vec<f32>,
    conv_zp2: Vec<f32>,
    conv_mixed: Vec<f32>,
    ffn_gu_buf: Vec<f32>,
    ffn_act_buf: Vec<f32>,
    layer_outs: Vec<Vec<f32>>,
    mix_buf: Vec<f32>,
    kv_buf: Vec<f32>,
    bias_buf: Vec<f32>,
    scores_buf: Vec<f32>,
    engram_mem_prev: Vec<f32>,
    engram_mem_next: Vec<f32>,
    engram_kv_prev: Vec<f32>,
    engram_kv_next: Vec<f32>,
    engram_x_orig: Vec<f32>,
    engram_tmp_row: Vec<f32>,
    gemm: GemmScratch,
}

impl NativeDagEncoder {
    pub(crate) fn from_safetensors(
        st: &SafeTensorsFile<'_>,
        arch: &OmpV2Arch,
        enc_engram: Option<&EncoderEngramSpec>,
        ctx_spec: Option<&ContextSpec>,
        num_shards: usize,
    ) -> Result<(Self, Vec<i32>)> {
        with_int8_gemm_executor(|exec| {
            let gemm = GemmScratch::new();
            let hidden = arch.hidden;
            let heads = arch.encoder.heads;
            let hd = hidden / heads;
            let n_enc = arch.encoder.layers;
            let n_dec = arch.decoder.layers;
            let norm_eps = if arch.norm_eps.is_finite() && arch.norm_eps > 0.0 {
                arch.norm_eps
            } else {
                LN_EPS
            };
            let rms_eps = if arch.rms_eps.is_finite() && arch.rms_eps > 0.0 {
                arch.rms_eps
            } else {
                RMS_EPS
            };
            let max_nodes = arch.max_dag_nodes.max(arch.max_length).max(96);
            let rope_max_pos = max_nodes.max(256) + 2;
            let (rope_cos, rope_sin) = build_rope_tables(hd, arch.rope_base, rope_max_pos);

            let syllable_embedding =
                st.get_f32("enc.embed.weight", &[arch.syllable_vocab_size, hidden])?;
            let edge_type_emb = st.get_f32("enc.edge_type_emb.weight", &[3, hidden])?;
            let span_len_emb = st.get_f32("enc.span_len_emb.weight", &[8, hidden])?;
            let fuzzy_proj_bh =
                st.get_f32("enc.fuzzy_proj.weight", &[arch.fuzzy_bitmap_bits, hidden])?;
            let syl_applicable_bits =
                st.get_i32("enc.syl_applicable_bits", &[arch.syllable_vocab_size])?;

            let (x_lambda, x0_lambda) = if arch.encoder.x0_residual {
                (
                    Some(st.get_f32("enc.x_lambda", &[n_enc])?),
                    Some(st.get_f32("enc.x0_lambda", &[n_enc])?),
                )
            } else {
                (None, None)
            };

            let encoder_norm = LayerNormParams::load_st(st, "enc.final_norm", hidden)?;

            let engram = if let Some(ee) = enc_engram {
                ensure!(arch.encoder.engram_layer >= 0, "encoder.engram_layer 非法");
                ensure!(ee.windows.len() == 2, "V2.1 2g-DAG 编码器 Engram 要求恰好 2 个窗口");
                let embedding = st.get_engram_table("enc.engram.table")?;
                let table_rows = embedding.rows();
                let head_dim = embedding.head_dim();
                let branch_dim = ee.heads * head_dim;
                let max_deg = if ee.max_deg > 0 {
                    ee.max_deg
                } else {
                    arch.encoder.engram_max_deg
                };
                let mut kvs = Vec::with_capacity(2);
                let mut qns = Vec::with_capacity(2);
                let mut kns = Vec::with_capacity(2);
                for w in 0..2 {
                    let k_raw =
                        st.get_raw_qlinear(&format!("enc.engram.keys.{w}"), branch_dim, hidden)?;
                    let v_raw =
                        st.get_raw_qlinear(&format!("enc.engram.values.{w}"), branch_dim, hidden)?;
                    kvs.push(
                        RawQLinear::fuse_vertical(k_raw, v_raw)?.into_packed(exec, num_shards)?,
                    );
                    qns.push(
                        st.get_f32(&format!("enc.engram.query_norms.{w}.weight"), &[hidden])?,
                    );
                    kns.push(
                        st.get_f32(&format!("enc.engram.key_norms.{w}.weight"), &[hidden])?,
                    );
                }
                let coeffs: Vec<[i64; 2]> = ee
                    .coefficients
                    .iter()
                    .take(ee.heads)
                    .map(|row| [row[0], row[1]])
                    .collect();
                let kv: [QLinear; 2] = kvs.try_into().ok().context("编码器 Engram kv 数量异常")?;
                let query_norms: [Vec<f32>; 2] =
                    qns.try_into().ok().context("编码器 Engram qn 数量异常")?;
                let key_norms: [Vec<f32>; 2] =
                    kns.try_into().ok().context("编码器 Engram kn 数量异常")?;
                Some(DagEncoderEngramWeights {
                    inject_layer: arch.encoder.engram_layer as usize,
                    embedding,
                    table_rows,
                    head_dim,
                    heads: ee.heads,
                    branch_dim,
                    max_deg,
                    syllables: ee.syllables,
                    bucket_sizes: ee.bucket_sizes.clone(),
                    offsets: ee.offsets.clone(),
                    coefficients: coeffs,
                    kv,
                    query_norms,
                    key_norms,
                })
            } else {
                None
            };

            let mut enc_ctx_idx_map: HashMap<usize, usize> = HashMap::new();
            if let Some(cs) = ctx_spec {
                for (idx, &l) in cs.enc_ctx_layers.iter().enumerate() {
                    enc_ctx_idx_map.insert(l, idx);
                }
            }

            let mut blocks = Vec::with_capacity(n_enc);
            let mut max_ffn = 0usize;
            for i in 0..n_enc {
                let pfx = format!("enc.layers.{i}");
                let v_res_alpha = st.get_opt_f32(&format!("{pfx}.attn.v_res_alpha"), &[heads])?;
                let has_gate = st.has_linear(&format!("{pfx}.attn.gate"));
                let qkv_raw = st.get_raw_qlinear(&format!("{pfx}.attn.qkv"), hidden, 3 * hidden)?;
                let qkv_gate = if has_gate {
                    let gate_raw =
                        st.get_raw_qlinear(&format!("{pfx}.attn.gate"), hidden, hidden)?;
                    RawQLinear::fuse_vertical(qkv_raw, gate_raw)?.into_packed(exec, num_shards)?
                } else {
                    qkv_raw.into_packed(exec, num_shards)?
                };
                let rel_bias = st.get_f32(&format!("{pfx}.attn.rel_bias"), &[8, heads])?;
                let key_edge_bias = if arch.encoder.key_edge_bias {
                    Some(st.get_f32(&format!("{pfx}.attn.key_edge_bias"), &[3, heads])?)
                } else {
                    None
                };

                let conv = if arch.encoder.conv_kernel > 0 {
                    ensure!(
                        arch.encoder.conv_kernel == 5,
                        "V2.1 DAG Graph-Conv 当前仅支持 conv_kernel == 5"
                    );
                    let cpfx = format!("{pfx}.conv");
                    let edge_type_w = if arch.encoder.edge_typed_conv {
                        let wv = st.get_f32(&format!("{cpfx}.edge_type_w"), &[3])?;
                        Some([wv[0], wv[1], wv[2]])
                    } else {
                        None
                    };
                    Some(DagEncoderConv {
                        norm: LayerNormParams::load_st(st, &format!("{cpfx}.norm"), hidden)?,
                        up: st.get_qlinear(
                            &format!("{cpfx}.up"),
                            hidden,
                            2 * hidden,
                            exec,
                            num_shards,
                        )?,
                        dw_w: st.get_f32(&format!("{cpfx}.dw.weight"), &[5, hidden])?,
                        dw_b: st.get_f32(&format!("{cpfx}.dw.bias"), &[hidden])?,
                        down: st.get_qlinear(
                            &format!("{cpfx}.down"),
                            hidden,
                            hidden,
                            exec,
                            num_shards,
                        )?,
                        edge_type_w,
                    })
                } else {
                    None
                };

                let gu_out = st.linear_out_dim(&format!("{pfx}.ffn.gate_up"))?;
                let ffn_dim = gu_out / 2;
                max_ffn = max_ffn.max(ffn_dim);

                let ctx_inj = if let Some(&ctx_idx) = enc_ctx_idx_map.get(&i) {
                    let ipfx = format!("enc.ctx_inj.{i}");
                    let mut out_proj = st.get_qlinear(
                        &format!("{ipfx}.out_proj"),
                        hidden,
                        hidden,
                        exec,
                        num_shards,
                    )?;
                    if let Some(gv) = st.get_opt_f32(&format!("{ipfx}.ctx_gate"), &[hidden])? {
                        out_proj.fold_output_gate(&gv)?;
                    }
                    Some((
                        ctx_idx,
                        CtxInjector {
                            norm_q: LayerNormParams::load_st(st, &format!("{ipfx}.norm_q"), hidden)?,
                            q_proj: st.get_qlinear(
                                &format!("{ipfx}.q_proj"),
                                hidden,
                                hidden,
                                exec,
                                num_shards,
                            )?,
                            out_proj,
                        },
                    ))
                } else {
                    None
                };

                blocks.push(DagEncoderBlock {
                    norm1: LayerNormParams::load_st(st, &format!("{pfx}.norm1"), hidden)?,
                    qkv_gate,
                    has_gate,
                    v_res_alpha,
                    out: st.get_qlinear(&format!("{pfx}.attn.out"), hidden, hidden, exec, num_shards)?,
                    rel_bias,
                    key_edge_bias,
                    conv,
                    norm2: LayerNormParams::load_st(st, &format!("{pfx}.norm2"), hidden)?,
                    ffn_gate_up: st.get_qlinear(
                        &format!("{pfx}.ffn.gate_up"),
                        hidden,
                        2 * ffn_dim,
                        exec,
                        num_shards,
                    )?,
                    ffn_down: st.get_qlinear(
                        &format!("{pfx}.ffn.down"),
                        ffn_dim,
                        hidden,
                        exec,
                        num_shards,
                    )?,
                    ffn_dim,
                    ctx_inj,
                });
            }

            let layer_mix = if arch.encoder.layer_mix {
                let aligned_weights = st.get_f32("enc.layer_mix.aligned", &[n_enc])?;
                let mut decoder_weights = Vec::with_capacity(n_dec);
                for j in 0..n_dec {
                    decoder_weights.push(st.get_f32(&format!("enc.layer_mix.dec.{j}"), &[n_enc])?);
                }
                Some(DagLayerMix {
                    aligned_weights,
                    decoder_weights,
                })
            } else {
                None
            };

            let mut cross_kv_projs = Vec::with_capacity(n_dec);
            for j in 0..n_dec {
                cross_kv_projs.push(st.get_qlinear(
                    &format!("enc.cross_kv.{j}"),
                    hidden,
                    2 * hidden,
                    exec,
                    num_shards,
                )?);
            }

            let router_k_norm = LayerNormParams::load_st(st, "dec.edge_router.k_norm", hidden)?;
            let router_k_proj =
                st.get_qlinear("dec.edge_router.k_proj", hidden, hidden, exec, num_shards)?;
            let frontier_score_w = if arch.decoder.frontier_pool && arch.decoder.frontier_attn_pool
            {
                Some(st.get_f32("dec.frontier_score.weight", &[hidden])?)
            } else {
                None
            };

            let engram_branch = engram.as_ref().map_or(0, |e| e.branch_dim);
            let engram_hd = engram.as_ref().map_or(0, |e| e.head_dim);
            let bits_ret = syl_applicable_bits.clone();

            Ok((
                Self {
                    hidden,
                    heads,
                    hd,
                    qk_norm: arch.encoder.qk_norm,
                    norm_eps,
                    rms_eps,
                    n_enc,
                    n_dec,
                    syllables: arch.syllable_vocab_size,
                    rope_cos,
                    rope_sin,
                    rope_max_pos,
                    syllable_embedding: Arc::new(syllable_embedding),
                    edge_type_emb,
                    span_len_emb,
                    fuzzy_proj_bh,
                    syl_applicable_bits,
                    x_lambda,
                    x0_lambda,
                    engram: engram.map(Arc::new),
                    blocks: Arc::new(blocks),
                    encoder_norm,
                    layer_mix,
                    cross_kv_projs: Arc::new(cross_kv_projs),
                    router_k_norm,
                    router_k_proj: Arc::new(router_k_proj),
                    frontier_score_w,
                    sae_patch: None,
                    prev_offsets: Vec::with_capacity(max_nodes + 1),
                    prev_edges: Vec::with_capacity(max_nodes * 4),
                    next_offsets: Vec::with_capacity(max_nodes + 1),
                    next_edges: Vec::with_capacity(max_nodes * 4),
                    pos_counts: Vec::with_capacity(max_nodes + 2),
                    pos_offsets: Vec::with_capacity(max_nodes + 2),
                    pos_nodes: Vec::with_capacity(max_nodes),
                    rel_ids: Vec::with_capacity(max_nodes * max_nodes),
                    x_buf: Vec::with_capacity(max_nodes * hidden),
                    x0_buf: Vec::with_capacity(max_nodes * hidden),
                    h_buf: Vec::with_capacity(max_nodes * hidden),
                    qkv_gate_buf: Vec::with_capacity(max_nodes * 4 * hidden),
                    q_heads: Vec::with_capacity(max_nodes * hidden),
                    k_heads: Vec::with_capacity(max_nodes * hidden),
                    v_heads: Vec::with_capacity(max_nodes * hidden),
                    v0_heads: Vec::with_capacity(max_nodes * hidden),
                    attn_out: Vec::with_capacity(max_nodes * hidden),
                    proj_buf: Vec::with_capacity(max_nodes * hidden),
                    conv_up_buf: Vec::with_capacity(max_nodes * 2 * hidden),
                    conv_glu_buf: Vec::with_capacity(max_nodes * hidden),
                    conv_zm1: Vec::with_capacity(max_nodes * hidden),
                    conv_zm2: Vec::with_capacity(max_nodes * hidden),
                    conv_zp1: Vec::with_capacity(max_nodes * hidden),
                    conv_zp2: Vec::with_capacity(max_nodes * hidden),
                    conv_mixed: Vec::with_capacity(max_nodes * hidden),
                    ffn_gu_buf: Vec::with_capacity(max_nodes * 2 * max_ffn),
                    ffn_act_buf: Vec::with_capacity(max_nodes * max_ffn),
                    layer_outs: (0..n_enc)
                        .map(|_| Vec::with_capacity(max_nodes * hidden))
                        .collect(),
                    mix_buf: Vec::with_capacity(max_nodes * hidden),
                    kv_buf: Vec::with_capacity(max_nodes * 2 * hidden),
                    bias_buf: vec![0.0f32; max_nodes * 4],
                    scores_buf: vec![0.0f32; max_nodes.max(80) * 4],
                    engram_mem_prev: Vec::with_capacity(max_nodes * engram_branch),
                    engram_mem_next: Vec::with_capacity(max_nodes * engram_branch),
                    engram_kv_prev: Vec::with_capacity(max_nodes * 2 * hidden),
                    engram_kv_next: Vec::with_capacity(max_nodes * 2 * hidden),
                    engram_x_orig: Vec::with_capacity(max_nodes * hidden),
                    engram_tmp_row: vec![0.0f32; engram_hd],
                    gemm,
                },
                bits_ret,
            ))
        })
    }

    pub(crate) fn set_sae_patch(&mut self, patch: Option<Arc<SaePatchSet>>) {
        self.sae_patch = patch;
    }

    /// 共享全部只读权重并分配独立工作缓冲，供离线多线程并发推理零副本复用权重。
    pub(crate) fn fork_shared(&self) -> Self {
        let hidden = self.hidden;
        let max_nodes = (self.x_buf.capacity() / hidden.max(1)).max(96);
        let engram_branch = self.engram.as_ref().map_or(0, |e| e.branch_dim);
        let engram_hd = self.engram.as_ref().map_or(0, |e| e.head_dim);
        Self {
            hidden: self.hidden,
            heads: self.heads,
            hd: self.hd,
            qk_norm: self.qk_norm,
            norm_eps: self.norm_eps,
            rms_eps: self.rms_eps,
            n_enc: self.n_enc,
            n_dec: self.n_dec,
            syllables: self.syllables,
            rope_cos: self.rope_cos.clone(),
            rope_sin: self.rope_sin.clone(),
            rope_max_pos: self.rope_max_pos,
            syllable_embedding: Arc::clone(&self.syllable_embedding),
            edge_type_emb: self.edge_type_emb.clone(),
            span_len_emb: self.span_len_emb.clone(),
            fuzzy_proj_bh: self.fuzzy_proj_bh.clone(),
            syl_applicable_bits: self.syl_applicable_bits.clone(),
            x_lambda: self.x_lambda.clone(),
            x0_lambda: self.x0_lambda.clone(),
            engram: self.engram.as_ref().map(Arc::clone),
            blocks: Arc::clone(&self.blocks),
            encoder_norm: self.encoder_norm.clone(),
            layer_mix: self.layer_mix.clone(),
            cross_kv_projs: Arc::clone(&self.cross_kv_projs),
            router_k_norm: self.router_k_norm.clone(),
            router_k_proj: Arc::clone(&self.router_k_proj),
            frontier_score_w: self.frontier_score_w.clone(),
            sae_patch: self.sae_patch.clone(),
            prev_offsets: Vec::with_capacity(max_nodes + 1),
            prev_edges: Vec::with_capacity(max_nodes * 4),
            next_offsets: Vec::with_capacity(max_nodes + 1),
            next_edges: Vec::with_capacity(max_nodes * 4),
            pos_counts: Vec::with_capacity(max_nodes + 2),
            pos_offsets: Vec::with_capacity(max_nodes + 2),
            pos_nodes: Vec::with_capacity(max_nodes),
            rel_ids: Vec::with_capacity(max_nodes * max_nodes),
            x_buf: Vec::with_capacity(max_nodes * hidden),
            x0_buf: Vec::with_capacity(max_nodes * hidden),
            h_buf: Vec::with_capacity(max_nodes * hidden),
            qkv_gate_buf: Vec::with_capacity(max_nodes * 4 * hidden),
            q_heads: Vec::with_capacity(max_nodes * hidden),
            k_heads: Vec::with_capacity(max_nodes * hidden),
            v_heads: Vec::with_capacity(max_nodes * hidden),
            v0_heads: Vec::with_capacity(max_nodes * hidden),
            attn_out: Vec::with_capacity(max_nodes * hidden),
            proj_buf: Vec::with_capacity(max_nodes * hidden),
            conv_up_buf: Vec::with_capacity(max_nodes * 2 * hidden),
            conv_glu_buf: Vec::with_capacity(max_nodes * hidden),
            conv_zm1: Vec::with_capacity(max_nodes * hidden),
            conv_zm2: Vec::with_capacity(max_nodes * hidden),
            conv_zp1: Vec::with_capacity(max_nodes * hidden),
            conv_zp2: Vec::with_capacity(max_nodes * hidden),
            conv_mixed: Vec::with_capacity(max_nodes * hidden),
            ffn_gu_buf: Vec::with_capacity(self.ffn_gu_buf.capacity()),
            ffn_act_buf: Vec::with_capacity(self.ffn_act_buf.capacity()),
            layer_outs: (0..self.n_enc)
                .map(|_| Vec::with_capacity(max_nodes * hidden))
                .collect(),
            mix_buf: Vec::with_capacity(max_nodes * hidden),
            kv_buf: Vec::with_capacity(max_nodes * 2 * hidden),
            bias_buf: vec![0.0f32; max_nodes * 4],
            scores_buf: vec![0.0f32; max_nodes.max(80) * 4],
            engram_mem_prev: Vec::with_capacity(max_nodes * engram_branch),
            engram_mem_next: Vec::with_capacity(max_nodes * engram_branch),
            engram_kv_prev: Vec::with_capacity(max_nodes * 2 * hidden),
            engram_kv_next: Vec::with_capacity(max_nodes * 2 * hidden),
            engram_x_orig: Vec::with_capacity(max_nodes * hidden),
            engram_tmp_row: vec![0.0f32; engram_hd],
            gemm: GemmScratch::new(),
        }
    }

    pub(crate) fn clear_scratch_zeroize(&mut self) {
        self.x_buf.zeroize();
        self.x0_buf.zeroize();
        self.h_buf.zeroize();
        self.qkv_gate_buf.zeroize();
        self.q_heads.zeroize();
        self.k_heads.zeroize();
        self.v_heads.zeroize();
        self.v0_heads.zeroize();
        self.attn_out.zeroize();
        self.proj_buf.zeroize();
        self.conv_up_buf.zeroize();
        self.conv_glu_buf.zeroize();
        self.conv_zm1.zeroize();
        self.conv_zm2.zeroize();
        self.conv_zp1.zeroize();
        self.conv_zp2.zeroize();
        self.conv_mixed.zeroize();
        self.ffn_gu_buf.zeroize();
        self.ffn_act_buf.zeroize();
        for l in &mut self.layer_outs {
            l.zeroize();
        }
        self.mix_buf.zeroize();
        self.kv_buf.zeroize();
        self.bias_buf.zeroize();
        self.scores_buf.zeroize();
        self.engram_mem_prev.zeroize();
        self.engram_mem_next.zeroize();
        self.engram_kv_prev.zeroize();
        self.engram_kv_next.zeroize();
        self.engram_x_orig.zeroize();
        self.engram_tmp_row.zeroize();
        self.gemm.zeroize_buffers();
    }

    /// 一次性构建扁平 CSR DAG 邻接表与 8 桶结构关系矩阵（零堆分配，严格匹配 `build_dag_topology`）。
    fn build_topology(&mut self, dag: &DagGraph) {
        let m = dag.len();
        let max_pos = dag
            .ends
            .iter()
            .copied()
            .chain(dag.starts.iter().copied())
            .max()
            .unwrap_or(0) as usize;
        let p_len = max_pos + 1;

        // 1. 按 end 位置分桶 -> 线性构建 prev_offsets / prev_edges
        self.pos_counts.clear();
        self.pos_counts.resize(p_len, 0);
        for &e in &dag.ends {
            self.pos_counts[e as usize] += 1;
        }
        self.pos_offsets.clear();
        self.pos_offsets.resize(p_len + 1, 0);
        for p in 0..p_len {
            self.pos_offsets[p + 1] = self.pos_offsets[p] + self.pos_counts[p];
        }
        self.pos_nodes.resize(m, 0);
        self.pos_counts.copy_from_slice(&self.pos_offsets[..p_len]);
        for (j, &e) in dag.ends.iter().enumerate() {
            let slot = self.pos_counts[e as usize];
            self.pos_nodes[slot] = j;
            self.pos_counts[e as usize] = slot + 1;
        }
        self.prev_offsets.clear();
        self.prev_offsets.reserve(m + 1);
        self.prev_edges.clear();
        self.prev_offsets.push(0);
        for &s in &dag.starts {
            let su = s as usize;
            let lo = self.pos_offsets[su];
            let hi = self.pos_offsets[su + 1];
            self.prev_edges.extend_from_slice(&self.pos_nodes[lo..hi]);
            self.prev_offsets.push(self.prev_edges.len());
        }

        // 2. 按 start 位置分桶 -> 线性构建 next_offsets / next_edges
        self.pos_counts.fill(0);
        for &s in &dag.starts {
            self.pos_counts[s as usize] += 1;
        }
        self.pos_offsets[0] = 0;
        for p in 0..p_len {
            self.pos_offsets[p + 1] = self.pos_offsets[p] + self.pos_counts[p];
        }
        self.pos_counts.copy_from_slice(&self.pos_offsets[..p_len]);
        for (j, &s) in dag.starts.iter().enumerate() {
            let slot = self.pos_counts[s as usize];
            self.pos_nodes[slot] = j;
            self.pos_counts[s as usize] = slot + 1;
        }
        self.next_offsets.clear();
        self.next_offsets.reserve(m + 1);
        self.next_edges.clear();
        self.next_offsets.push(0);
        for &e in &dag.ends {
            let eu = e as usize;
            let lo = self.pos_offsets[eu];
            let hi = self.pos_offsets[eu + 1];
            self.next_edges.extend_from_slice(&self.pos_nodes[lo..hi]);
            self.next_offsets.push(self.next_edges.len());
        }

        // 3. 按优先级填 8 桶：DIST_RIGHT -> DIST_LEFT -> OVERLAP -> PREV2 -> NEXT2 -> PREV1 -> NEXT1 -> SELF
        self.rel_ids.resize(m * m, REL_DIST_RIGHT);
        for i in 0..m {
            let si = dag.starts[i];
            let ei = dag.ends[i];
            let row = &mut self.rel_ids[i * m..(i + 1) * m];
            for (j, cell) in row.iter_mut().enumerate().take(m) {
                let sj = dag.starts[j];
                let ej = dag.ends[j];
                *cell = if si < ej && sj < ei && i != j {
                    REL_OVERLAP
                } else if ej < si {
                    REL_DIST_LEFT
                } else {
                    REL_DIST_RIGHT
                };
            }
        }
        for i in 0..m {
            let row = &mut self.rel_ids[i * m..(i + 1) * m];
            let p_lo = self.prev_offsets[i];
            let p_hi = self.prev_offsets[i + 1];
            for &k in &self.prev_edges[p_lo..p_hi] {
                let k_lo = self.prev_offsets[k];
                let k_hi = self.prev_offsets[k + 1];
                for &j in &self.prev_edges[k_lo..k_hi] {
                    row[j] = REL_PREV2;
                }
            }
            let n_lo = self.next_offsets[i];
            let n_hi = self.next_offsets[i + 1];
            for &k in &self.next_edges[n_lo..n_hi] {
                let k_lo = self.next_offsets[k];
                let k_hi = self.next_offsets[k + 1];
                for &j in &self.next_edges[k_lo..k_hi] {
                    row[j] = REL_NEXT2;
                }
            }
            for &j in &self.prev_edges[p_lo..p_hi] {
                row[j] = REL_PREV1;
            }
            for &j in &self.next_edges[n_lo..n_hi] {
                row[j] = REL_NEXT1;
            }
            row[i] = REL_SELF;
        }
    }

    /// 预计算 2g-DAG 编码器拼音 Engram 两个方向窗口的 `key+value` 投影。
    fn precompute_engram(
        &mut self,
        arch: Arch,
        pool: Option<&HybridSpinPool>,
        dag: &DagGraph,
    ) {
        let Some(ref ee) = self.engram else {
            return;
        };
        let m = dag.len();
        let h_dim = self.hidden;
        let branch = ee.branch_dim;
        let hd = ee.head_dim;
        let max_deg = ee.max_deg;
        let bos_syl = ee.syllables as i64;
        let eos_syl = (ee.syllables + 1) as i64;

        self.engram_mem_prev.resize(m * branch, 0.0);
        self.engram_mem_next.resize(m * branch, 0.0);
        self.engram_mem_prev.fill(0.0);
        self.engram_mem_next.fill(0.0);
        self.engram_tmp_row.resize(hd, 0.0);

        let mut picked: Vec<usize> = Vec::with_capacity(max_deg + 4);
        for i in 0..m {
            let cur_sid = dag.node_ids[i] as i64;

            // Window 0: (-1, 0) 前驱边
            picked.clear();
            let p_nbrs = &self.prev_edges[self.prev_offsets[i]..self.prev_offsets[i + 1]];
            picked.extend_from_slice(p_nbrs);
            if picked.len() > 1 {
                picked.sort_unstable_by_key(|&j| (dag.edge_types[j], j));
                picked.truncate(max_deg);
            }
            let dst_prev = &mut self.engram_mem_prev[i * branch..(i + 1) * branch];
            if picked.is_empty() {
                for head in 0..ee.heads {
                    let hashed = (bos_syl * ee.coefficients[head][0])
                        ^ (cur_sid * ee.coefficients[head][1]);
                    let col = head;
                    let idx = (hashed.rem_euclid(ee.bucket_sizes[col]) + ee.offsets[col]) as usize;
                    let idx = idx.min(ee.table_rows - 1);
                    gather_engram_row_into(
                        &ee.embedding,
                        idx,
                        &mut dst_prev[head * hd..(head + 1) * hd],
                    );
                }
            } else {
                let inv_deg = 1.0 / (picked.len() as f32);
                for &j in &picked {
                    let p_sid = dag.node_ids[j] as i64;
                    for head in 0..ee.heads {
                        let hashed = (p_sid * ee.coefficients[head][0])
                            ^ (cur_sid * ee.coefficients[head][1]);
                        let col = head;
                        let idx =
                            (hashed.rem_euclid(ee.bucket_sizes[col]) + ee.offsets[col]) as usize;
                        let idx = idx.min(ee.table_rows - 1);
                        gather_engram_row_into(&ee.embedding, idx, &mut self.engram_tmp_row[..hd]);
                        let dst_h = &mut dst_prev[head * hd..(head + 1) * hd];
                        for (d, &v) in dst_h.iter_mut().zip(self.engram_tmp_row[..hd].iter()) {
                            *d += v * inv_deg;
                        }
                    }
                }
            }

            // Window 1: (0, 1) 后继边
            picked.clear();
            let n_nbrs = &self.next_edges[self.next_offsets[i]..self.next_offsets[i + 1]];
            picked.extend_from_slice(n_nbrs);
            if picked.len() > 1 {
                picked.sort_unstable_by_key(|&j| (dag.edge_types[j], j));
                picked.truncate(max_deg);
            }
            let dst_next = &mut self.engram_mem_next[i * branch..(i + 1) * branch];
            if picked.is_empty() {
                for head in 0..ee.heads {
                    let hashed = (cur_sid * ee.coefficients[head][0])
                        ^ (eos_syl * ee.coefficients[head][1]);
                    let col = ee.heads + head;
                    let idx = (hashed.rem_euclid(ee.bucket_sizes[col]) + ee.offsets[col]) as usize;
                    let idx = idx.min(ee.table_rows - 1);
                    gather_engram_row_into(
                        &ee.embedding,
                        idx,
                        &mut dst_next[head * hd..(head + 1) * hd],
                    );
                }
            } else {
                let inv_deg = 1.0 / (picked.len() as f32);
                for &j in &picked {
                    let n_sid = dag.node_ids[j] as i64;
                    for head in 0..ee.heads {
                        let hashed = (cur_sid * ee.coefficients[head][0])
                            ^ (n_sid * ee.coefficients[head][1]);
                        let col = ee.heads + head;
                        let idx =
                            (hashed.rem_euclid(ee.bucket_sizes[col]) + ee.offsets[col]) as usize;
                        let idx = idx.min(ee.table_rows - 1);
                        gather_engram_row_into(&ee.embedding, idx, &mut self.engram_tmp_row[..hd]);
                        let dst_h = &mut dst_next[head * hd..(head + 1) * hd];
                        for (d, &v) in dst_h.iter_mut().zip(self.engram_tmp_row[..hd].iter()) {
                            *d += v * inv_deg;
                        }
                    }
                }
            }
        }

        self.engram_kv_prev.resize(m * 2 * h_dim, 0.0);
        self.engram_kv_next.resize(m * 2 * h_dim, 0.0);
        ee.kv[0].forward(
            arch,
            pool,
            &mut self.gemm,
            &self.engram_mem_prev,
            m,
            &mut self.engram_kv_prev,
        );
        ee.kv[1].forward(
            arch,
            pool,
            &mut self.gemm,
            &self.engram_mem_next,
            m,
            &mut self.engram_kv_next,
        );
    }

    pub(crate) fn run(
        &mut self,
        arch: Arch,
        pool: Option<&HybridSpinPool>,
        dag: &DagGraph,
        user_bitmap: u16,
        enc_ctx: Option<(&[Vec<f32>], usize)>,
        out: &mut NativeDagEncoderOutput,
    ) -> Result<()> {
        let m = dag.len();
        ensure!(m > 0, "DAG 节点数不能为空");
        let max_depth = dag.topo_depth.iter().copied().max().unwrap_or(0) as usize;
        ensure!(
            max_depth < self.rope_max_pos,
            "DAG 拓扑深度 {max_depth} 超出 RoPE 表上限 {}",
            self.rope_max_pos
        );

        let h_dim = self.hidden;
        let heads = self.heads;
        let hd = self.hd;
        let scale = (hd as f32).powf(-0.5);

        self.build_topology(dag);

        // 1. 节点输入嵌入 = syllable_emb + edge_type_emb + span_len_emb + fuzzy_proj(active_bits)
        self.x_buf.resize(m * h_dim, 0.0);
        for i in 0..m {
            let sid = dag.node_ids[i] as usize;
            ensure!(sid < self.syllables, "DAG 音节 ID {sid} 越界");
            let et = (dag.edge_types[i] as usize).min(2);
            let span = dag.node_span_len(i).min(7);
            let dst = &mut self.x_buf[i * h_dim..(i + 1) * h_dim];
            dst.copy_from_slice(&self.syllable_embedding[sid * h_dim..(sid + 1) * h_dim]);
            let e_row = &self.edge_type_emb[et * h_dim..(et + 1) * h_dim];
            let s_row = &self.span_len_emb[span * h_dim..(span + 1) * h_dim];
            for ((d, &ev), &sv) in dst.iter_mut().zip(e_row.iter()).zip(s_row.iter()) {
                *d += ev + sv;
            }
            if user_bitmap != 0 {
                let active = (user_bitmap as i32) & self.syl_applicable_bits[sid];
                if active != 0 {
                    for bit in 0..12usize {
                        if ((active >> bit) & 1) != 0 {
                            let f_row = &self.fuzzy_proj_bh[bit * h_dim..(bit + 1) * h_dim];
                            for (d, &fv) in dst.iter_mut().zip(f_row.iter()) {
                                *d += fv;
                            }
                        }
                    }
                }
            }
        }
        if self.x_lambda.is_some() {
            self.x0_buf.resize(m * h_dim, 0.0);
            self.x0_buf.copy_from_slice(&self.x_buf);
        }

        // 2. 预计算 2g-DAG 编码器 Engram
        let t_eng = profile::start_timer();
        self.precompute_engram(arch, pool, dag);
        profile::record(ProfileBucket::EncEngram, t_eng);

        // 预备工作缓冲
        self.h_buf.resize(m * h_dim, 0.0);
        self.q_heads.resize(heads * m * hd, 0.0);
        self.k_heads.resize(heads * m * hd, 0.0);
        self.v_heads.resize(heads * m * hd, 0.0);
        self.v0_heads.resize(heads * m * hd, 0.0);
        self.attn_out.resize(m * h_dim, 0.0);
        self.proj_buf.resize(m * h_dim, 0.0);
        if self.bias_buf.len() < 4 * m {
            self.bias_buf.resize(4 * m, 0.0);
        }
        let max_ctx_slots = enc_ctx.map_or(0, |(_, s)| s);
        let need_scores = m.max(max_ctx_slots).max(64) * 4;
        if self.scores_buf.len() < need_scores {
            self.scores_buf.resize(need_scores, 0.0);
        }

        // 3. 编码器逐层前向
        for i in 0..self.n_enc {
            if i >= 1
                && let (Some(xl), Some(x0l)) = (self.x_lambda.as_ref(), self.x0_lambda.as_ref())
            {
                blend_x0_residual_simd(arch, &mut self.x_buf, &self.x0_buf, xl[i], x0l[i]);
            }

            if let Some(ref ee) = self.engram
                && i == ee.inject_layer
            {
                let t_e = profile::start_timer();
                self.engram_x_orig.resize(m * h_dim, 0.0);
                self.engram_x_orig.copy_from_slice(&self.x_buf);
                let eng_scale = (h_dim as f32).powf(-0.5);
                fused_engram_gate_add_rows(
                    arch,
                    &self.engram_x_orig,
                    &self.engram_kv_prev,
                    &ee.query_norms[0],
                    &ee.key_norms[0],
                    m,
                    h_dim,
                    self.rms_eps,
                    eng_scale,
                    &mut self.x_buf,
                );
                fused_engram_gate_add_rows(
                    arch,
                    &self.engram_x_orig,
                    &self.engram_kv_next,
                    &ee.query_norms[1],
                    &ee.key_norms[1],
                    m,
                    h_dim,
                    self.rms_eps,
                    eng_scale,
                    &mut self.x_buf,
                );
                profile::record(ProfileBucket::EncEngram, t_e);
            }

            let blk = &self.blocks[i];
            let qkv_stride = if blk.has_gate { 4 * h_dim } else { 3 * h_dim };
            self.qkv_gate_buf.resize(m * qkv_stride, 0.0);
            let t_ql = profile::start_timer();
            blk.qkv_gate.forward_after_layernorm(
                arch,
                pool,
                &mut self.gemm,
                &self.x_buf,
                &blk.norm1.weight,
                &blk.norm1.bias,
                self.norm_eps,
                m,
                &mut self.qkv_gate_buf,
            );
            profile::record(ProfileBucket::EncQLinear, t_ql);

            split_and_rope_dag_qkv_simd(
                arch,
                &self.qkv_gate_buf,
                qkv_stride,
                m,
                heads,
                hd,
                self.qk_norm,
                self.rms_eps,
                &self.rope_cos,
                &self.rope_sin,
                &dag.topo_depth,
                &mut self.q_heads,
                &mut self.k_heads,
                &mut self.v_heads,
            );
            if i == 0 {
                self.v0_heads.copy_from_slice(&self.v_heads);
            } else if let Some(ref alphas) = blk.v_res_alpha {
                blend_v_residual_heads(
                    arch,
                    &mut self.v_heads,
                    &self.v0_heads,
                    alphas,
                    m * hd,
                );
            }

            let t_sdpa = profile::start_timer();
            sdpa_dag_self_multihead(
                arch,
                &self.q_heads,
                &self.k_heads,
                &self.v_heads,
                heads,
                m,
                hd,
                scale,
                &self.rel_ids,
                &blk.rel_bias,
                &dag.edge_types,
                blk.key_edge_bias.as_deref(),
                &mut self.bias_buf,
                &mut self.scores_buf,
                &mut self.attn_out,
            );
            profile::record(ProfileBucket::EncSdpa, t_sdpa);

            if blk.has_gate {
                mul_sigmoid_strided_inplace(
                    arch,
                    &mut self.attn_out,
                    &self.qkv_gate_buf,
                    m,
                    h_dim,
                    qkv_stride,
                    3 * h_dim,
                );
            }
            let t_ql = profile::start_timer();
            blk.out.forward_add(
                arch,
                pool,
                &mut self.gemm,
                &self.attn_out,
                m,
                &mut self.x_buf,
            );
            profile::record(ProfileBucket::EncQLinear, t_ql);

            // 5-tap 稀疏沿边 Graph-Conv5（SIMD 向量化 + 单入度零乘加快路径）
            if let Some(ref conv) = blk.conv {
                self.conv_up_buf.resize(m * 2 * h_dim, 0.0);
                self.conv_glu_buf.resize(m * h_dim, 0.0);
                let t_ql = profile::start_timer();
                conv.up.forward_after_layernorm(
                    arch,
                    pool,
                    &mut self.gemm,
                    &self.x_buf,
                    &conv.norm.weight,
                    &conv.norm.bias,
                    self.norm_eps,
                    m,
                    &mut self.conv_up_buf,
                );
                profile::record(ProfileBucket::EncQLinear, t_ql);

                let t_conv = profile::start_timer();
                glu_rows(arch, &self.conv_up_buf, m, h_dim, &mut self.conv_glu_buf);

                self.conv_zm1.resize(m * h_dim, 0.0);
                self.conv_zm2.resize(m * h_dim, 0.0);
                self.conv_zp1.resize(m * h_dim, 0.0);
                self.conv_zp2.resize(m * h_dim, 0.0);
                self.conv_mixed.resize(m * h_dim, 0.0);

                agg_dag_sparse_simd(
                    arch,
                    &self.prev_offsets,
                    &self.prev_edges,
                    &self.conv_glu_buf,
                    conv.edge_type_w,
                    &dag.edge_types,
                    m,
                    h_dim,
                    &mut self.conv_zm1,
                );
                agg_dag_sparse_simd(
                    arch,
                    &self.prev_offsets,
                    &self.prev_edges,
                    &self.conv_zm1,
                    conv.edge_type_w,
                    &dag.edge_types,
                    m,
                    h_dim,
                    &mut self.conv_zm2,
                );
                agg_dag_sparse_simd(
                    arch,
                    &self.next_offsets,
                    &self.next_edges,
                    &self.conv_glu_buf,
                    conv.edge_type_w,
                    &dag.edge_types,
                    m,
                    h_dim,
                    &mut self.conv_zp1,
                );
                agg_dag_sparse_simd(
                    arch,
                    &self.next_offsets,
                    &self.next_edges,
                    &self.conv_zp1,
                    conv.edge_type_w,
                    &dag.edge_types,
                    m,
                    h_dim,
                    &mut self.conv_zp2,
                );
                graph_conv5_mix_silu_simd(
                    arch,
                    &self.conv_zm2,
                    &self.conv_zm1,
                    &self.conv_glu_buf,
                    &self.conv_zp1,
                    &self.conv_zp2,
                    &conv.dw_w,
                    &conv.dw_b,
                    m,
                    h_dim,
                    &mut self.conv_mixed,
                );
                profile::record(ProfileBucket::EncConv, t_conv);

                let t_ql = profile::start_timer();
                conv.down.forward_add(
                    arch,
                    pool,
                    &mut self.gemm,
                    &self.conv_mixed,
                    m,
                    &mut self.x_buf,
                );
                profile::record(ProfileBucket::EncQLinear, t_ql);
            }

            // SwiGLU FFN
            self.ffn_gu_buf.resize(m * 2 * blk.ffn_dim, 0.0);
            self.ffn_act_buf.resize(m * blk.ffn_dim, 0.0);
            let t_ql = profile::start_timer();
            blk.ffn_gate_up.forward_swiglu_after_layernorm(
                arch,
                pool,
                &mut self.gemm,
                &self.x_buf,
                &blk.norm2.weight,
                &blk.norm2.bias,
                self.norm_eps,
                m,
                blk.ffn_dim,
                &mut self.ffn_gu_buf,
                &mut self.ffn_act_buf,
            );
            blk.ffn_down.forward_add(
                arch,
                pool,
                &mut self.gemm,
                &self.ffn_act_buf,
                m,
                &mut self.x_buf,
            );
            profile::record(ProfileBucket::EncQLinear, t_ql);

            // 编码端前文跨注意力（仅当存在真实前文 token 即 ctx_slots > 1 时执行，0-ctx 零扰动旁路）
            if let Some((ctx_idx, ref inj)) = blk.ctx_inj
                && let Some((ctx_kvs, ctx_slots)) = enc_ctx
                && ctx_slots > 1
            {
                let t_ci = profile::start_timer();
                inj.q_proj.forward_after_layernorm(
                    arch,
                    pool,
                    &mut self.gemm,
                    &self.x_buf,
                    &inj.norm_q.weight,
                    &inj.norm_q.bias,
                    self.norm_eps,
                    m,
                    &mut self.proj_buf,
                );
                sdpa_multihead_shared_kv(
                    arch,
                    &self.proj_buf,
                    hd,
                    h_dim,
                    m,
                    &ctx_kvs[2 * ctx_idx],
                    &ctx_kvs[2 * ctx_idx + 1],
                    heads,
                    ctx_slots,
                    hd,
                    scale,
                    &mut self.scores_buf,
                    &mut self.attn_out,
                );
                inj.out_proj.forward_add(
                    arch,
                    pool,
                    &mut self.gemm,
                    &self.attn_out,
                    m,
                    &mut self.x_buf,
                );
                profile::record(ProfileBucket::EncCtxInj, t_ci);
            }

            if self.layer_mix.is_some() {
                self.layer_outs[i].resize(m * h_dim, 0.0);
                self.layer_outs[i].copy_from_slice(&self.x_buf);
            }
        }

        // 4. 编码器收尾：enc_top + source_states + per-decoder cross_kv + 选路键预计算 + 前沿打分预计算
        out.m = m;
        out.enc_top.resize(m * h_dim, 0.0);
        layer_norm_rows(
            arch,
            &self.x_buf,
            &self.encoder_norm.weight,
            &self.encoder_norm.bias,
            m,
            h_dim,
            self.norm_eps,
            &mut out.enc_top,
        );

        out.source_states.resize(m * h_dim, 0.0);
        self.kv_buf.resize(m * 2 * h_dim, 0.0);
        if let Some(ref mix) = self.layer_mix {
            self.mix_buf.resize(m * h_dim, 0.0);
            weighted_sum_layers_simd(arch, &self.layer_outs, &mix.aligned_weights, &mut self.mix_buf);
            layer_norm_rows(
                arch,
                &self.mix_buf,
                &self.encoder_norm.weight,
                &self.encoder_norm.bias,
                m,
                h_dim,
                self.norm_eps,
                &mut out.source_states,
            );
            for j in 0..self.n_dec {
                weighted_sum_layers_simd(
                    arch,
                    &self.layer_outs,
                    &mix.decoder_weights[j],
                    &mut self.mix_buf,
                );
                let t_ql = profile::start_timer();
                self.cross_kv_projs[j].forward_after_layernorm(
                    arch,
                    pool,
                    &mut self.gemm,
                    &self.mix_buf,
                    &self.encoder_norm.weight,
                    &self.encoder_norm.bias,
                    self.norm_eps,
                    m,
                    &mut self.kv_buf,
                );
                profile::record(ProfileBucket::EncQLinear, t_ql);
                out.cross_k[j].resize(heads * m * hd, 0.0);
                out.cross_v[j].resize(heads * m * hd, 0.0);
                split_and_rope_dag_cross_kv_simd(
                    arch,
                    &self.kv_buf,
                    m,
                    heads,
                    hd,
                    self.qk_norm,
                    self.rms_eps,
                    &self.rope_cos,
                    &self.rope_sin,
                    &dag.topo_depth,
                    &mut out.cross_k[j],
                    &mut out.cross_v[j],
                );
            }
        } else {
            out.source_states.copy_from_slice(&out.enc_top);
            for j in 0..self.n_dec {
                let t_ql = profile::start_timer();
                self.cross_kv_projs[j].forward(
                    arch,
                    pool,
                    &mut self.gemm,
                    &out.enc_top,
                    m,
                    &mut self.kv_buf,
                );
                profile::record(ProfileBucket::EncQLinear, t_ql);
                out.cross_k[j].resize(heads * m * hd, 0.0);
                out.cross_v[j].resize(heads * m * hd, 0.0);
                split_and_rope_dag_cross_kv_simd(
                    arch,
                    &self.kv_buf,
                    m,
                    heads,
                    hd,
                    self.qk_norm,
                    self.rms_eps,
                    &self.rope_cos,
                    &self.rope_sin,
                    &dag.topo_depth,
                    &mut out.cross_k[j],
                    &mut out.cross_v[j],
                );
            }
        }

        // 一次性预计算 EdgeRouterHead 键向量（预乘 1 / sqrt(hidden)）
        out.router_k_scaled.resize(m * h_dim, 0.0);
        let t_ql = profile::start_timer();
        self.router_k_proj.forward_after_layernorm(
            arch,
            pool,
            &mut self.gemm,
            &out.enc_top,
            &self.router_k_norm.weight,
            &self.router_k_norm.bias,
            self.norm_eps,
            m,
            &mut out.router_k_scaled,
        );
        profile::record(ProfileBucket::EncQLinear, t_ql);
        let r_scale = (h_dim as f32).powf(-0.5);
        scale_slice_simd(arch, &mut out.router_k_scaled, r_scale);

        // 一次性预计算 frontier_score(source_states)
        out.frontier_node_scores.resize(m, 0.0);
        if let Some(ref fsw) = self.frontier_score_w {
            dot_f32_rows_vec_simd(
                arch,
                &out.source_states,
                fsw,
                m,
                h_dim,
                &mut out.frontier_node_scores,
            );
        } else {
            out.frontier_node_scores.fill(0.0);
        }

        Ok(())
    }
}

// ============================================================================
// V2.1 DAG 解码器（NativeDagDecoder：late_fusion）
// ============================================================================

struct DagDualModalEngram {
    inject_layer: usize,
    embedding: EngramTable,
    table_rows: usize,
    head_dim: usize,
    heads: usize,
    branch_dim: usize,
    bucket_sizes: Vec<i64>,
    offsets: Vec<i64>,
    coefficients: Vec<[i64; 2]>,
    hanzi_kv: QLinear,
    hanzi_query_norm: Vec<f32>,
    hanzi_key_norm: Vec<f32>,
    cross_kv: QLinear,
    cross_query_norm: Vec<f32>,
    cross_key_norm: Vec<f32>,
    skip_abbr: bool,
    abbr_start_id: usize,
}

struct DagDecoderBlock {
    norm1: LayerNormParams,
    sa_qkv_gate: QLinear,
    has_sa_gate: bool,
    v_res_alpha: Option<Vec<f32>>,
    sa_out: QLinear,
    norm_cross: LayerNormParams,
    ca_q_gate: QLinear,
    has_ca_gate: bool,
    ca_out: QLinear,
    cursor_rel_bias: Option<Vec<f32>>,
    norm2: LayerNormParams,
    ffn_gate_up: QLinear,
    ffn_down: QLinear,
    ffn_dim: usize,
    ctx_inj: Option<(usize, CtxInjector)>,
}

enum LateFusionWeights {
    SwiGlu {
        norm_h: LayerNormParams,
        norm_e: LayerNormParams,
        gate_up: QLinear,
        down: QLinear,
        ffn_dim: usize,
    },
    Mlp {
        norm_h: LayerNormParams,
        norm_e: LayerNormParams,
        fc1: QLinear,
        fc2: QLinear,
    },
}

/// 纯 Rust SIMD V2.1 DAG 增量解码器（`late_fusion` 架构）。
pub(crate) struct NativeDagDecoder {
    hidden: usize,
    heads: usize,
    hd: usize,
    qk_norm: bool,
    norm_eps: f32,
    rms_eps: f32,
    n_dec: usize,
    rope_cos: Vec<f32>,
    rope_sin: Vec<f32>,
    rope_max_pos: usize,
    frontier_in: Option<Arc<QLinear>>,
    frontier_attn_pool: bool,
    engram: Option<Arc<DagDualModalEngram>>,
    blocks: Arc<Vec<DagDecoderBlock>>,
    router_q_norm: LayerNormParams,
    router_q_proj: Arc<QLinear>,
    edge_logit_softcap: f32,
    late_fusion: Arc<LateFusionWeights>,
    decoder_norm: LayerNormParams,
    sae_patch: Option<Arc<SaePatchSet>>,
    // 复用工作缓冲
    x_buf: Vec<f32>,
    frontier_raw: Vec<f32>,
    frontier_proj: Vec<f32>,
    sa_qkv_gate_buf: Vec<f32>,
    ca_q_gate_buf: Vec<f32>,
    attn_out: Vec<f32>,
    proj_buf: Vec<f32>,
    v0_buf: Vec<f32>,
    ffn_gu_buf: Vec<f32>,
    ffn_act_buf: Vec<f32>,
    bias_buf: Vec<f32>,
    scores_buf: Vec<f32>,
    hz_mem: Vec<f32>,
    hz_kv: Vec<f32>,
    router_q_buf: Vec<f32>,
    router_branch_bis: Vec<usize>,
    router_lp_offsets: Vec<usize>,
    router_lps_flat: Vec<f32>,
    router_cur_cursor: Vec<usize>,
    cm_active_pairs: Vec<usize>,
    // 选路后按 (beam, edge) 对展开的缓冲
    pair_x: Vec<f32>,
    pair_cm_mem: Vec<f32>,
    pair_cm_kv: Vec<f32>,
    pair_norm_h: Vec<f32>,
    pair_norm_e: Vec<f32>,
    pair_cat: Vec<f32>,
    pair_lf_mid: Vec<f32>,
    pair_lf_act: Vec<f32>,
    pair_feats: Vec<f32>,
    gemm: GemmScratch,
}

impl NativeDagDecoder {
    pub(crate) fn from_safetensors(
        st: &SafeTensorsFile<'_>,
        arch: &OmpV2Arch,
        engram_spec: &EngramSpec,
        ctx_spec: Option<&ContextSpec>,
        max_beam: usize,
        num_shards: usize,
    ) -> Result<Self> {
        with_int8_gemm_executor(|exec| {
            let gemm = GemmScratch::new();
            let hidden = arch.hidden;
            let heads = arch.decoder.heads;
            let hd = hidden / heads;
            let n_dec = arch.decoder.layers;
            let norm_eps = if arch.norm_eps.is_finite() && arch.norm_eps > 0.0 {
                arch.norm_eps
            } else {
                LN_EPS
            };
            let rms_eps = if arch.rms_eps.is_finite() && arch.rms_eps > 0.0 {
                arch.rms_eps
            } else {
                RMS_EPS
            };
            let max_nodes = arch.max_dag_nodes.max(arch.max_length).max(96);
            let rope_max_pos = max_nodes.max(256) + 2;
            let (rope_cos, rope_sin) = build_rope_tables(hd, arch.rope_base, rope_max_pos);

            let frontier_in = if arch.decoder.frontier_pool {
                Some(st.get_qlinear("dec.frontier_in", hidden, hidden, exec, num_shards)?)
            } else {
                None
            };

            let engram = if arch.decoder.engram_layer >= 0 {
                let embedding = st.get_engram_table("dec.engram.table")?;
                let table_rows = embedding.rows();
                let head_dim = embedding.head_dim();
                let e_heads = arch.decoder.engram_heads;
                let branch_dim = e_heads * head_dim;
                let hz_k_raw = st.get_raw_qlinear("dec.engram.hanzi_key", branch_dim, hidden)?;
                let hz_v_raw = st.get_raw_qlinear("dec.engram.hanzi_value", branch_dim, hidden)?;
                let cm_k_raw = st.get_raw_qlinear("dec.engram.cross_key", branch_dim, hidden)?;
                let cm_v_raw = st.get_raw_qlinear("dec.engram.cross_value", branch_dim, hidden)?;
                let coeffs: Vec<[i64; 2]> = engram_spec
                    .coefficients
                    .iter()
                    .take(e_heads)
                    .map(|row| [row[0], row[1]])
                    .collect();
                let abbr_start_id = arch
                    .base_syllable_vocab_size
                    .unwrap_or(arch.syllable_vocab_size);
                Some(DagDualModalEngram {
                    inject_layer: arch.decoder.engram_layer as usize,
                    embedding,
                    table_rows,
                    head_dim,
                    heads: e_heads,
                    branch_dim,
                    bucket_sizes: engram_spec.bucket_sizes.clone(),
                    offsets: engram_spec.offsets.clone(),
                    coefficients: coeffs,
                    hanzi_kv: RawQLinear::fuse_vertical(hz_k_raw, hz_v_raw)?
                        .into_packed(exec, num_shards)?,
                    hanzi_query_norm: st.get_f32("dec.engram.hanzi_query_norm.weight", &[hidden])?,
                    hanzi_key_norm: st.get_f32("dec.engram.hanzi_key_norm.weight", &[hidden])?,
                    cross_kv: RawQLinear::fuse_vertical(cm_k_raw, cm_v_raw)?
                        .into_packed(exec, num_shards)?,
                    cross_query_norm: st.get_f32("dec.engram.cross_query_norm.weight", &[hidden])?,
                    cross_key_norm: st.get_f32("dec.engram.cross_key_norm.weight", &[hidden])?,
                    skip_abbr: arch.decoder.engram_skip_abbr,
                    abbr_start_id,
                })
            } else {
                None
            };

            let mut dec_ctx_idx_map: HashMap<usize, usize> = HashMap::new();
            if let Some(cs) = ctx_spec {
                for (idx, &l) in cs.dec_ctx_layers.iter().enumerate() {
                    dec_ctx_idx_map.insert(l, idx);
                }
            }

            let mut blocks = Vec::with_capacity(n_dec);
            let mut max_ffn = 0usize;
            for j in 0..n_dec {
                let pfx = format!("dec.layers.{j}");
                let v_res_alpha =
                    st.get_opt_f32(&format!("{pfx}.self_attn.v_res_alpha"), &[heads])?;
                let has_sa_gate = st.has_linear(&format!("{pfx}.self_attn.gate"));
                let sa_qkv_raw =
                    st.get_raw_qlinear(&format!("{pfx}.self_attn.qkv"), hidden, 3 * hidden)?;
                let sa_qkv_gate = if has_sa_gate {
                    let gate_raw =
                        st.get_raw_qlinear(&format!("{pfx}.self_attn.gate"), hidden, hidden)?;
                    RawQLinear::fuse_vertical(sa_qkv_raw, gate_raw)?
                        .into_packed(exec, num_shards)?
                } else {
                    sa_qkv_raw.into_packed(exec, num_shards)?
                };

                let has_ca_gate = st.has_linear(&format!("{pfx}.cross_attn.gate"));
                let ca_q_raw =
                    st.get_raw_qlinear(&format!("{pfx}.cross_attn.q"), hidden, hidden)?;
                let ca_q_gate = if has_ca_gate {
                    let gate_raw =
                        st.get_raw_qlinear(&format!("{pfx}.cross_attn.gate"), hidden, hidden)?;
                    RawQLinear::fuse_vertical(ca_q_raw, gate_raw)?.into_packed(exec, num_shards)?
                } else {
                    ca_q_raw.into_packed(exec, num_shards)?
                };

                let cursor_rel_bias = if arch.decoder.cursor_rel_bias {
                    Some(st.get_f32(&format!("{pfx}.cross_attn.cursor_rel_bias"), &[4, heads])?)
                } else {
                    None
                };

                let gu_out = st.linear_out_dim(&format!("{pfx}.ffn.gate_up"))?;
                let ffn_dim = gu_out / 2;
                max_ffn = max_ffn.max(ffn_dim);

                let ctx_inj = if let Some(&ctx_idx) = dec_ctx_idx_map.get(&j) {
                    let ipfx = format!("dec.ctx_inj.{j}");
                    let mut out_proj = st.get_qlinear(
                        &format!("{ipfx}.out_proj"),
                        hidden,
                        hidden,
                        exec,
                        num_shards,
                    )?;
                    if let Some(gv) = st.get_opt_f32(&format!("{ipfx}.ctx_gate"), &[hidden])? {
                        out_proj.fold_output_gate(&gv)?;
                    }
                    Some((
                        ctx_idx,
                        CtxInjector {
                            norm_q: LayerNormParams::load_st(st, &format!("{ipfx}.norm_q"), hidden)?,
                            q_proj: st.get_qlinear(
                                &format!("{ipfx}.q_proj"),
                                hidden,
                                hidden,
                                exec,
                                num_shards,
                            )?,
                            out_proj,
                        },
                    ))
                } else {
                    None
                };

                blocks.push(DagDecoderBlock {
                    norm1: LayerNormParams::load_st(st, &format!("{pfx}.norm1"), hidden)?,
                    sa_qkv_gate,
                    has_sa_gate,
                    v_res_alpha,
                    sa_out: st.get_qlinear(
                        &format!("{pfx}.self_attn.out"),
                        hidden,
                        hidden,
                        exec,
                        num_shards,
                    )?,
                    norm_cross: LayerNormParams::load_st(st, &format!("{pfx}.norm_ca"), hidden)?,
                    ca_q_gate,
                    has_ca_gate,
                    ca_out: st.get_qlinear(
                        &format!("{pfx}.cross_attn.out"),
                        hidden,
                        hidden,
                        exec,
                        num_shards,
                    )?,
                    cursor_rel_bias,
                    norm2: LayerNormParams::load_st(st, &format!("{pfx}.norm2"), hidden)?,
                    ffn_gate_up: st.get_qlinear(
                        &format!("{pfx}.ffn.gate_up"),
                        hidden,
                        2 * ffn_dim,
                        exec,
                        num_shards,
                    )?,
                    ffn_down: st.get_qlinear(
                        &format!("{pfx}.ffn.down"),
                        ffn_dim,
                        hidden,
                        exec,
                        num_shards,
                    )?,
                    ffn_dim,
                    ctx_inj,
                });
            }

            let router_q_norm = LayerNormParams::load_st(st, "dec.edge_router.q_norm", hidden)?;
            let router_q_proj =
                st.get_qlinear("dec.edge_router.q_proj", hidden, hidden, exec, num_shards)?;

            let lf_norm_h = LayerNormParams::load_st(st, "dec.late_fusion.norm_h", hidden)?;
            let lf_norm_e = LayerNormParams::load_st(st, "dec.late_fusion.norm_e", hidden)?;
            let late_fusion = if arch.decoder.swiglu_late_fusion {
                let gu_out = st.linear_out_dim("dec.late_fusion.gate_up")?;
                let lf_ffn = gu_out / 2;
                LateFusionWeights::SwiGlu {
                    norm_h: lf_norm_h,
                    norm_e: lf_norm_e,
                    gate_up: st.get_qlinear(
                        "dec.late_fusion.gate_up",
                        2 * hidden,
                        2 * lf_ffn,
                        exec,
                        num_shards,
                    )?,
                    down: st.get_qlinear("dec.late_fusion.down", lf_ffn, hidden, exec, num_shards)?,
                    ffn_dim: lf_ffn,
                }
            } else {
                LateFusionWeights::Mlp {
                    norm_h: lf_norm_h,
                    norm_e: lf_norm_e,
                    fc1: st.get_qlinear("dec.late_fusion.fc1", 2 * hidden, hidden, exec, num_shards)?,
                    fc2: st.get_qlinear("dec.late_fusion.fc2", hidden, hidden, exec, num_shards)?,
                }
            };

            let decoder_norm = LayerNormParams::load_st(st, "dec.final_norm", hidden)?;
            let cap = max_beam.max(6);
            let engram_branch = engram.as_ref().map_or(0, |e| e.branch_dim);

            Ok(Self {
                hidden,
                heads,
                hd,
                qk_norm: arch.decoder.qk_norm,
                norm_eps,
                rms_eps,
                n_dec,
                rope_cos,
                rope_sin,
                rope_max_pos,
                frontier_in: frontier_in.map(Arc::new),
                frontier_attn_pool: arch.decoder.frontier_attn_pool,
                engram: engram.map(Arc::new),
                blocks: Arc::new(blocks),
                router_q_norm,
                router_q_proj: Arc::new(router_q_proj),
                edge_logit_softcap: arch.decoder.edge_logit_softcap,
                late_fusion: Arc::new(late_fusion),
                decoder_norm,
                sae_patch: None,
                x_buf: Vec::with_capacity(cap * hidden),
                frontier_raw: Vec::with_capacity(cap * hidden),
                frontier_proj: Vec::with_capacity(cap * hidden),
                sa_qkv_gate_buf: Vec::with_capacity(cap * 4 * hidden),
                ca_q_gate_buf: Vec::with_capacity(cap * 2 * hidden),
                attn_out: Vec::with_capacity(cap * hidden),
                proj_buf: Vec::with_capacity(cap * hidden),
                v0_buf: Vec::with_capacity(cap * hidden),
                ffn_gu_buf: Vec::with_capacity(cap * 2 * max_ffn),
                ffn_act_buf: Vec::with_capacity(cap * max_ffn),
                bias_buf: vec![0.0f32; max_nodes * 4],
                scores_buf: vec![0.0f32; max_nodes.max(128) * cap.max(4)],
                hz_mem: Vec::with_capacity(cap * engram_branch),
                hz_kv: Vec::with_capacity(cap * 2 * hidden),
                router_q_buf: Vec::with_capacity(cap * hidden),
                router_branch_bis: Vec::with_capacity(cap),
                router_lp_offsets: Vec::with_capacity(cap),
                router_lps_flat: Vec::with_capacity(cap * 4),
                router_cur_cursor: Vec::with_capacity(cap),
                cm_active_pairs: Vec::with_capacity(cap * 4),
                pair_x: Vec::with_capacity(cap * 4 * hidden),
                pair_cm_mem: Vec::with_capacity(cap * 4 * engram_branch),
                pair_cm_kv: Vec::with_capacity(cap * 4 * 2 * hidden),
                pair_norm_h: Vec::with_capacity(cap * 4 * hidden),
                pair_norm_e: Vec::with_capacity(cap * 4 * hidden),
                pair_cat: Vec::with_capacity(cap * 4 * 2 * hidden),
                pair_lf_mid: Vec::with_capacity(cap * 4 * 4 * hidden),
                pair_lf_act: Vec::with_capacity(cap * 4 * 2 * hidden),
                pair_feats: Vec::with_capacity(cap * 4 * hidden),
                gemm,
            })
        })
    }

    pub(crate) fn set_sae_patch(&mut self, patch: Option<Arc<SaePatchSet>>) {
        self.sae_patch = patch;
    }

    pub(crate) fn heads(&self) -> usize {
        self.heads
    }

    pub(crate) fn hd(&self) -> usize {
        self.hd
    }

    /// 共享全部只读权重并分配独立工作缓冲，供离线多线程并发推理零副本复用权重。
    pub(crate) fn fork_shared(&self) -> Self {
        let hidden = self.hidden;
        let cap = (self.x_buf.capacity() / hidden.max(1)).max(6);
        let engram_branch = self.engram.as_ref().map_or(0, |e| e.branch_dim);
        Self {
            hidden: self.hidden,
            heads: self.heads,
            hd: self.hd,
            qk_norm: self.qk_norm,
            norm_eps: self.norm_eps,
            rms_eps: self.rms_eps,
            n_dec: self.n_dec,
            rope_cos: self.rope_cos.clone(),
            rope_sin: self.rope_sin.clone(),
            rope_max_pos: self.rope_max_pos,
            frontier_in: self.frontier_in.as_ref().map(Arc::clone),
            frontier_attn_pool: self.frontier_attn_pool,
            engram: self.engram.as_ref().map(Arc::clone),
            blocks: Arc::clone(&self.blocks),
            router_q_norm: self.router_q_norm.clone(),
            router_q_proj: Arc::clone(&self.router_q_proj),
            edge_logit_softcap: self.edge_logit_softcap,
            late_fusion: Arc::clone(&self.late_fusion),
            decoder_norm: self.decoder_norm.clone(),
            sae_patch: self.sae_patch.clone(),
            x_buf: Vec::with_capacity(cap * hidden),
            frontier_raw: Vec::with_capacity(cap * hidden),
            frontier_proj: Vec::with_capacity(cap * hidden),
            sa_qkv_gate_buf: Vec::with_capacity(cap * 4 * hidden),
            ca_q_gate_buf: Vec::with_capacity(cap * 2 * hidden),
            attn_out: Vec::with_capacity(cap * hidden),
            proj_buf: Vec::with_capacity(cap * hidden),
            v0_buf: Vec::with_capacity(cap * hidden),
            ffn_gu_buf: Vec::with_capacity(self.ffn_gu_buf.capacity()),
            ffn_act_buf: Vec::with_capacity(self.ffn_act_buf.capacity()),
            bias_buf: vec![0.0f32; self.bias_buf.len()],
            scores_buf: vec![0.0f32; self.scores_buf.len()],
            hz_mem: Vec::with_capacity(cap * engram_branch),
            hz_kv: Vec::with_capacity(cap * 2 * hidden),
            router_q_buf: Vec::with_capacity(cap * hidden),
            router_branch_bis: Vec::with_capacity(cap),
            router_lp_offsets: Vec::with_capacity(cap),
            router_lps_flat: Vec::with_capacity(cap * 4),
            router_cur_cursor: Vec::with_capacity(cap),
            cm_active_pairs: Vec::with_capacity(cap * 4),
            pair_x: Vec::with_capacity(cap * 4 * hidden),
            pair_cm_mem: Vec::with_capacity(cap * 4 * engram_branch),
            pair_cm_kv: Vec::with_capacity(cap * 4 * 2 * hidden),
            pair_norm_h: Vec::with_capacity(cap * 4 * hidden),
            pair_norm_e: Vec::with_capacity(cap * 4 * hidden),
            pair_cat: Vec::with_capacity(cap * 4 * 2 * hidden),
            pair_lf_mid: Vec::with_capacity(cap * 4 * 4 * hidden),
            pair_lf_act: Vec::with_capacity(cap * 4 * 2 * hidden),
            pair_feats: Vec::with_capacity(cap * 4 * hidden),
            gemm: GemmScratch::new(),
        }
    }

    pub(crate) fn clear_scratch_zeroize(&mut self) {
        self.x_buf.zeroize();
        self.frontier_raw.zeroize();
        self.frontier_proj.zeroize();
        self.sa_qkv_gate_buf.zeroize();
        self.ca_q_gate_buf.zeroize();
        self.attn_out.zeroize();
        self.proj_buf.zeroize();
        self.v0_buf.zeroize();
        self.ffn_gu_buf.zeroize();
        self.ffn_act_buf.zeroize();
        self.bias_buf.zeroize();
        self.scores_buf.zeroize();
        self.hz_mem.zeroize();
        self.hz_kv.zeroize();
        self.router_q_buf.zeroize();
        self.router_lps_flat.zeroize();
        self.pair_x.zeroize();
        self.pair_cm_mem.zeroize();
        self.pair_cm_kv.zeroize();
        self.pair_norm_h.zeroize();
        self.pair_norm_e.zeroize();
        self.pair_cat.zeroize();
        self.pair_lf_mid.zeroize();
        self.pair_lf_act.zeroize();
        self.pair_feats.zeroize();
        self.gemm.zeroize_buffers();
    }

    /// 执行单步 Decoder 主干前向（仅按活跃束数 `width` 跑 1 次，产物保留在 `self.x_buf`）。
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn run_backbone_step(
        &mut self,
        arch: Arch,
        pool: Option<&HybridSpinPool>,
        prev_tokens: &[usize],
        prev2_tokens: &[usize],
        cursor_positions: &[usize],
        q_positions: &[usize],
        out_edges: &[&[usize]],
        step: usize,
        shared_prefix_len: usize,
        dag: &DagGraph,
        lm_head: &LmHead,
        enc: &NativeDagEncoderOutput,
        dec_ctx: Option<(&[Vec<f32>], usize)>,
        cache: &mut NativeDecoderCache,
    ) -> Result<()> {
        let width = prev_tokens.len();
        let h_dim = self.hidden;
        let heads = self.heads;
        let hd = self.hd;
        let half = hd / 2;
        let scale = (hd as f32).powf(-0.5);
        let m = enc.m;
        ensure!(
            step < self.rope_max_pos,
            "DAG 解码步数 {step} 超出 RoPE 表上限 {}",
            self.rope_max_pos
        );
        cache.ensure_beam_capacity(width);
        cache.ensure_len_capacity(step + 1);

        // 1. 构造 Decoder L0 输入：tok_emb + frontier_in(frontier_pool)
        self.x_buf.resize(width * h_dim, 0.0);
        for (b, &tok) in prev_tokens.iter().enumerate() {
            let src = &lm_head.weights[tok * h_dim..(tok + 1) * h_dim];
            self.x_buf[b * h_dim..(b + 1) * h_dim].copy_from_slice(src);
        }
        if let Some(ref f_in) = self.frontier_in {
            self.frontier_raw.resize(width * h_dim, 0.0);
            self.frontier_proj.resize(width * h_dim, 0.0);
            for (b, oe) in out_edges.iter().enumerate() {
                let dst = &mut self.frontier_raw[b * h_dim..(b + 1) * h_dim];
                dst.fill(0.0);
                if oe.is_empty() {
                    continue;
                }
                if oe.len() == 1 {
                    let ni = oe[0];
                    dst.copy_from_slice(&enc.source_states[ni * h_dim..(ni + 1) * h_dim]);
                } else if self.frontier_attn_pool {
                    let mut max_s = f32::NEG_INFINITY;
                    for &ni in *oe {
                        max_s = max_s.max(enc.frontier_node_scores[ni]);
                    }
                    let mut sum_e = 0.0f32;
                    for &ni in *oe {
                        sum_e += (enc.frontier_node_scores[ni] - max_s).exp();
                    }
                    let inv = 1.0 / sum_e.max(1e-12);
                    for &ni in *oe {
                        let w = (enc.frontier_node_scores[ni] - max_s).exp() * inv;
                        let s_row = &enc.source_states[ni * h_dim..(ni + 1) * h_dim];
                        for (d, &sv) in dst.iter_mut().zip(s_row.iter()) {
                            *d += w * sv;
                        }
                    }
                } else {
                    let inv = 1.0 / (oe.len() as f32);
                    for &ni in *oe {
                        let s_row = &enc.source_states[ni * h_dim..(ni + 1) * h_dim];
                        for (d, &sv) in dst.iter_mut().zip(s_row.iter()) {
                            *d += inv * sv;
                        }
                    }
                }
            }
            let t_ql = profile::start_timer();
            f_in.forward_add(
                arch,
                pool,
                &mut self.gemm,
                &self.frontier_raw,
                width,
                &mut self.x_buf,
            );
            profile::record(ProfileBucket::DecQLinear, t_ql);
        }

        // 2. 预计算选路前纯汉字 2-gram Engram 记忆（仅在 step > 0 时有效；step == 0 全部 prev_tok == 1 门控为 0）
        let has_active_hz = step > 0 && prev_tokens.iter().any(|&t| t > 1);
        if has_active_hz
            && let Some(ref eng) = self.engram
        {
            let t_eng = profile::start_timer();
            let branch = eng.branch_dim;
            let ehd = eng.head_dim;
            self.hz_mem.resize(width * branch, 0.0);
            for b in 0..width {
                let t1 = prev_tokens[b] as i64;
                let t2 = prev2_tokens[b] as i64;
                for head in 0..eng.heads {
                    let hashed =
                        (t1 * eng.coefficients[head][0]) ^ (t2 * eng.coefficients[head][1]);
                    let col = head;
                    let idx =
                        (hashed.rem_euclid(eng.bucket_sizes[col]) + eng.offsets[col]) as usize;
                    let idx = idx.min(eng.table_rows - 1);
                    gather_engram_row_into(
                        &eng.embedding,
                        idx,
                        &mut self.hz_mem[b * branch + head * ehd..b * branch + (head + 1) * ehd],
                    );
                }
            }
            self.hz_kv.resize(width * 2 * h_dim, 0.0);
            eng.hanzi_kv.forward(
                arch,
                pool,
                &mut self.gemm,
                &self.hz_mem,
                width,
                &mut self.hz_kv,
            );
            profile::record(ProfileBucket::DecEngram, t_eng);
        }

        self.attn_out.resize(width * h_dim, 0.0);
        self.proj_buf.resize(width * h_dim, 0.0);
        self.v0_buf.resize(width * h_dim, 0.0);
        if self.bias_buf.len() < 4 * m {
            self.bias_buf.resize(4 * m, 0.0);
        }
        let max_ctx_slots = dec_ctx.map_or(0, |(_, s)| s);
        let need_scores = (step + 1).max(m).max(max_ctx_slots).max(64) * width.max(4);
        if self.scores_buf.len() < need_scores {
            self.scores_buf.resize(need_scores, 0.0);
        }

        let cos_step = &self.rope_cos[step * half..(step + 1) * half];
        let sin_step = &self.rope_sin[step * half..(step + 1) * half];

        // 3. 逐层解码器前向
        for j in 0..self.n_dec {
            if has_active_hz
                && let Some(ref eng) = self.engram
                && j == eng.inject_layer
            {
                let t_eng = profile::start_timer();
                let eng_scale = (h_dim as f32).powf(-0.5);
                // 仅对 prev_tokens[b] > 1 的束施加纯汉字 Engram 残差
                for (b, &prev_tok) in prev_tokens.iter().enumerate().take(width) {
                    if prev_tok > 1 {
                        let mut x_orig = [0.0f32; 1024];
                        let xq = &mut x_orig[..h_dim];
                        xq.copy_from_slice(&self.x_buf[b * h_dim..(b + 1) * h_dim]);
                        fused_engram_gate_add_rows(
                            arch,
                            xq,
                            &self.hz_kv[b * 2 * h_dim..(b + 1) * 2 * h_dim],
                            &eng.hanzi_query_norm,
                            &eng.hanzi_key_norm,
                            1,
                            h_dim,
                            self.rms_eps,
                            eng_scale,
                            &mut self.x_buf[b * h_dim..(b + 1) * h_dim],
                        );
                    }
                }
                profile::record(ProfileBucket::DecEngram, t_eng);
            }

            let blk = &self.blocks[j];
            let sa_stride = if blk.has_sa_gate { 4 * h_dim } else { 3 * h_dim };
            self.sa_qkv_gate_buf.resize(width * sa_stride, 0.0);
            let t_ql = profile::start_timer();
            blk.sa_qkv_gate.forward_after_layernorm(
                arch,
                pool,
                &mut self.gemm,
                &self.x_buf,
                &blk.norm1.weight,
                &blk.norm1.bias,
                self.norm_eps,
                width,
                &mut self.sa_qkv_gate_buf,
            );
            profile::record(ProfileBucket::DecQLinear, t_ql);

            if j == 0 {
                for b in 0..width {
                    let row = &self.sa_qkv_gate_buf[b * sa_stride..(b + 1) * sa_stride];
                    self.v0_buf[b * h_dim..(b + 1) * h_dim]
                        .copy_from_slice(&row[2 * h_dim..3 * h_dim]);
                }
            }

            let t_sdpa = profile::start_timer();
            let (k_layer, v_layer, max_len) = cache.layer_slices_mut(j);
            sdpa_decoder_self_all_heads(
                arch,
                &self.sa_qkv_gate_buf,
                sa_stride,
                width,
                heads,
                hd,
                max_len,
                step,
                shared_prefix_len,
                scale,
                self.qk_norm,
                self.rms_eps,
                cos_step,
                sin_step,
                if j > 0 {
                    blk.v_res_alpha.as_deref()
                } else {
                    None
                },
                &self.v0_buf,
                false,
                k_layer,
                v_layer,
                &mut self.scores_buf,
                &mut self.attn_out,
            );
            profile::record(ProfileBucket::DecSdpa, t_sdpa);

            if blk.has_sa_gate {
                mul_sigmoid_strided_inplace(
                    arch,
                    &mut self.attn_out,
                    &self.sa_qkv_gate_buf,
                    width,
                    h_dim,
                    sa_stride,
                    3 * h_dim,
                );
            }
            let t_ql = profile::start_timer();
            blk.sa_out.forward_add(
                arch,
                pool,
                &mut self.gemm,
                &self.attn_out,
                width,
                &mut self.x_buf,
            );
            profile::record(ProfileBucket::DecQLinear, t_ql);

            // Cross-Attention over DAG nodes
            let ca_stride = if blk.has_ca_gate { 2 * h_dim } else { h_dim };
            self.ca_q_gate_buf.resize(width * ca_stride, 0.0);
            let t_ql = profile::start_timer();
            blk.ca_q_gate.forward_after_layernorm(
                arch,
                pool,
                &mut self.gemm,
                &self.x_buf,
                &blk.norm_cross.weight,
                &blk.norm_cross.bias,
                self.norm_eps,
                width,
                &mut self.ca_q_gate_buf,
            );
            profile::record(ProfileBucket::DecQLinear, t_ql);

            let t_sdpa = profile::start_timer();
            sdpa_dag_decoder_ca_all_heads(
                arch,
                &self.ca_q_gate_buf,
                ca_stride,
                width,
                &enc.cross_k[j],
                &enc.cross_v[j],
                heads,
                m,
                hd,
                scale,
                self.qk_norm,
                self.rms_eps,
                &self.rope_cos,
                &self.rope_sin,
                q_positions,
                cursor_positions,
                &dag.starts,
                &dag.ends,
                blk.cursor_rel_bias.as_deref(),
                &mut self.bias_buf,
                &mut self.scores_buf,
                &mut self.attn_out,
            );
            profile::record(ProfileBucket::DecSdpa, t_sdpa);

            if blk.has_ca_gate {
                mul_sigmoid_strided_inplace(
                    arch,
                    &mut self.attn_out,
                    &self.ca_q_gate_buf,
                    width,
                    h_dim,
                    ca_stride,
                    h_dim,
                );
            }
            let t_ql = profile::start_timer();
            blk.ca_out.forward_add(
                arch,
                pool,
                &mut self.gemm,
                &self.attn_out,
                width,
                &mut self.x_buf,
            );
            profile::record(ProfileBucket::DecQLinear, t_ql);

            // SwiGLU FFN
            self.ffn_gu_buf.resize(width * 2 * blk.ffn_dim, 0.0);
            self.ffn_act_buf.resize(width * blk.ffn_dim, 0.0);
            let t_ql = profile::start_timer();
            blk.ffn_gate_up.forward_swiglu_after_layernorm(
                arch,
                pool,
                &mut self.gemm,
                &self.x_buf,
                &blk.norm2.weight,
                &blk.norm2.bias,
                self.norm_eps,
                width,
                blk.ffn_dim,
                &mut self.ffn_gu_buf,
                &mut self.ffn_act_buf,
            );
            blk.ffn_down.forward_add(
                arch,
                pool,
                &mut self.gemm,
                &self.ffn_act_buf,
                width,
                &mut self.x_buf,
            );
            profile::record(ProfileBucket::DecQLinear, t_ql);

            // 解码端前文跨注意力（仅当存在真实前文 token 即 ctx_slots > 1 时执行）
            if let Some((ctx_idx, ref inj)) = blk.ctx_inj
                && let Some((ctx_kvs, ctx_slots)) = dec_ctx
                && ctx_slots > 1
            {
                let t_ci = profile::start_timer();
                inj.q_proj.forward_after_layernorm(
                    arch,
                    pool,
                    &mut self.gemm,
                    &self.x_buf,
                    &inj.norm_q.weight,
                    &inj.norm_q.bias,
                    self.norm_eps,
                    width,
                    &mut self.proj_buf,
                );
                sdpa_multihead_shared_kv(
                    arch,
                    &self.proj_buf,
                    hd,
                    h_dim,
                    width,
                    &ctx_kvs[2 * ctx_idx],
                    &ctx_kvs[2 * ctx_idx + 1],
                    heads,
                    ctx_slots,
                    hd,
                    scale,
                    &mut self.scores_buf,
                    &mut self.attn_out,
                );
                inj.out_proj.forward_add(
                    arch,
                    pool,
                    &mut self.gemm,
                    &self.attn_out,
                    width,
                    &mut self.x_buf,
                );
                profile::record(ProfileBucket::DecCtxInj, t_ci);
            }
        }
        Ok(())
    }

    /// 阶段 1：仅对多出边束执行 `EdgeRouterHead` 指针选路打分（零堆分配 + SIMD 点积）。
    pub(crate) fn score_edges(
        &mut self,
        arch: Arch,
        pool: Option<&HybridSpinPool>,
        out_edges: &[&[usize]],
        pair_bi: &[usize],
        enc: &NativeDagEncoderOutput,
        edge_log_probs_out: &mut Vec<f32>,
    ) -> Result<()> {
        let width = out_edges.len();
        let n_pairs = pair_bi.len();
        let h_dim = self.hidden;

        self.router_branch_bis.clear();
        self.router_lp_offsets.clear();
        self.router_lp_offsets.resize(width, 0);
        let mut total_br_edges = 0usize;
        for (b, oe) in out_edges.iter().enumerate() {
            if oe.len() > 1 {
                self.router_branch_bis.push(b);
                self.router_lp_offsets[b] = total_br_edges;
                total_br_edges += oe.len();
            }
        }
        if !self.router_branch_bis.is_empty() {
            let n_br = self.router_branch_bis.len();
            self.proj_buf.resize(n_br * h_dim, 0.0);
            for (r, &b) in self.router_branch_bis.iter().enumerate() {
                self.proj_buf[r * h_dim..(r + 1) * h_dim]
                    .copy_from_slice(&self.x_buf[b * h_dim..(b + 1) * h_dim]);
            }
            self.router_q_buf.resize(n_br * h_dim, 0.0);
            let t_ql = profile::start_timer();
            self.router_q_proj.forward_after_layernorm(
                arch,
                pool,
                &mut self.gemm,
                &self.proj_buf[..n_br * h_dim],
                &self.router_q_norm.weight,
                &self.router_q_norm.bias,
                self.norm_eps,
                n_br,
                &mut self.router_q_buf,
            );
            profile::record(ProfileBucket::DecQLinear, t_ql);
            self.router_lps_flat.resize(total_br_edges, 0.0);
            score_dag_router_edges_simd(
                arch,
                &self.router_q_buf[..n_br * h_dim],
                &enc.router_k_scaled,
                &self.router_branch_bis,
                out_edges,
                h_dim,
                self.edge_logit_softcap,
                &self.router_lp_offsets,
                &mut self.router_lps_flat,
            );
        }

        edge_log_probs_out.clear();
        edge_log_probs_out.reserve(n_pairs);
        self.router_cur_cursor.clear();
        self.router_cur_cursor.resize(width, 0);
        for &b in pair_bi {
            if out_edges[b].len() == 1 {
                edge_log_probs_out.push(0.0);
            } else {
                let idx = self.router_cur_cursor[b];
                self.router_cur_cursor[b] = idx + 1;
                edge_log_probs_out.push(self.router_lps_flat[self.router_lp_offsets[b] + idx]);
            }
        }
        Ok(())
    }

    /// 阶段 2：仅对存活 `(beam, edge)` 对执行选路后跨模态 Engram + `_LateNodeFusionHead` + `decoder_norm`。
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn fuse_pairs(
        &mut self,
        arch: Arch,
        pool: Option<&HybridSpinPool>,
        pair_bi: &[usize],
        pair_ni: &[usize],
        prev_tokens: &[usize],
        dag: &DagGraph,
        enc: &NativeDagEncoderOutput,
    ) -> Result<&[f32]> {
        let n_pairs = pair_bi.len();
        let h_dim = self.hidden;
        if n_pairs == 0 {
            return Ok(&[]);
        }

        // 1. 收集存活 n_pairs 的初始 x 向量
        self.pair_x.resize(n_pairs * h_dim, 0.0);
        for (p_i, &b) in pair_bi.iter().enumerate() {
            self.pair_x[p_i * h_dim..(p_i + 1) * h_dim]
                .copy_from_slice(&self.x_buf[b * h_dim..(b + 1) * h_dim]);
        }

        let apply_cross_engram = |this: &mut Self| {
            let Some(ref eng) = this.engram else {
                return;
            };
            let t_eng = profile::start_timer();
            let branch = eng.branch_dim;
            let ehd = eng.head_dim;
            this.cm_active_pairs.clear();
            this.pair_cm_mem.clear();
            for p_i in 0..n_pairs {
                let prev_t = prev_tokens[pair_bi[p_i]];
                let raw_syl = dag.node_ids[pair_ni[p_i]] as usize;
                let eff_syl = if eng.skip_abbr && raw_syl >= eng.abbr_start_id {
                    0
                } else {
                    raw_syl
                };
                if prev_t == 0 || eff_syl == 0 {
                    continue;
                }
                let row_off = this.cm_active_pairs.len() * branch;
                this.pair_cm_mem.resize(row_off + branch, 0.0);
                for head in 0..eng.heads {
                    let hashed = ((prev_t as i64) * eng.coefficients[head][0])
                        ^ ((eff_syl as i64) * eng.coefficients[head][1]);
                    let col = eng.heads + head;
                    let idx =
                        (hashed.rem_euclid(eng.bucket_sizes[col]) + eng.offsets[col]) as usize;
                    let idx = idx.min(eng.table_rows - 1);
                    gather_engram_row_into(
                        &eng.embedding,
                        idx,
                        &mut this.pair_cm_mem[row_off + head * ehd..row_off + (head + 1) * ehd],
                    );
                }
                this.cm_active_pairs.push(p_i);
            }
            if !this.cm_active_pairs.is_empty() {
                let n_act_cm = this.cm_active_pairs.len();
                this.pair_cm_kv.resize(n_act_cm * 2 * h_dim, 0.0);
                eng.cross_kv.forward(
                    arch,
                    pool,
                    &mut this.gemm,
                    &this.pair_cm_mem,
                    n_act_cm,
                    &mut this.pair_cm_kv,
                );
                let eng_scale = (h_dim as f32).powf(-0.5);
                let mut x_orig = [0.0f32; 1024];
                for k in 0..n_act_cm {
                    let p_i = this.cm_active_pairs[k];
                    let xq = &mut x_orig[..h_dim];
                    xq.copy_from_slice(&this.pair_x[p_i * h_dim..(p_i + 1) * h_dim]);
                    fused_engram_gate_add_rows(
                        arch,
                        xq,
                        &this.pair_cm_kv[k * 2 * h_dim..(k + 1) * 2 * h_dim],
                        &eng.cross_query_norm,
                        &eng.cross_key_norm,
                        1,
                        h_dim,
                        this.rms_eps,
                        eng_scale,
                        &mut this.pair_x[p_i * h_dim..(p_i + 1) * h_dim],
                    );
                }
            }
            profile::record(ProfileBucket::DecEngram, t_eng);
        };

        let apply_late_fusion = |this: &mut Self| {
            let (norm_h, norm_e) = match this.late_fusion.as_ref() {
                LateFusionWeights::SwiGlu { norm_h, norm_e, .. }
                | LateFusionWeights::Mlp { norm_h, norm_e, .. } => (norm_h, norm_e),
            };
            this.pair_norm_h.resize(n_pairs * h_dim, 0.0);
            this.pair_norm_e.resize(n_pairs * h_dim, 0.0);
            this.pair_cat.resize(n_pairs * 2 * h_dim, 0.0);
            layer_norm_rows(
                arch,
                &this.pair_x,
                &norm_h.weight,
                &norm_h.bias,
                n_pairs,
                h_dim,
                this.norm_eps,
                &mut this.pair_norm_h,
            );
            for (p_i, &ni) in pair_ni.iter().enumerate() {
                this.pair_cat[p_i * h_dim..(p_i + 1) * h_dim]
                    .copy_from_slice(&enc.source_states[ni * h_dim..(ni + 1) * h_dim]);
            }
            layer_norm_rows(
                arch,
                &this.pair_cat[..n_pairs * h_dim],
                &norm_e.weight,
                &norm_e.bias,
                n_pairs,
                h_dim,
                this.norm_eps,
                &mut this.pair_norm_e,
            );
            for p_i in 0..n_pairs {
                let dst = &mut this.pair_cat[p_i * 2 * h_dim..(p_i + 1) * 2 * h_dim];
                dst[..h_dim].copy_from_slice(&this.pair_norm_h[p_i * h_dim..(p_i + 1) * h_dim]);
                dst[h_dim..].copy_from_slice(&this.pair_norm_e[p_i * h_dim..(p_i + 1) * h_dim]);
            }
            match this.late_fusion.as_ref() {
                LateFusionWeights::SwiGlu {
                    gate_up,
                    down,
                    ffn_dim,
                    ..
                } => {
                    let fd = *ffn_dim;
                    this.pair_lf_mid.resize(n_pairs * 2 * fd, 0.0);
                    this.pair_lf_act.resize(n_pairs * fd, 0.0);
                    let t_ql = profile::start_timer();
                    gate_up.forward(
                        arch,
                        pool,
                        &mut this.gemm,
                        &this.pair_cat,
                        n_pairs,
                        &mut this.pair_lf_mid,
                    );
                    swiglu_rows(arch, &this.pair_lf_mid, n_pairs, fd, &mut this.pair_lf_act);
                    down.forward_add(
                        arch,
                        pool,
                        &mut this.gemm,
                        &this.pair_lf_act,
                        n_pairs,
                        &mut this.pair_x,
                    );
                    profile::record(ProfileBucket::DecQLinear, t_ql);
                }
                LateFusionWeights::Mlp { fc1, fc2, .. } => {
                    this.pair_lf_mid.resize(n_pairs * h_dim, 0.0);
                    let t_ql = profile::start_timer();
                    fc1.forward(
                        arch,
                        pool,
                        &mut this.gemm,
                        &this.pair_cat,
                        n_pairs,
                        &mut this.pair_lf_mid,
                    );
                    for v in &mut this.pair_lf_mid {
                        *v = silu_scalar(*v);
                    }
                    fc2.forward_add(
                        arch,
                        pool,
                        &mut this.gemm,
                        &this.pair_lf_mid,
                        n_pairs,
                        &mut this.pair_x,
                    );
                    profile::record(ProfileBucket::DecQLinear, t_ql);
                }
            }
        };

        // 严格匹配 model.py 顺序：swiglu_late_fusion=true 先跨模态 Engram 再 SwiGLU；false 反之
        let is_swiglu = matches!(self.late_fusion.as_ref(), LateFusionWeights::SwiGlu { .. });
        if is_swiglu {
            apply_cross_engram(self);
            apply_late_fusion(self);
        } else {
            apply_late_fusion(self);
            apply_cross_engram(self);
        }

        // 2. decoder_norm 输出最终汉字特征
        self.pair_feats.resize(n_pairs * h_dim, 0.0);
        layer_norm_rows(
            arch,
            &self.pair_x,
            &self.decoder_norm.weight,
            &self.decoder_norm.bias,
            n_pairs,
            h_dim,
            self.norm_eps,
            &mut self.pair_feats,
        );
        Ok(&self.pair_feats[..n_pairs * h_dim])
    }
}
