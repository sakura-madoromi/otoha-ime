//! 纯 Rust SIMD 神经推理后端统一抽象层（OMP v2.0 SafeTensors 专用，零 ONNX Runtime 依赖）。
//!
//! 许可证：GPL-3.0-or-later

mod native;

pub use self::native::sae_patch::{
    CANONICAL_SAE_SITES, MAX_SAE_FEATURES_PER_SITE, MAX_SAE_PATCH_BYTES, SAE_PATCH_FORMAT,
    SaePatchMetadata, SaePatchSet, SiteJumpReluPatch,
};

use crate::{
    engine::{neural::scratch::LmHead, pinyin::v21_dag::DagGraph},
    package::manifest::OmpManifest,
};
use anyhow::{Context, Result, ensure};
use pulp::Arch;
use sha2::{Digest, Sha256};
use std::{fs, path::Path, sync::Arc};

/// Seq2Seq 编码器 + 自回归 KV-Cache 解码器统一抽象接口。
pub trait Seq2SeqBackend: Send {
    /// 当前激活后端的规范标识（`"native"`）。
    fn name(&self) -> &'static str;

    /// 运行拼音编码器前向，并在后端内部缓存对齐投影与编码端跨注意力 KV。
    fn encode(
        &mut self,
        arch: Arch,
        source_ids: &[i64],
        encoder_hashes: &[i64],
        enc_ctx: Option<(&[Vec<f32>], usize)>,
    ) -> Result<()>;

    /// 读取最近一次 `encode` 产出的第 `step` 步对齐投影切片（长度为 `hidden`）。
    fn aligned_step(&self, step: usize, hidden: usize) -> &[f32];

    /// 通知后端进入单次整句推理突发窗（用于原生后端唤醒混合自旋多核池）。
    fn begin_inference_burst(&mut self) {}

    /// 通知后端离开单次整句推理突发窗（工作线程在短尾窗后自动退回 0% CPU 休眠）。
    fn end_inference_burst(&mut self) {}

    /// 运行单步自回归解码，返回形状 `[width * hidden]` 的隐状态切片（`skip_hidden` 为真时返回空切片）。
    #[allow(clippy::too_many_arguments)]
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
    ) -> Result<&[f32]>;

    /// 按束搜索存活父索引重排解码器自注意力 KV 缓存。
    fn reorder_decode_cache(
        &mut self,
        parents: &[usize],
        prev_width: usize,
        next_step: usize,
        next_shared_prefix_len: usize,
    ) -> Result<()>;

    /// 束宽调整时确保后端内部缓存容量满足 `beam_width`。
    fn ensure_beam_capacity(&mut self, beam_width: usize);

    /// 热挂载或清空当前模型的稀疏 JumpReLU SAE 特征补丁。
    fn set_sae_patch(&mut self, patch: Option<Arc<SaePatchSet>>);

    /// 隐私模式激活或热切换时立即擦除后端内部中间缓冲与解码缓存。
    fn clear_caches_zeroize(&mut self);
}

/// `context_v2` 增量因果前文编码器统一抽象接口。
pub trait ContextEncoderBackend: Send {
    /// 对新增前文片段执行一次增量编码，就地更新 `self_kv` 并写入新增的编码/解码跨注意力 KV。
    #[allow(clippy::too_many_arguments)]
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
    ) -> Result<()>;

    /// 热挂载或清空当前前文编码器的稀疏 JumpReLU SAE 特征补丁。
    fn set_sae_patch(&mut self, patch: Option<Arc<SaePatchSet>>);

    /// 物理清零后端内部临时工作缓冲区。
    fn clear_scratch_zeroize(&mut self);

    /// 共享只读权重并派生独立工作缓冲副本（用于离线多线程零副本推理）。
    fn fork_shared(&self) -> Option<Box<dyn ContextEncoderBackend>> {
        None
    }
}

/// Otoha V2.1 Syllable-Lattice DAG 编解码统一抽象接口（`late_fusion`）。
pub(super) trait DagSeq2SeqBackend: Send {
    fn name(&self) -> &'static str;

    fn begin_inference_burst(&mut self) {}

    fn end_inference_burst(&mut self) {}

    fn encode_dag(
        &mut self,
        arch: Arch,
        dag: &DagGraph,
        user_bitmap: u16,
        enc_ctx: Option<(&[Vec<f32>], usize)>,
    ) -> Result<()>;

    /// 带会话级小型 LRU 缓存的 DAG 编码器前向；返回 `true` 表示命中缓存并完全跳过编码器计算。
    #[allow(clippy::too_many_arguments)]
    fn encode_dag_cached(
        &mut self,
        arch: Arch,
        _session_id: u64,
        _ctx_hash: u64,
        dag: &DagGraph,
        user_bitmap: u16,
        enc_ctx: Option<(&[Vec<f32>], usize)>,
    ) -> Result<bool> {
        self.encode_dag(arch, dag, user_bitmap, enc_ctx)?;
        Ok(false)
    }

    fn clear_encoder_cache_session(&mut self, _session_id: u64) {}

    fn encoder_cache_stats(&self) -> (u64, u64) {
        (0, 0)
    }

    #[allow(clippy::too_many_arguments)]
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
    ) -> Result<()>;

    #[allow(clippy::too_many_arguments)]
    fn score_edges(
        &mut self,
        arch: Arch,
        out_edges: &[&[usize]],
        pair_bi: &[usize],
        edge_log_probs_out: &mut Vec<f32>,
    ) -> Result<()>;

    #[allow(clippy::too_many_arguments)]
    fn fuse_pairs(
        &mut self,
        arch: Arch,
        pair_bi: &[usize],
        pair_ni: &[usize],
        prev_tokens: &[usize],
        dag: &DagGraph,
    ) -> Result<&[f32]>;

    fn reorder_decode_cache(
        &mut self,
        parents: &[usize],
        prev_width: usize,
        next_step: usize,
        next_shared_prefix_len: usize,
    ) -> Result<()>;

    fn ensure_beam_capacity(&mut self, beam_cap: usize);

    fn set_sae_patch(&mut self, patch: Option<Arc<SaePatchSet>>);

    fn clear_caches_zeroize(&mut self);

    /// 共享只读权重并派生独立工作缓冲副本（用于离线多线程零副本推理）。
    fn fork_shared(&self) -> Option<Box<dyn DagSeq2SeqBackend>> {
        None
    }
}

/// 主干后端枚举：兼容现役 V2 链式模型与 V2.1 DAG 模型。
pub(super) enum ModelBackend {
    Seq2SeqV2(Box<dyn Seq2SeqBackend>),
    DagV21(Box<dyn DagSeq2SeqBackend>),
}

impl ModelBackend {
    pub(super) fn name(&self) -> &'static str {
        match self {
            Self::Seq2SeqV2(b) => b.name(),
            Self::DagV21(b) => b.name(),
        }
    }

    pub(super) fn is_v21_dag(&self) -> bool {
        matches!(self, Self::DagV21(_))
    }

    pub(super) fn set_sae_patch(&mut self, patch: Option<Arc<SaePatchSet>>) {
        match self {
            Self::Seq2SeqV2(b) => b.set_sae_patch(patch),
            Self::DagV21(b) => b.set_sae_patch(patch),
        }
    }

    pub(super) fn fork_shared(&self) -> Option<Self> {
        match self {
            Self::Seq2SeqV2(_) => None,
            Self::DagV21(b) => b.fork_shared().map(Self::DagV21),
        }
    }

    pub(super) fn clear_caches_zeroize(&mut self) {
        match self {
            Self::Seq2SeqV2(b) => b.clear_caches_zeroize(),
            Self::DagV21(b) => b.clear_caches_zeroize(),
        }
    }

    pub(super) fn clear_encoder_cache_session(&mut self, session_id: u64) {
        if let Self::DagV21(b) = self {
            b.clear_encoder_cache_session(session_id);
        }
    }

    pub(super) fn dag_encoder_cache_stats(&self) -> (u64, u64) {
        match self {
            Self::DagV21(b) => b.encoder_cache_stats(),
            Self::Seq2SeqV2(_) => (0, 0),
        }
    }

    pub(super) fn ensure_beam_capacity(&mut self, beam_cap: usize) {
        match self {
            Self::Seq2SeqV2(b) => b.ensure_beam_capacity(beam_cap),
            Self::DagV21(b) => b.ensure_beam_capacity(beam_cap),
        }
    }
}

/// 统一装载产物：主干 Seq2Seq/DAG 后端与可选前文编码器后端。
pub(super) struct LoadedBackends {
    pub(super) seq2seq: ModelBackend,
    pub(super) context_encoder: Option<Box<dyn ContextEncoderBackend>>,
}

/// OMP v2.0 单文件 SafeTensors 一次装载的全部原生资产。
pub(super) struct LoadedV2Assets {
    pub(super) backends: LoadedBackends,
    pub(super) lm_head: LmHead,
    pub(super) context_null_k: Option<Vec<f32>>,
    pub(super) v21_syl_applicable_bits: Option<Vec<i32>>,
}

/// 读取并严格校验单个模型部件文件的字节长度与 SHA-256 摘要。
pub(super) fn read_verified_bytes(
    path: &Path,
    expected_size: u64,
    expected_sha: &str,
    label: &str,
) -> Result<Vec<u8>> {
    let bytes =
        fs::read(path).with_context(|| format!("无法打开模型部件文件：{}", path.display()))?;
    ensure!(
        bytes.len() as u64 == expected_size,
        "{label} 文件体积校验失败：{}",
        path.display()
    );
    let hash = format!("{:x}", Sha256::digest(&bytes));
    ensure!(
        hash == expected_sha,
        "{label} SHA-256 校验失败：{}",
        path.display()
    );
    Ok(bytes)
}

/// 按 OMP v2.0 规范装载纯原生 SafeTensors 权重包。
pub(super) fn load_v2_safetensors_pack(
    manifest: &OmpManifest,
    weights_path: &Path,
    expected_size: u64,
    expected_sha: &str,
    beam_width: usize,
) -> Result<LoadedV2Assets> {
    native::load_native_v2_safetensors(
        manifest,
        weights_path,
        expected_size,
        expected_sha,
        beam_width,
    )
}
