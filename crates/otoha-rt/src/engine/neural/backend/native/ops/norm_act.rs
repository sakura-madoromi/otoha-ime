//! 归一化、激活、深度卷积、RoPE、残差混合与 Engram 查表/门控算子。
//!
//! 许可证：GPL-3.0-or-later

use super::{f16_lut, sigmoid, sigmoid_f32s, silu, silu_f32s};
use crate::engine::neural::backend::native::weights::EngramTable;
use pulp::{Arch, Simd, WithSimd};

/// 向量化读取 `EngramTable`（`Fp16` / `Int8Row` / `Int4Row`）单行并反量化至 `dst`。
#[inline]
pub(in crate::engine::neural::backend::native) fn gather_engram_row_into(table: &EngramTable, row_idx: usize, dst: &mut [f32]) {
    let lut = f16_lut();
    match table {
        EngramTable::Fp16 { data, head_dim, .. } => {
            let src = &data[row_idx * head_dim..(row_idx + 1) * head_dim];
            for (d, &bits) in dst.iter_mut().zip(src.iter()) {
                *d = lut[bits as usize];
            }
        }
        EngramTable::Int8Row {
            data,
            scales_f16,
            head_dim,
            ..
        } => {
            let sc = lut[scales_f16[row_idx] as usize];
            let src = &data[row_idx * head_dim..(row_idx + 1) * head_dim];
            for (d, &q) in dst.iter_mut().zip(src.iter()) {
                *d = (q as f32) * sc;
            }
        }
        EngramTable::Int4Row {
            packed,
            scales_f16,
            head_dim,
            ..
        } => {
            let sc = lut[scales_f16[row_idx] as usize];
            let half = head_dim / 2;
            let src = &packed[row_idx * half..(row_idx + 1) * half];
            for (j, &b) in src.iter().enumerate() {
                let lo = ((b & 0x0F) as i32 - 8) as f32;
                let hi = ((b >> 4) as i32 - 8) as f32;
                dst[2 * j] = lo * sc;
                dst[2 * j + 1] = hi * sc;
            }
        }
    }
}

/// 逐行 LayerNorm（`eps = 1e-5`）。
#[allow(clippy::too_many_arguments)]
pub(in crate::engine::neural::backend::native) fn layer_norm_rows(
    arch: Arch,
    x: &[f32],
    weight: &[f32],
    bias: &[f32],
    rows: usize,
    dim: usize,
    eps: f32,
    out: &mut [f32],
) {
    struct Kernel<'a> {
        x: &'a [f32],
        weight: &'a [f32],
        bias: &'a [f32],
        rows: usize,
        dim: usize,
        eps: f32,
        out: &'a mut [f32],
    }
    impl WithSimd for Kernel<'_> {
        type Output = ();
        #[inline(always)]
        fn with_simd<S: Simd>(self, simd: S) {
            let inv_d = 1.0 / (self.dim as f32);
            let (wv, wt) = S::as_simd_f32s(self.weight);
            let (bv, bt) = S::as_simd_f32s(self.bias);
            for r in 0..self.rows {
                let row = &self.x[r * self.dim..(r + 1) * self.dim];
                let dst = &mut self.out[r * self.dim..(r + 1) * self.dim];
                let (rv, rt) = S::as_simd_f32s(row);
                let mut sum_v = simd.splat_f32s(0.0);
                for &v in rv {
                    sum_v = simd.add_f32s(sum_v, v);
                }
                let mut sum = simd.reduce_sum_f32s(sum_v);
                for &v in rt {
                    sum += v;
                }
                let mean = sum * inv_d;
                let mean_v = simd.splat_f32s(mean);
                let mut var_v = simd.splat_f32s(0.0);
                for &v in rv {
                    let d = simd.sub_f32s(v, mean_v);
                    var_v = simd.mul_add_e_f32s(d, d, var_v);
                }
                let mut var = simd.reduce_sum_f32s(var_v);
                for &v in rt {
                    let d = v - mean;
                    var += d * d;
                }
                let inv_std = 1.0 / (var * inv_d + self.eps).sqrt();
                let inv_std_v = simd.splat_f32s(inv_std);
                let (ov, ot) = S::as_mut_simd_f32s(dst);
                for (((o, &v), &w), &b) in ov.iter_mut().zip(rv.iter()).zip(wv.iter()).zip(bv.iter()) {
                    let norm = simd.mul_f32s(simd.sub_f32s(v, mean_v), inv_std_v);
                    *o = simd.mul_add_e_f32s(norm, w, b);
                }
                for (((o, &v), &w), &b) in ot.iter_mut().zip(rt.iter()).zip(wt.iter()).zip(bt.iter()) {
                    *o = (v - mean) * inv_std * w + b;
                }
            }
        }
    }
    arch.dispatch(Kernel {
        x,
        weight,
        bias,
        rows,
        dim,
        eps,
        out,
    });
}

/// 向量化原地无参单位 RMSNorm（对应 `UnitRMSNorm(eps=1e-6)`，用于可选 `qk_norm`）。
#[inline(always)]
pub(in crate::engine::neural::backend::native) fn unit_rms_norm_simd<S: Simd>(simd: S, x: &mut [f32], eps: f32) {
    let (xv, xt) = S::as_simd_f32s(x);
    let mut sq_v = simd.splat_f32s(0.0);
    for &v in xv {
        sq_v = simd.mul_add_e_f32s(v, v, sq_v);
    }
    let mut sq = simd.reduce_sum_f32s(sq_v);
    for &v in xt {
        sq += v * v;
    }
    let inv = 1.0 / (sq / (x.len() as f32) + eps).sqrt();
    let inv_v = simd.splat_f32s(inv);
    let (xvm, xtm) = S::as_mut_simd_f32s(x);
    for v in xvm {
        *v = simd.mul_f32s(*v, inv_v);
    }
    for v in xtm {
        *v *= inv;
    }
}

/// 原地无参单位 RMSNorm（供编码器 KV 拆分等单次调用复用）。
pub(in crate::engine::neural::backend::native) fn unit_rms_norm_inplace(x: &mut [f32], eps: f32) {
    let mut sq = 0.0f32;
    for &v in x.iter() {
        sq += v * v;
    }
    let inv = 1.0 / (sq / (x.len() as f32) + eps).sqrt();
    for v in x.iter_mut() {
        *v *= inv;
    }
}

/// 单遍计算 `dot(RMSNorm(x, q_w), RMSNorm(k, k_w)) * scale` 并返回签名平方根门控值。
#[inline(always)]
fn engram_gate_one_pass_simd<S: Simd>(
    simd: S,
    x: &[f32],
    k: &[f32],
    q_w: &[f32],
    k_w: &[f32],
    eps: f32,
    scale: f32,
) -> f32 {
    let (xv, xt) = S::as_simd_f32s(x);
    let (kv, kt) = S::as_simd_f32s(k);
    let (qwv, qwt) = S::as_simd_f32s(q_w);
    let (kwv, kwt) = S::as_simd_f32s(k_w);
    let mut sq_x_v = simd.splat_f32s(0.0);
    let mut sq_k_v = simd.splat_f32s(0.0);
    let mut dot_v = simd.splat_f32s(0.0);
    for (((&xi, &ki), &qwi), &kwi) in xv.iter().zip(kv.iter()).zip(qwv.iter()).zip(kwv.iter()) {
        sq_x_v = simd.mul_add_e_f32s(xi, xi, sq_x_v);
        sq_k_v = simd.mul_add_e_f32s(ki, ki, sq_k_v);
        let xq = simd.mul_f32s(xi, qwi);
        let kk = simd.mul_f32s(ki, kwi);
        dot_v = simd.mul_add_e_f32s(xq, kk, dot_v);
    }
    let mut sq_x = simd.reduce_sum_f32s(sq_x_v);
    let mut sq_k = simd.reduce_sum_f32s(sq_k_v);
    let mut dot_raw = simd.reduce_sum_f32s(dot_v);
    for (((&xi, &ki), &qwi), &kwi) in xt.iter().zip(kt.iter()).zip(qwt.iter()).zip(kwt.iter()) {
        sq_x += xi * xi;
        sq_k += ki * ki;
        dot_raw += (xi * qwi) * (ki * kwi);
    }
    let inv_d = 1.0 / (x.len() as f32);
    let inv_x = 1.0 / (sq_x * inv_d + eps).sqrt();
    let inv_k = 1.0 / (sq_k * inv_d + eps).sqrt();
    let dot = dot_raw * inv_x * inv_k * scale;
    let sign = if dot > 0.0 {
        1.0
    } else if dot < 0.0 {
        -1.0
    } else {
        0.0
    };
    sigmoid(sign * dot.abs().max(1e-6).sqrt())
}

/// 单派发融合编码器 Engram 门控与残差累加：
/// 一次 `arch.dispatch` 内逐行融合 `RMSNorm(x_query)` + `RMSNorm(k)` + 签名平方根门控 + `x_dst += g * v`。
#[allow(clippy::too_many_arguments)]
pub(in crate::engine::neural::backend::native) fn fused_engram_gate_add_rows(
    arch: Arch,
    x_query: &[f32],
    kv: &[f32],
    q_w: &[f32],
    k_w: &[f32],
    rows: usize,
    dim: usize,
    eps: f32,
    scale: f32,
    x_dst: &mut [f32],
) {
    struct Kernel<'a> {
        x_query: &'a [f32],
        kv: &'a [f32],
        q_w: &'a [f32],
        k_w: &'a [f32],
        rows: usize,
        dim: usize,
        eps: f32,
        scale: f32,
        x_dst: &'a mut [f32],
    }
    impl WithSimd for Kernel<'_> {
        type Output = ();
        #[inline(always)]
        fn with_simd<S: Simd>(self, simd: S) {
            let d = self.dim;
            for r in 0..self.rows {
                let xq = &self.x_query[r * d..(r + 1) * d];
                let kv_row = &self.kv[r * 2 * d..(r + 1) * 2 * d];
                let g = engram_gate_one_pass_simd(
                    simd,
                    xq,
                    &kv_row[..d],
                    self.q_w,
                    self.k_w,
                    self.eps,
                    self.scale,
                );
                let gv = simd.splat_f32s(g);
                let dst = &mut self.x_dst[r * d..(r + 1) * d];
                let (dv, dt) = S::as_mut_simd_f32s(dst);
                let (vv, vt) = S::as_simd_f32s(&kv_row[d..]);
                for (di, &vi) in dv.iter_mut().zip(vv.iter()) {
                    *di = simd.mul_add_e_f32s(gv, vi, *di);
                }
                for (di, &vi) in dt.iter_mut().zip(vt.iter()) {
                    *di += g * vi;
                }
            }
        }
    }
    arch.dispatch(Kernel {
        x_query,
        kv,
        q_w,
        k_w,
        rows,
        dim,
        eps,
        scale,
        x_dst,
    });
}

/// 单派发融合解码器双模态（汉字 + 跨模态）Engram 门控与残差累加。
///
/// 保持两分支均以修改前的原始 `x_buf` 计算门控，再单遍写回 `x_buf += g_hz * hz_v + g_cm * cm_v`。
#[allow(clippy::too_many_arguments)]
pub(in crate::engine::neural::backend::native) fn fused_dual_engram_gate_add_rows(
    arch: Arch,
    x_buf: &mut [f32],
    hz_kv: Option<&[f32]>,
    hz_qw: &[f32],
    hz_kw: &[f32],
    cm_kv: &[f32],
    cm_qw: &[f32],
    cm_kw: &[f32],
    rows: usize,
    dim: usize,
    eps: f32,
    scale: f32,
) {
    struct Kernel<'a> {
        x_buf: &'a mut [f32],
        hz_kv: Option<&'a [f32]>,
        hz_qw: &'a [f32],
        hz_kw: &'a [f32],
        cm_kv: &'a [f32],
        cm_qw: &'a [f32],
        cm_kw: &'a [f32],
        rows: usize,
        dim: usize,
        eps: f32,
        scale: f32,
    }
    impl WithSimd for Kernel<'_> {
        type Output = ();
        #[inline(always)]
        fn with_simd<S: Simd>(self, simd: S) {
            let d = self.dim;
            for r in 0..self.rows {
                let x_row = &mut self.x_buf[r * d..(r + 1) * d];
                let cm_row = &self.cm_kv[r * 2 * d..(r + 1) * 2 * d];
                let cm_g = engram_gate_one_pass_simd(
                    simd,
                    x_row,
                    &cm_row[..d],
                    self.cm_qw,
                    self.cm_kw,
                    self.eps,
                    self.scale,
                );
                if let Some(hz_all) = self.hz_kv {
                    let hz_row = &hz_all[r * 2 * d..(r + 1) * 2 * d];
                    let hz_g = engram_gate_one_pass_simd(
                        simd,
                        x_row,
                        &hz_row[..d],
                        self.hz_qw,
                        self.hz_kw,
                        self.eps,
                        self.scale,
                    );
                    let hz_gv = simd.splat_f32s(hz_g);
                    let cm_gv = simd.splat_f32s(cm_g);
                    let (dv, dt) = S::as_mut_simd_f32s(x_row);
                    let (hv, ht) = S::as_simd_f32s(&hz_row[d..]);
                    let (cv, ct) = S::as_simd_f32s(&cm_row[d..]);
                    for ((di, &hi), &ci) in dv.iter_mut().zip(hv.iter()).zip(cv.iter()) {
                        let tmp = simd.mul_add_e_f32s(hz_gv, hi, *di);
                        *di = simd.mul_add_e_f32s(cm_gv, ci, tmp);
                    }
                    for ((di, &hi), &ci) in dt.iter_mut().zip(ht.iter()).zip(ct.iter()) {
                        *di += hz_g * hi + cm_g * ci;
                    }
                } else {
                    let cm_gv = simd.splat_f32s(cm_g);
                    let (dv, dt) = S::as_mut_simd_f32s(x_row);
                    let (cv, ct) = S::as_simd_f32s(&cm_row[d..]);
                    for (di, &ci) in dv.iter_mut().zip(cv.iter()) {
                        *di = simd.mul_add_e_f32s(cm_gv, ci, *di);
                    }
                    for (di, &ci) in dt.iter_mut().zip(ct.iter()) {
                        *di += cm_g * ci;
                    }
                }
            }
        }
    }
    arch.dispatch(Kernel {
        x_buf,
        hz_kv,
        hz_qw,
        hz_kw,
        cm_kv,
        cm_qw,
        cm_kw,
        rows,
        dim,
        eps,
        scale,
    });
}

/// 单遍多编码层加权求和：`out[i] = sum_l weights[l] * layers[l][i]`（仅一次写回内存）。
pub(in crate::engine::neural::backend::native) fn weighted_sum_layers_simd(
    arch: Arch,
    layers: &[Vec<f32>],
    weights: &[f32],
    out: &mut [f32],
) {
    struct Kernel<'a> {
        layers: &'a [Vec<f32>],
        weights: &'a [f32],
        out: &'a mut [f32],
    }
    impl WithSimd for Kernel<'_> {
        type Output = ();
        #[inline(always)]
        fn with_simd<S: Simd>(self, simd: S) {
            let n = self.out.len();
            let mut active: [(&[f32], f32); 32] = [(&[], 0.0); 32];
            let mut count = 0usize;
            for (lv, &w) in self.layers.iter().zip(self.weights.iter()) {
                if w != 0.0 && count < active.len() {
                    active[count] = (&lv[..n], w);
                    count += 1;
                }
            }
            if count == 0 {
                self.out.fill(0.0);
                return;
            }
            let (ov, ot) = S::as_mut_simd_f32s(self.out);
            let n_vec = ov.len();
            let (l0, w0) = active[0];
            let (l0v, l0t) = S::as_simd_f32s(l0);
            let w0v = simd.splat_f32s(w0);
            for i in 0..n_vec {
                ov[i] = simd.mul_f32s(l0v[i], w0v);
            }
            for i in 0..ot.len() {
                ot[i] = l0t[i] * w0;
            }
            for &(li, wi) in &active[1..count] {
                let (liv, lit) = S::as_simd_f32s(li);
                let wiv = simd.splat_f32s(wi);
                for i in 0..n_vec {
                    ov[i] = simd.mul_add_e_f32s(liv[i], wiv, ov[i]);
                }
                for i in 0..ot.len() {
                    ot[i] += lit[i] * wi;
                }
            }
        }
    }
    arch.dispatch(Kernel {
        layers,
        weights,
        out,
    });
}

/// 编码器 Value Residual 向量化混合：`v[h, ..] = (1 - alpha[h]) * v[h, ..] + alpha[h] * v0[h, ..]`。
pub(in crate::engine::neural::backend::native) fn blend_v_residual_heads(
    arch: Arch,
    v_heads: &mut [f32],
    v0_heads: &[f32],
    alphas: &[f32],
    head_stride: usize,
) {
    struct Kernel<'a> {
        v: &'a mut [f32],
        v0: &'a [f32],
        alphas: &'a [f32],
        head_stride: usize,
    }
    impl WithSimd for Kernel<'_> {
        type Output = ();
        #[inline(always)]
        fn with_simd<S: Simd>(self, simd: S) {
            for (head, &alpha) in self.alphas.iter().enumerate() {
                let one_minus = 1.0 - alpha;
                let a_v = simd.splat_f32s(alpha);
                let om_v = simd.splat_f32s(one_minus);
                let start = head * self.head_stride;
                let end = start + self.head_stride;
                let (vv, vt) = S::as_mut_simd_f32s(&mut self.v[start..end]);
                let (v0v, v0t) = S::as_simd_f32s(&self.v0[start..end]);
                for (vi, &v0i) in vv.iter_mut().zip(v0v.iter()) {
                    *vi = simd.mul_add_e_f32s(a_v, v0i, simd.mul_f32s(om_v, *vi));
                }
                for (vi, &v0i) in vt.iter_mut().zip(v0t.iter()) {
                    *vi = one_minus * (*vi) + alpha * v0i;
                }
            }
        }
    }
    arch.dispatch(Kernel {
        v: v_heads,
        v0: v0_heads,
        alphas,
        head_stride,
    });
}

/// 向量化原地逐行乘以跨步门控缓冲中的 `sigmoid(gate)`：
/// `y[r, i] *= sigmoid(src[r * src_stride + src_offset + i])`。
pub(in crate::engine::neural::backend::native) fn mul_sigmoid_strided_inplace(
    arch: Arch,
    y: &mut [f32],
    src: &[f32],
    rows: usize,
    dim: usize,
    src_stride: usize,
    src_offset: usize,
) {
    struct Kernel<'a> {
        y: &'a mut [f32],
        src: &'a [f32],
        rows: usize,
        dim: usize,
        src_stride: usize,
        src_offset: usize,
    }
    impl WithSimd for Kernel<'_> {
        type Output = ();
        #[inline(always)]
        fn with_simd<S: Simd>(self, simd: S) {
            for r in 0..self.rows {
                let y_row = &mut self.y[r * self.dim..(r + 1) * self.dim];
                let g_start = r * self.src_stride + self.src_offset;
                let g_row = &self.src[g_start..g_start + self.dim];
                let (yv, yt) = S::as_mut_simd_f32s(y_row);
                let (gv, gt) = S::as_simd_f32s(g_row);
                for (y_i, &g_i) in yv.iter_mut().zip(gv.iter()) {
                    *y_i = simd.mul_f32s(*y_i, sigmoid_f32s(simd, g_i));
                }
                for (y_i, &g_i) in yt.iter_mut().zip(gt.iter()) {
                    *y_i *= sigmoid(g_i);
                }
            }
        }
    }
    arch.dispatch(Kernel {
        y,
        src,
        rows,
        dim,
        src_stride,
        src_offset,
    });
}

/// 向量化逐行 SwiGLU：`gate_up [rows, 2 * ffn_dim]` -> `out [rows, ffn_dim]`。
pub(in crate::engine::neural::backend::native) fn swiglu_rows(arch: Arch, gate_up: &[f32], rows: usize, ffn_dim: usize, out: &mut [f32]) {
    struct Kernel<'a> {
        gate_up: &'a [f32],
        rows: usize,
        ffn_dim: usize,
        out: &'a mut [f32],
    }
    impl WithSimd for Kernel<'_> {
        type Output = ();
        #[inline(always)]
        fn with_simd<S: Simd>(self, simd: S) {
            let stride = 2 * self.ffn_dim;
            for r in 0..self.rows {
                let g = &self.gate_up[r * stride..r * stride + self.ffn_dim];
                let u = &self.gate_up[r * stride + self.ffn_dim..(r + 1) * stride];
                let dst = &mut self.out[r * self.ffn_dim..(r + 1) * self.ffn_dim];
                let (gv, gt) = S::as_simd_f32s(g);
                let (uv, ut) = S::as_simd_f32s(u);
                let (ov, ot) = S::as_mut_simd_f32s(dst);
                for ((o, &gi), &ui) in ov.iter_mut().zip(gv.iter()).zip(uv.iter()) {
                    *o = simd.mul_f32s(silu_f32s(simd, gi), ui);
                }
                for ((o, &gi), &ui) in ot.iter_mut().zip(gt.iter()).zip(ut.iter()) {
                    *o = silu(gi) * ui;
                }
            }
        }
    }
    arch.dispatch(Kernel {
        gate_up,
        rows,
        ffn_dim,
        out,
    });
}

/// 向量化逐行 GLU（对应 PyTorch `F.glu(up, dim=-1)`）：`a * sigmoid(b)`。
pub(in crate::engine::neural::backend::native) fn glu_rows(arch: Arch, up: &[f32], rows: usize, hidden: usize, out: &mut [f32]) {
    struct Kernel<'a> {
        up: &'a [f32],
        rows: usize,
        hidden: usize,
        out: &'a mut [f32],
    }
    impl WithSimd for Kernel<'_> {
        type Output = ();
        #[inline(always)]
        fn with_simd<S: Simd>(self, simd: S) {
            let stride = 2 * self.hidden;
            for r in 0..self.rows {
                let a = &self.up[r * stride..r * stride + self.hidden];
                let b = &self.up[r * stride + self.hidden..(r + 1) * stride];
                let dst = &mut self.out[r * self.hidden..(r + 1) * self.hidden];
                let (av, at) = S::as_simd_f32s(a);
                let (bv, bt) = S::as_simd_f32s(b);
                let (ov, ot) = S::as_mut_simd_f32s(dst);
                for ((o, &ai), &bi) in ov.iter_mut().zip(av.iter()).zip(bv.iter()) {
                    *o = simd.mul_f32s(ai, sigmoid_f32s(simd, bi));
                }
                for ((o, &ai), &bi) in ot.iter_mut().zip(at.iter()).zip(bt.iter()) {
                    *o = ai * sigmoid(bi);
                }
            }
        }
    }
    arch.dispatch(Kernel {
        up,
        rows,
        hidden,
        out,
    });
}

/// 编码器深度可分离 1D 卷积（零填充 `kernel / 2`，权重已转置为 `[kernel, hidden]`）+ 融合 `SiLU` 激活。
#[allow(clippy::too_many_arguments)]
pub(in crate::engine::neural::backend::native) fn depthwise_conv1d_silu(
    arch: Arch,
    x: &[f32],
    weight_kh: &[f32],
    bias: &[f32],
    seq_len: usize,
    hidden: usize,
    kernel: usize,
    out: &mut [f32],
) {
    struct Kernel<'a> {
        x: &'a [f32],
        weight_kh: &'a [f32],
        bias: &'a [f32],
        seq_len: usize,
        hidden: usize,
        kernel: usize,
        out: &'a mut [f32],
    }
    impl WithSimd for Kernel<'_> {
        type Output = ();
        #[inline(always)]
        fn with_simd<S: Simd>(self, simd: S) {
            let pad = (self.kernel / 2) as isize;
            let h = self.hidden;
            for t in 0..self.seq_len {
                let dst = &mut self.out[t * h..(t + 1) * h];
                dst.copy_from_slice(self.bias);
                let (dv, dt) = S::as_mut_simd_f32s(dst);
                for k in 0..self.kernel {
                    let src_t = (t as isize) + (k as isize) - pad;
                    if src_t < 0 || src_t >= self.seq_len as isize {
                        continue;
                    }
                    let src_row = &self.x[(src_t as usize) * h..((src_t as usize) + 1) * h];
                    let w_row = &self.weight_kh[k * h..(k + 1) * h];
                    let (sv, st) = S::as_simd_f32s(src_row);
                    let (wv, wt) = S::as_simd_f32s(w_row);
                    for ((d, &s), &w) in dv.iter_mut().zip(sv.iter()).zip(wv.iter()) {
                        *d = simd.mul_add_e_f32s(s, w, *d);
                    }
                    for ((d, &s), &w) in dt.iter_mut().zip(st.iter()).zip(wt.iter()) {
                        *d += s * w;
                    }
                }
                for d in dv.iter_mut() {
                    *d = silu_f32s(simd, *d);
                }
                for d in dt.iter_mut() {
                    *d = silu(*d);
                }
            }
        }
    }
    arch.dispatch(Kernel {
        x,
        weight_kh,
        bias,
        seq_len,
        hidden,
        kernel,
        out,
    });
}

/// 对单个头向量 `[hd]` 在指定位置应用偶奇交错 RoPE 旋转（LLVM 自动向量化优于显式栈拆偶奇）。
#[inline(always)]
pub(in crate::engine::neural::backend::native) fn apply_rope_vec(v: &mut [f32], cos_row: &[f32], sin_row: &[f32]) {
    let half = cos_row.len();
    for i in 0..half {
        let even = v[2 * i];
        let odd = v[2 * i + 1];
        let c = cos_row[i];
        let s = sin_row[i];
        v[2 * i] = even * c - odd * s;
        v[2 * i + 1] = even * s + odd * c;
    }
}

/// 向量化编码器 `x0_residual` 混合：`x[i] = lx * x[i] + l0 * x0[i]`。
pub(in crate::engine::neural::backend::native) fn blend_x0_residual_simd(
    arch: Arch,
    x: &mut [f32],
    x0: &[f32],
    lx: f32,
    l0: f32,
) {
    struct Kernel<'a> {
        x: &'a mut [f32],
        x0: &'a [f32],
        lx: f32,
        l0: f32,
    }
    impl WithSimd for Kernel<'_> {
        type Output = ();
        #[inline(always)]
        fn with_simd<S: Simd>(self, simd: S) {
            let lxv = simd.splat_f32s(self.lx);
            let l0v = simd.splat_f32s(self.l0);
            let (xv, xt) = S::as_mut_simd_f32s(self.x);
            let (x0v, x0t) = S::as_simd_f32s(self.x0);
            for (xi, &x0i) in xv.iter_mut().zip(x0v.iter()) {
                *xi = simd.mul_add_e_f32s(l0v, x0i, simd.mul_f32s(lxv, *xi));
            }
            for (xi, &x0i) in xt.iter_mut().zip(x0t.iter()) {
                *xi = self.lx * (*xi) + self.l0 * x0i;
            }
        }
    }
    arch.dispatch(Kernel { x, x0, lx, l0 });
}

/// 向量化原地缩放：`dst[i] *= factor`。
pub(in crate::engine::neural::backend::native) fn scale_slice_simd(
    arch: Arch,
    dst: &mut [f32],
    factor: f32,
) {
    struct Kernel<'a> {
        dst: &'a mut [f32],
        factor: f32,
    }
    impl WithSimd for Kernel<'_> {
        type Output = ();
        #[inline(always)]
        fn with_simd<S: Simd>(self, simd: S) {
            let fv = simd.splat_f32s(self.factor);
            let (dv, dt) = S::as_mut_simd_f32s(self.dst);
            for d in dv {
                *d = simd.mul_f32s(*d, fv);
            }
            for d in dt {
                *d *= self.factor;
            }
        }
    }
    arch.dispatch(Kernel { dst, factor });
}

/// 向量化逐行与固定向量点积：`out[r] = dot(mat[r], vec)`（用于 `frontier_score` 预计算）。
pub(in crate::engine::neural::backend::native) fn dot_f32_rows_vec_simd(
    arch: Arch,
    mat: &[f32],
    vec: &[f32],
    rows: usize,
    dim: usize,
    out: &mut [f32],
) {
    struct Kernel<'a> {
        mat: &'a [f32],
        vec: &'a [f32],
        rows: usize,
        dim: usize,
        out: &'a mut [f32],
    }
    impl WithSimd for Kernel<'_> {
        type Output = ();
        #[inline(always)]
        fn with_simd<S: Simd>(self, simd: S) {
            for r in 0..self.rows {
                self.out[r] = super::dot_f32_simd(
                    simd,
                    &self.mat[r * self.dim..(r + 1) * self.dim],
                    self.vec,
                );
            }
        }
    }
    arch.dispatch(Kernel {
        mat,
        vec,
        rows,
        dim,
        out,
    });
}

/// 单派发 DAG 编码器 Q/K/V 拆头、`qk_norm` 与按 `topo_depth` 施加 RoPE。
#[allow(clippy::too_many_arguments)]
pub(in crate::engine::neural::backend::native) fn split_and_rope_dag_qkv_simd(
    arch: Arch,
    qkv_gate_buf: &[f32],
    qkv_stride: usize,
    m: usize,
    heads: usize,
    hd: usize,
    qk_norm: bool,
    rms_eps: f32,
    rope_cos: &[f32],
    rope_sin: &[f32],
    topo_depth: &[u16],
    q_heads: &mut [f32],
    k_heads: &mut [f32],
    v_heads: &mut [f32],
) {
    struct Kernel<'a> {
        qkv_gate_buf: &'a [f32],
        qkv_stride: usize,
        m: usize,
        heads: usize,
        hd: usize,
        qk_norm: bool,
        rms_eps: f32,
        rope_cos: &'a [f32],
        rope_sin: &'a [f32],
        topo_depth: &'a [u16],
        q_heads: &'a mut [f32],
        k_heads: &'a mut [f32],
        v_heads: &'a mut [f32],
    }
    impl WithSimd for Kernel<'_> {
        type Output = ();
        #[inline(always)]
        fn with_simd<S: Simd>(self, simd: S) {
            let h_dim = self.heads * self.hd;
            let hd = self.hd;
            let half = hd / 2;
            for t in 0..self.m {
                let row = &self.qkv_gate_buf[t * self.qkv_stride..(t + 1) * self.qkv_stride];
                let dpos = self.topo_depth[t] as usize;
                let cos_r = &self.rope_cos[dpos * half..(dpos + 1) * half];
                let sin_r = &self.rope_sin[dpos * half..(dpos + 1) * half];
                for head in 0..self.heads {
                    let q_dst =
                        &mut self.q_heads[(head * self.m + t) * hd..(head * self.m + t + 1) * hd];
                    q_dst.copy_from_slice(&row[head * hd..(head + 1) * hd]);
                    if self.qk_norm {
                        unit_rms_norm_simd(simd, q_dst, self.rms_eps);
                    }
                    apply_rope_vec(q_dst, cos_r, sin_r);

                    let k_dst =
                        &mut self.k_heads[(head * self.m + t) * hd..(head * self.m + t + 1) * hd];
                    k_dst.copy_from_slice(&row[h_dim + head * hd..h_dim + (head + 1) * hd]);
                    if self.qk_norm {
                        unit_rms_norm_simd(simd, k_dst, self.rms_eps);
                    }
                    apply_rope_vec(k_dst, cos_r, sin_r);

                    let v_dst =
                        &mut self.v_heads[(head * self.m + t) * hd..(head * self.m + t + 1) * hd];
                    v_dst.copy_from_slice(&row[2 * h_dim + head * hd..2 * h_dim + (head + 1) * hd]);
                }
            }
        }
    }
    arch.dispatch(Kernel {
        qkv_gate_buf,
        qkv_stride,
        m,
        heads,
        hd,
        qk_norm,
        rms_eps,
        rope_cos,
        rope_sin,
        topo_depth,
        q_heads,
        k_heads,
        v_heads,
    });
}

/// 单派发 DAG 编码器跨注意力 K/V 拆头、`qk_norm` 与按 `topo_depth` 施加 RoPE。
#[allow(clippy::too_many_arguments)]
pub(in crate::engine::neural::backend::native) fn split_and_rope_dag_cross_kv_simd(
    arch: Arch,
    kv_flat: &[f32],
    m: usize,
    heads: usize,
    hd: usize,
    qk_norm: bool,
    rms_eps: f32,
    rope_cos: &[f32],
    rope_sin: &[f32],
    topo_depth: &[u16],
    k_out: &mut [f32],
    v_out: &mut [f32],
) {
    struct Kernel<'a> {
        kv_flat: &'a [f32],
        m: usize,
        heads: usize,
        hd: usize,
        qk_norm: bool,
        rms_eps: f32,
        rope_cos: &'a [f32],
        rope_sin: &'a [f32],
        topo_depth: &'a [u16],
        k_out: &'a mut [f32],
        v_out: &'a mut [f32],
    }
    impl WithSimd for Kernel<'_> {
        type Output = ();
        #[inline(always)]
        fn with_simd<S: Simd>(self, simd: S) {
            let hidden = self.heads * self.hd;
            let hd = self.hd;
            let half = hd / 2;
            for t in 0..self.m {
                let row = &self.kv_flat[t * 2 * hidden..(t + 1) * 2 * hidden];
                let dpos = self.topo_depth[t] as usize;
                let cos_r = &self.rope_cos[dpos * half..(dpos + 1) * half];
                let sin_r = &self.rope_sin[dpos * half..(dpos + 1) * half];
                for h in 0..self.heads {
                    let k_dst = &mut self.k_out[(h * self.m + t) * hd..(h * self.m + t + 1) * hd];
                    k_dst.copy_from_slice(&row[h * hd..(h + 1) * hd]);
                    if self.qk_norm {
                        unit_rms_norm_simd(simd, k_dst, self.rms_eps);
                    }
                    apply_rope_vec(k_dst, cos_r, sin_r);

                    let v_dst = &mut self.v_out[(h * self.m + t) * hd..(h * self.m + t + 1) * hd];
                    v_dst.copy_from_slice(&row[hidden + h * hd..hidden + (h + 1) * hd]);
                }
            }
        }
    }
    arch.dispatch(Kernel {
        kv_flat,
        m,
        heads,
        hd,
        qk_norm,
        rms_eps,
        rope_cos,
        rope_sin,
        topo_depth,
        k_out,
        v_out,
    });
}

/// 单派发 DAG 稀疏沿边特征聚合（CSR 邻接表）：单入度零乘加直接拷贝，多入度 SIMD FMA。
#[allow(clippy::too_many_arguments)]
pub(in crate::engine::neural::backend::native) fn agg_dag_sparse_simd(
    arch: Arch,
    offsets: &[usize],
    edges: &[usize],
    src: &[f32],
    et_w: Option<[f32; 3]>,
    edge_types: &[u8],
    m: usize,
    h_dim: usize,
    dst: &mut [f32],
) {
    struct Kernel<'a> {
        offsets: &'a [usize],
        edges: &'a [usize],
        src: &'a [f32],
        et_w: Option<[f32; 3]>,
        edge_types: &'a [u8],
        m: usize,
        h_dim: usize,
        dst: &'a mut [f32],
    }
    impl WithSimd for Kernel<'_> {
        type Output = ();
        #[inline(always)]
        fn with_simd<S: Simd>(self, simd: S) {
            let h = self.h_dim;
            for idx in 0..self.m {
                let start = self.offsets[idx];
                let end = self.offsets[idx + 1];
                let deg = end - start;
                let out_row = &mut self.dst[idx * h..(idx + 1) * h];
                if deg == 0 {
                    out_row.fill(0.0);
                    continue;
                }
                if deg == 1 {
                    let j = self.edges[start];
                    out_row.copy_from_slice(&self.src[j * h..(j + 1) * h]);
                    continue;
                }
                let nbrs = &self.edges[start..end];
                let (ov, ot) = S::as_mut_simd_f32s(out_row);
                if let Some(ew) = self.et_w {
                    let mut w_sum = 0.0f32;
                    for &j in nbrs {
                        w_sum += ew[(self.edge_types[j] as usize).min(2)];
                    }
                    let inv = 1.0 / w_sum.max(1e-6);
                    let j0 = nbrs[0];
                    let w0 = ew[(self.edge_types[j0] as usize).min(2)] * inv;
                    let w0v = simd.splat_f32s(w0);
                    let (s0v, s0t) = S::as_simd_f32s(&self.src[j0 * h..(j0 + 1) * h]);
                    for (o, &sv) in ov.iter_mut().zip(s0v.iter()) {
                        *o = simd.mul_f32s(w0v, sv);
                    }
                    for (o, &sv) in ot.iter_mut().zip(s0t.iter()) {
                        *o = w0 * sv;
                    }
                    for &j in &nbrs[1..] {
                        let w = ew[(self.edge_types[j] as usize).min(2)] * inv;
                        let wv = simd.splat_f32s(w);
                        let (sv, st) = S::as_simd_f32s(&self.src[j * h..(j + 1) * h]);
                        for (o, &s) in ov.iter_mut().zip(sv.iter()) {
                            *o = simd.mul_add_e_f32s(wv, s, *o);
                        }
                        for (o, &s) in ot.iter_mut().zip(st.iter()) {
                            *o += w * s;
                        }
                    }
                } else {
                    let inv = 1.0 / (deg as f32);
                    let inv_v = simd.splat_f32s(inv);
                    let j0 = nbrs[0];
                    let (s0v, s0t) = S::as_simd_f32s(&self.src[j0 * h..(j0 + 1) * h]);
                    for (o, &sv) in ov.iter_mut().zip(s0v.iter()) {
                        *o = simd.mul_f32s(inv_v, sv);
                    }
                    for (o, &sv) in ot.iter_mut().zip(s0t.iter()) {
                        *o = inv * sv;
                    }
                    for &j in &nbrs[1..] {
                        let (sv, st) = S::as_simd_f32s(&self.src[j * h..(j + 1) * h]);
                        for (o, &s) in ov.iter_mut().zip(sv.iter()) {
                            *o = simd.mul_add_e_f32s(inv_v, s, *o);
                        }
                        for (o, &s) in ot.iter_mut().zip(st.iter()) {
                            *o += inv * s;
                        }
                    }
                }
            }
        }
    }
    arch.dispatch(Kernel {
        offsets,
        edges,
        src,
        et_w,
        edge_types,
        m,
        h_dim,
        dst,
    });
}

/// 单派发 5-tap DAG Graph-Conv 逐通道混合与融合 `SiLU` 激活。
#[allow(clippy::too_many_arguments)]
pub(in crate::engine::neural::backend::native) fn graph_conv5_mix_silu_simd(
    arch: Arch,
    zm2: &[f32],
    zm1: &[f32],
    z0: &[f32],
    zp1: &[f32],
    zp2: &[f32],
    dw_w: &[f32],
    dw_b: &[f32],
    m: usize,
    h_dim: usize,
    out: &mut [f32],
) {
    struct Kernel<'a> {
        zm2: &'a [f32],
        zm1: &'a [f32],
        z0: &'a [f32],
        zp1: &'a [f32],
        zp2: &'a [f32],
        dw_w: &'a [f32],
        dw_b: &'a [f32],
        m: usize,
        h_dim: usize,
        out: &'a mut [f32],
    }
    impl WithSimd for Kernel<'_> {
        type Output = ();
        #[inline(always)]
        fn with_simd<S: Simd>(self, simd: S) {
            let h = self.h_dim;
            let (w0v, w0t) = S::as_simd_f32s(&self.dw_w[0..h]);
            let (w1v, w1t) = S::as_simd_f32s(&self.dw_w[h..2 * h]);
            let (w2v, w2t) = S::as_simd_f32s(&self.dw_w[2 * h..3 * h]);
            let (w3v, w3t) = S::as_simd_f32s(&self.dw_w[3 * h..4 * h]);
            let (w4v, w4t) = S::as_simd_f32s(&self.dw_w[4 * h..5 * h]);
            let (bv, bt) = S::as_simd_f32s(self.dw_b);
            for idx in 0..self.m {
                let off = idx * h;
                let end = off + h;
                let (m2v, m2t) = S::as_simd_f32s(&self.zm2[off..end]);
                let (m1v, m1t) = S::as_simd_f32s(&self.zm1[off..end]);
                let (z0v, z0t) = S::as_simd_f32s(&self.z0[off..end]);
                let (p1v, p1t) = S::as_simd_f32s(&self.zp1[off..end]);
                let (p2v, p2t) = S::as_simd_f32s(&self.zp2[off..end]);
                let (ov, ot) = S::as_mut_simd_f32s(&mut self.out[off..end]);
                for i in 0..ov.len() {
                    let mut v = simd.mul_add_e_f32s(m2v[i], w0v[i], bv[i]);
                    v = simd.mul_add_e_f32s(m1v[i], w1v[i], v);
                    v = simd.mul_add_e_f32s(z0v[i], w2v[i], v);
                    v = simd.mul_add_e_f32s(p1v[i], w3v[i], v);
                    v = simd.mul_add_e_f32s(p2v[i], w4v[i], v);
                    ov[i] = silu_f32s(simd, v);
                }
                for i in 0..ot.len() {
                    let v = m2t[i] * w0t[i]
                        + m1t[i] * w1t[i]
                        + z0t[i] * w2t[i]
                        + p1t[i] * w3t[i]
                        + p2t[i] * w4t[i]
                        + bt[i];
                    ot[i] = silu(v);
                }
            }
        }
    }
    arch.dispatch(Kernel {
        zm2,
        zm1,
        z0,
        zp1,
        zp2,
        dw_w,
        dw_b,
        m,
        h_dim,
        out,
    });
}

/// 单派发 `EdgeRouterHead` 多分支束点积 + softcap + log_softmax（零堆分配，写入扁平 `lps_flat`）。
#[allow(clippy::too_many_arguments)]
pub(in crate::engine::neural::backend::native) fn score_dag_router_edges_simd(
    arch: Arch,
    router_q: &[f32],
    router_k_scaled: &[f32],
    branch_bis: &[usize],
    out_edges: &[&[usize]],
    h_dim: usize,
    softcap: f32,
    beam_lp_offsets: &[usize],
    lps_flat: &mut [f32],
) {
    struct Kernel<'a> {
        router_q: &'a [f32],
        router_k_scaled: &'a [f32],
        branch_bis: &'a [usize],
        out_edges: &'a [&'a [usize]],
        h_dim: usize,
        softcap: f32,
        beam_lp_offsets: &'a [usize],
        lps_flat: &'a mut [f32],
    }
    impl WithSimd for Kernel<'_> {
        type Output = ();
        #[inline(always)]
        fn with_simd<S: Simd>(self, simd: S) {
            let h = self.h_dim;
            let inv_cap = if self.softcap > 0.0 {
                1.0 / self.softcap
            } else {
                0.0
            };
            for (r, &b) in self.branch_bis.iter().enumerate() {
                let q = &self.router_q[r * h..(r + 1) * h];
                let oe = self.out_edges[b];
                let off = self.beam_lp_offsets[b];
                let dst = &mut self.lps_flat[off..off + oe.len()];
                let mut max_l = f32::NEG_INFINITY;
                for (k_idx, &ni) in oe.iter().enumerate() {
                    let k = &self.router_k_scaled[ni * h..(ni + 1) * h];
                    let mut z = super::dot_f32_simd(simd, q, k);
                    if self.softcap > 0.0 {
                        z = self.softcap * (z * inv_cap).tanh();
                    }
                    if z > max_l {
                        max_l = z;
                    }
                    dst[k_idx] = z;
                }
                let mut sum_e = 0.0f32;
                for &z in dst.iter() {
                    sum_e += (z - max_l).exp();
                }
                let lse = max_l + sum_e.ln();
                for z in dst.iter_mut() {
                    *z -= lse;
                }
            }
        }
    }
    arch.dispatch(Kernel {
        router_q,
        router_k_scaled,
        branch_bis,
        out_edges,
        h_dim,
        softcap,
        beam_lp_offsets,
        lps_flat,
    });
}

