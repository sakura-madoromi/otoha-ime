//! WinUI 3 / Fluent 2 双阻尼解析物理弹簧、防抖面板、前缀纠错微光与二维矩阵动效状态机。

use crate::layout::LogicalRect;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Easing {
    /// WinUI 3 Decelerate: cubic-bezier(0.1, 0.9, 0.2, 1.0)
    FluentDecel,
    /// Fluent Spring Glide: cubic-bezier(0.16, 1.0, 0.3, 1.0)
    FluentSpring,
    /// 平滑衰减（用于青蓝/微樱柔光与光标脉冲淡出）
    EaseOutQuad,
    /// WinUI 3 极短退场加速曲线（Accelerate）
    EaseInQuad,
}

impl Easing {
    pub fn sample(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        if t <= 0.0 {
            return 0.0;
        }
        if t >= 1.0 {
            return 1.0;
        }
        match self {
            Self::FluentDecel => solve_cubic_bezier(0.1, 0.9, 0.2, 1.0, t),
            Self::FluentSpring => solve_cubic_bezier(0.16, 1.0, 0.3, 1.0, t),
            Self::EaseOutQuad => 1.0 - (1.0 - t) * (1.0 - t),
            Self::EaseInQuad => t * t,
        }
    }
}

/// 求解以 (0,0)-(x1,y1)-(x2,y2)-(1,1) 定义的三次贝塞尔时间曲线 y(x=t)。
fn solve_cubic_bezier(x1: f32, y1: f32, x2: f32, y2: f32, target_x: f32) -> f32 {
    let sample_x = |u: f32| -> f32 {
        let inv = 1.0 - u;
        3.0 * inv * inv * u * x1 + 3.0 * inv * u * u * x2 + u * u * u
    };
    let sample_dx = |u: f32| -> f32 {
        let inv = 1.0 - u;
        3.0 * inv * inv * x1 + 6.0 * inv * u * (x2 - x1) + 3.0 * u * u * (1.0 - x2)
    };
    let sample_y = |u: f32| -> f32 {
        let inv = 1.0 - u;
        3.0 * inv * inv * u * y1 + 3.0 * inv * u * u * y2 + u * u * u
    };

    let mut u = target_x;
    for _ in 0..6 {
        let err = sample_x(u) - target_x;
        if err.abs() < 1e-5 {
            break;
        }
        let d = sample_dx(u);
        if d.abs() < 1e-5 {
            break;
        }
        u = (u - err / d).clamp(0.0, 1.0);
    }
    // 兜底二分精修保证单调收敛
    if (sample_x(u) - target_x).abs() > 1e-4 {
        let mut lo = 0.0_f32;
        let mut hi = 1.0_f32;
        for _ in 0..10 {
            let mid = 0.5 * (lo + hi);
            if sample_x(mid) < target_x {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        u = 0.5 * (lo + hi);
    }
    sample_y(u).clamp(0.0, 1.0)
}

#[derive(Debug, Clone, Copy)]
pub struct Tween {
    from: f32,
    to: f32,
    start_ms: u64,
    duration_ms: u64,
    easing: Easing,
}

impl Tween {
    pub const fn constant(v: f32) -> Self {
        Self {
            from: v,
            to: v,
            start_ms: 0,
            duration_ms: 0,
            easing: Easing::FluentDecel,
        }
    }

    pub fn snap(&mut self, v: f32) {
        self.from = v;
        self.to = v;
        self.duration_ms = 0;
    }

    pub fn value(&self, now_ms: u64) -> f32 {
        if self.duration_ms == 0 || (self.to - self.from).abs() < 1e-3 {
            return self.to;
        }
        let elapsed = now_ms.saturating_sub(self.start_ms);
        if elapsed >= self.duration_ms {
            return self.to;
        }
        let p = self.easing.sample(elapsed as f32 / self.duration_ms as f32);
        self.from + (self.to - self.from) * p
    }

    pub fn is_active(&self, now_ms: u64) -> bool {
        if self.duration_ms == 0 || (self.to - self.from).abs() < 1e-3 {
            return false;
        }
        now_ms.saturating_sub(self.start_ms) < self.duration_ms
    }

    pub fn start(&mut self, from: f32, to: f32, now_ms: u64, duration_ms: u64, easing: Easing) {
        if duration_ms == 0 || (to - from).abs() < 1e-3 {
            self.snap(to);
            return;
        }
        self.from = from;
        self.to = to;
        self.start_ms = now_ms;
        self.duration_ms = duration_ms;
        self.easing = easing;
    }
}

/// 广义解析解二阶弹簧（支持临界阻尼 ζ = 1.0 零过冲与轻微欠阻尼 0 < ζ < 1 细腻弹性余韵）。
/// 连打或快速选词切换目标时保持速度守恒，任意时间步长数值稳定。
#[derive(Debug, Clone, Copy)]
pub struct Spring {
    pos: f32,
    vel: f32,
    target: f32,
    omega: f32,
    zeta: f32,
    last_ms: u64,
    active: bool,
}

impl Spring {
    pub const fn constant(v: f32) -> Self {
        Self {
            pos: v,
            vel: 0.0,
            target: v,
            omega: 36.0,
            zeta: 1.0,
            last_ms: 0,
            active: false,
        }
    }

    pub fn snap(&mut self, v: f32, now_ms: u64) {
        self.pos = v;
        self.vel = 0.0;
        self.target = v;
        self.last_ms = now_ms;
        self.active = false;
    }

    pub fn target(&self) -> f32 {
        self.target
    }

    /// 精确推进至 `now_ms`（同毫秒重复调用幂等，无额外误差）。
    pub fn evaluate(&self, now_ms: u64) -> (f32, f32, bool) {
        if !self.active {
            return (self.target, 0.0, false);
        }
        let dt_ms = now_ms.saturating_sub(self.last_ms);
        if dt_ms == 0 {
            return (self.pos, self.vel, true);
        }
        if dt_ms >= 2000 {
            return (self.target, 0.0, false);
        }
        let dt = (dt_ms as f32) * 0.001;
        let w = self.omega;
        let z = self.zeta.clamp(0.2, 1.0);
        let x0 = self.pos - self.target;
        let v0 = self.vel;

        let (x, v) = if z >= 0.999 {
            // 临界阻尼解析解（零过冲）
            let exp = (-w * dt).exp();
            let coeff = v0 + w * x0;
            ((x0 + coeff * dt) * exp, (v0 - coeff * w * dt) * exp)
        } else {
            // 欠阻尼解析解（提供克制的单次弹性余韵，速度守恒）
            let wd = w * (1.0 - z * z).sqrt();
            let exp = (-z * w * dt).exp();
            let (sin, cos) = (wd * dt).sin_cos();
            let b = (v0 + z * w * x0) / wd;
            let x = exp * (x0 * cos + b * sin);
            let v = exp * ((b * wd - x0 * z * w) * cos - (x0 * wd + b * z * w) * sin);
            (x, v)
        };

        if x.abs() < 0.25 && v.abs() < 4.0 {
            (self.target, 0.0, false)
        } else {
            (self.target + x, v, true)
        }
    }

    pub fn advance(&mut self, now_ms: u64) {
        if !self.active || now_ms <= self.last_ms {
            return;
        }
        let (p, v, still_active) = self.evaluate(now_ms);
        self.pos = p;
        self.vel = v;
        self.active = still_active;
        self.last_ms = now_ms;
    }

    pub fn value(&self, now_ms: u64) -> f32 {
        self.evaluate(now_ms).0
    }

    pub fn velocity(&self, now_ms: u64) -> f32 {
        self.evaluate(now_ms).1
    }

    pub fn is_active(&self, now_ms: u64) -> bool {
        self.evaluate(now_ms).2
    }

    /// 临界阻尼速度守恒重定位。
    pub fn retarget(&mut self, new_target: f32, now_ms: u64, omega: f32, immediate: bool) {
        self.retarget_with_damping(new_target, now_ms, omega, 1.0, immediate);
    }

    /// 指定阻尼比的速度守恒重定位：先将弹簧推进到 `now_ms` 继承实时位置与速度，再无缝转向 `new_target`。
    pub fn retarget_with_damping(
        &mut self,
        new_target: f32,
        now_ms: u64,
        omega: f32,
        zeta: f32,
        immediate: bool,
    ) {
        if immediate || omega <= 0.0 {
            self.snap(new_target, now_ms);
            return;
        }
        self.advance(now_ms);
        if !self.active && (self.pos - new_target).abs() < 0.25 {
            self.snap(new_target, now_ms);
            return;
        }
        self.target = new_target;
        self.omega = omega;
        self.zeta = zeta.clamp(0.2, 1.0);
        self.last_ms = now_ms;
        self.active = true;
    }
}

/// 单次前文纠错最多支持的不连续差异段数（定长零堆分配，避免夹杂未改动字连片误闪）。
pub const MAX_DIFF_SPANS: usize = 3;

/// 候选 #0 原地替换（如 Tab 整句轮换）或停手后前文净纠错时的局部差异字动画状态。
#[derive(Debug, Clone, Copy)]
pub struct DiffSpanAnim {
    pub spans: [(usize, usize); MAX_DIFF_SPANS],
    pub span_count: usize,
    pub start_ms: u64,
    pub lift_duration_ms: u64,
    pub glow_duration_ms: u64,
    pub lift_px: f32,
    pub glow_peak_mul: f32,
}

impl DiffSpanAnim {
    pub fn single(
        start_byte: usize,
        end_byte: usize,
        start_ms: u64,
        lift_duration_ms: u64,
        glow_duration_ms: u64,
        lift_px: f32,
        glow_peak_mul: f32,
    ) -> Self {
        let mut spans = [(0, 0); MAX_DIFF_SPANS];
        spans[0] = (start_byte, end_byte);
        Self {
            spans,
            span_count: 1,
            start_ms,
            lift_duration_ms,
            glow_duration_ms,
            lift_px,
            glow_peak_mul,
        }
    }

    pub fn active_spans(&self) -> &[(usize, usize)] {
        &self.spans[..self.span_count.min(MAX_DIFF_SPANS)]
    }

    pub fn lift_offset_y(&self, now_ms: u64) -> f32 {
        if self.lift_duration_ms == 0 || self.lift_px <= 0.0 {
            return 0.0;
        }
        let elapsed = now_ms.saturating_sub(self.start_ms);
        if elapsed >= self.lift_duration_ms {
            return 0.0;
        }
        let p = Easing::FluentDecel.sample(elapsed as f32 / self.lift_duration_ms as f32);
        self.lift_px * (1.0 - p)
    }

    pub fn glyph_alpha(&self, now_ms: u64) -> f32 {
        if self.lift_duration_ms == 0 {
            return 1.0;
        }
        let elapsed = now_ms.saturating_sub(self.start_ms);
        if elapsed >= self.lift_duration_ms {
            return 1.0;
        }
        let p = Easing::FluentDecel.sample(elapsed as f32 / self.lift_duration_ms as f32);
        let min_alpha = (1.0 - 0.55 * (self.lift_px / 3.5).clamp(0.0, 1.0)).clamp(0.45, 0.92);
        min_alpha + (1.0 - min_alpha) * p
    }

    pub fn glow_intensity(&self, now_ms: u64) -> f32 {
        if self.glow_duration_ms == 0 || self.glow_peak_mul <= 0.0 {
            return 0.0;
        }
        let elapsed = now_ms.saturating_sub(self.start_ms);
        if elapsed >= self.glow_duration_ms {
            return 0.0;
        }
        let t = elapsed as f32 / self.glow_duration_ms as f32;
        // 前 18% 快速亮起，后 82% 平滑衰减至 0
        let raw = if t < 0.18 {
            Easing::FluentDecel.sample(t / 0.18)
        } else {
            1.0 - Easing::EaseOutQuad.sample((t - 0.18) / 0.82)
        };
        (raw * self.glow_peak_mul).clamp(0.0, 1.0)
    }

    pub fn overlaps_any(&self, other: &[(usize, usize)]) -> bool {
        self.active_spans().iter().any(|&(a0, a1)| {
            other.iter().any(|&(b0, b1)| a1 > b0 && a0 < b1)
        })
    }

    pub fn is_active(&self, now_ms: u64) -> bool {
        let total = self.lift_duration_ms.max(self.glow_duration_ms);
        self.span_count > 0 && total > 0 && now_ms.saturating_sub(self.start_ms) < total
    }
}

/// 精确计算 `curr` 相对于 `prev` 的最小 Unicode 标量差异字节区间 `[start_byte, end_byte)`。
/// 用于同长原地替换（如 Tab 整句轮换）的局部差异微动效。
pub fn compute_utf8_diff_span(prev: &str, curr: &str) -> Option<(usize, usize)> {
    if prev.is_empty() || curr.is_empty() || prev == curr {
        return None;
    }
    let prev_chars: Vec<(usize, char)> = prev.char_indices().collect();
    let curr_chars: Vec<(usize, char)> = curr.char_indices().collect();

    let mut prefix = 0usize;
    while prefix < prev_chars.len()
        && prefix < curr_chars.len()
        && prev_chars[prefix].1 == curr_chars[prefix].1
    {
        prefix += 1;
    }

    let mut prev_tail = prev_chars.len();
    let mut curr_tail = curr_chars.len();
    while prev_tail > prefix
        && curr_tail > prefix
        && prev_chars[prev_tail - 1].1 == curr_chars[curr_tail - 1].1
    {
        prev_tail -= 1;
        curr_tail -= 1;
    }

    if prefix >= curr_tail {
        return None;
    }

    let start_byte = curr_chars[prefix].0;
    let end_byte = if curr_tail < curr_chars.len() {
        curr_chars[curr_tail].0
    } else {
        curr.len()
    };

    if start_byte < end_byte {
        Some((start_byte, end_byte))
    } else {
        None
    }
}

/// 前文自动纠错命中的精确不连续字节区间集合（最多 3 段）及最远端改写距句尾（光标）的字符距离。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PrefixRevision {
    pub spans: [(usize, usize); MAX_DIFF_SPANS],
    pub span_count: usize,
    pub dist_from_end: usize,
}

impl PrefixRevision {
    pub fn active_spans(&self) -> &[(usize, usize)] {
        &self.spans[..self.span_count.min(MAX_DIFF_SPANS)]
    }
}

/// 检测连续追加打字时神经模型对「已成型前文」的局部动态纠错段（支持多段独立高亮、排除末尾正在拼写的字）。
/// - 当候选字数增加（`curr_len > prev_len`）：检查旧候选全部 `prev_len` 个已成型前文；
/// - 当候选字数不变或因音节合并微减（`curr_len <= prev_len`）：排除末尾正在敲写的最后一个字，检查前 `curr_len - 1` 个已成型前文；
/// - 逐字收集连续改写段（最多 `MAX_DIFF_SPANS` 段），确保两处不连续改写不会连带点亮中间未变动字；
/// - 若无共同锚点字、改动段数过多或长句超过半数发生错位重排，返回 `None` 避免整句大面积闪烁。
pub fn compute_prefix_revision(prev: &str, curr: &str) -> Option<PrefixRevision> {
    if prev.is_empty() || curr.is_empty() {
        return None;
    }
    let prev_chars: Vec<(usize, char)> = prev.char_indices().collect();
    let curr_chars: Vec<(usize, char)> = curr.char_indices().collect();
    let prev_len = prev_chars.len();
    let curr_len = curr_chars.len();
    let compare_len = if curr_len > prev_len {
        prev_len
    } else {
        curr_len.saturating_sub(1).min(prev_len)
    };
    if compare_len < 2 {
        return None;
    }

    let mut spans = [(0usize, 0usize); MAX_DIFF_SPANS];
    let mut span_count = 0usize;
    let mut same_count = 0usize;
    let mut changed_count = 0usize;
    let mut first_seg_end_char = 0usize;

    let mut i = 0usize;
    while i < compare_len {
        if prev_chars[i].1 == curr_chars[i].1 {
            same_count += 1;
            i += 1;
            continue;
        }
        let seg_start = i;
        while i < compare_len && prev_chars[i].1 != curr_chars[i].1 {
            changed_count += 1;
            i += 1;
        }
        let seg_end = i;
        if span_count >= MAX_DIFF_SPANS {
            // 改写过于零碎分散，视为整句重排不闪烁
            return None;
        }
        let start_byte = curr_chars[seg_start].0;
        let end_byte = if seg_end < curr_len {
            curr_chars[seg_end].0
        } else {
            curr.len()
        };
        if start_byte < end_byte {
            if span_count == 0 {
                first_seg_end_char = seg_end;
            }
            spans[span_count] = (start_byte, end_byte);
            span_count += 1;
        }
    }

    if span_count == 0 || same_count == 0 {
        return None;
    }
    if compare_len >= 4 && changed_count * 2 > compare_len {
        return None;
    }

    Some(PrefixRevision {
        spans,
        span_count,
        dist_from_end: curr_len.saturating_sub(first_seg_end_char).max(1),
    })
}

/// 根据前文改写位置距句尾（光标）的字符距离构造渐进强度的差异动效：
/// - `dist == 1`（紧贴光标）：零垂直跳动、仅极淡底纹，不干扰当前视线焦点；
/// - `dist >= 2`：随距离平滑增强上浮幅度与柔光显著度，远端（`>= 4`）清晰提示前文翻盘。
fn build_prefix_revision_anim(rev: PrefixRevision, now_ms: u64) -> DiffSpanAnim {
    if rev.dist_from_end <= 1 {
        return DiffSpanAnim {
            spans: rev.spans,
            span_count: rev.span_count,
            start_ms: now_ms,
            lift_duration_ms: 0,
            glow_duration_ms: PREFIX_NEAR_GLOW_MS,
            lift_px: 0.0,
            glow_peak_mul: 0.26,
        };
    }
    let far = ((rev.dist_from_end - 1) as f32 / 3.0).clamp(0.0, 1.0);
    DiffSpanAnim {
        spans: rev.spans,
        span_count: rev.span_count,
        start_ms: now_ms,
        lift_duration_ms: 110 + (35.0 * far).round() as u64,
        glow_duration_ms: 210 + (90.0 * far).round() as u64,
        lift_px: 0.7 + 1.5 * far,
        glow_peak_mul: 0.42 + 0.50 * far,
    }
}

/// 计算剥离分词撇号与空格后的有效预编辑字符数，避免音节合并增减 `'` 干扰追加/退格判定。
fn effective_preedit_len(preedit: &str) -> usize {
    preedit
        .chars()
        .filter(|&c| c != '\'' && c != ' ')
        .count()
}

pub const ENTRANCE_MS: u64 = 135;
pub const ENTRANCE_INITIAL_ALPHA: f32 = 0.35;
pub const EXIT_MS: u64 = 75;
pub const COMMIT_EXIT_MS: u64 = 65;

/// 轻量平衡档位（Lite）动画时长、初态与高速临界阻尼参数。
pub const LITE_ENTRANCE_MS: u64 = 85;
pub const LITE_ENTRANCE_INITIAL_ALPHA: f32 = 0.65;
pub const LITE_ENTRANCE_OFFSET_Y_PX: f32 = 2.5;
pub const LITE_PANEL_OMEGA: f32 = 72.0;
pub const LITE_PILL_OMEGA: f32 = 64.0;
pub const LITE_MATRIX_EXPAND_MS: u64 = 100;
pub const LITE_MATRIX_OMEGA: f32 = 68.0;

/// 候选框三档性能感知动效档位。
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MotionTier {
    /// 完整 Fluent 2 动效
    #[default]
    Full = 0,
    /// 轻量平衡档（缩短入场、取消退场与装饰动画、采用高速临界阻尼）
    Lite = 1,
    /// 减弱动态效果（所有状态直接落位，无后续补间帧）
    Reduced = 2,
}

/// 单行面板外框严格临界阻尼（零过冲），采用非对称刚度与高速微缩防抖。
pub const PANEL_EXPAND_OMEGA: f32 = 54.0;
pub const PANEL_SHRINK_OMEGA: f32 = 34.0;
pub const PANEL_MICRO_SHRINK_OMEGA: f32 = 22.0;
pub const PANEL_SHRINK_HOLD_MS: u64 = 140;
pub const PANEL_MICRO_SHRINK_PX: f32 = 6.0;

/// 焦点胶囊切选采用轻微欠阻尼（~2.0% / ~1–2px 细腻弹性余韵）；连打词长变化保持临界阻尼零过冲。
pub const PILL_SWITCH_OMEGA: f32 = 36.0;
pub const PILL_SWITCH_ZETA: f32 = 0.78;
pub const PILL_TYPING_OMEGA: f32 = 46.0;

pub const CARET_SPRING_OMEGA: f32 = 50.0;
pub const PREEDIT_SCROLL_OMEGA: f32 = 50.0;
pub const CARET_PULSE_MS: u64 = 140;
pub const HOVER_FADE_MS: u64 = 85;
pub const PAGE_GLIDE_MS: u64 = 90;

pub const DIFF_LIFT_MS: u64 = 145;
pub const DIFF_GLOW_MS: u64 = 280;
/// 紧贴光标（dist == 1）极淡底纹持续时长、近处冷却窗口与同位置拉锯防重燃窗口。
pub const PREFIX_NEAR_GLOW_MS: u64 = 165;
pub const PREFIX_NEAR_COOLDOWN_MS: u64 = 180;
pub const PREFIX_SAME_SPAN_COOLDOWN_MS: u64 = 280;

/// 二维矩阵面板与胶囊弹簧参数（胶囊采用轻微欠阻尼，面板严格临界阻尼）。
pub const MATRIX_EXPAND_MS: u64 = 190;
pub const MATRIX_COLLAPSE_MS: u64 = 90;
pub const MATRIX_PILL_OMEGA: f32 = 44.0;
pub const MATRIX_PILL_ZETA: f32 = 0.78;
pub const MATRIX_PANEL_EXPAND_OMEGA: f32 = 36.0;
pub const MATRIX_PANEL_RESIZE_OMEGA: f32 = 42.0;
pub const MATRIX_RETURN_OMEGA: f32 = 44.0;
pub const MATRIX_VIEWPORT_SLIDE_MS: u64 = 100;
pub const MATRIX_COL_SCROLL_MS: u64 = 95;

/// 退场语义：普通取消（Esc/退格/失焦）轻沉消散，上屏确认极轻上浮消散。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExitReason {
    #[default]
    Cancel = 0,
    Commit = 1,
}

/// 2D 矩形速度守恒弹簧：用于二维矩阵高亮胶囊在宽词块格与窄单字格间平滑弹性滑移。
#[derive(Debug, Clone, Copy)]
pub struct RectSpring2D {
    pub x: Spring,
    pub y: Spring,
    pub w: Spring,
    pub h: Spring,
    pub visible: bool,
}

impl Default for RectSpring2D {
    fn default() -> Self {
        Self::hidden()
    }
}

impl RectSpring2D {
    pub const fn hidden() -> Self {
        Self {
            x: Spring::constant(0.0),
            y: Spring::constant(0.0),
            w: Spring::constant(0.0),
            h: Spring::constant(0.0),
            visible: false,
        }
    }

    pub fn snap(&mut self, rect: (f32, f32, f32, f32), now_ms: u64) {
        self.x.snap(rect.0, now_ms);
        self.y.snap(rect.1, now_ms);
        self.w.snap(rect.2, now_ms);
        self.h.snap(rect.3, now_ms);
        self.visible = true;
    }

    pub fn hide(&mut self) {
        self.visible = false;
    }

    pub fn freeze(&mut self, now_ms: u64) {
        if let Some(rect) = self.value(now_ms) {
            self.snap(rect, now_ms);
        }
    }

    /// 速度守恒重定位：连按方向键时完整保留当前动量。
    pub fn retarget(
        &mut self,
        target: (f32, f32, f32, f32),
        now_ms: u64,
        omega: f32,
        zeta: f32,
        immediate: bool,
    ) {
        if !self.visible || immediate || omega <= 0.0 {
            self.snap(target, now_ms);
            return;
        }
        self.x
            .retarget_with_damping(target.0, now_ms, omega, zeta, false);
        self.y
            .retarget_with_damping(target.1, now_ms, omega, zeta, false);
        self.w
            .retarget_with_damping(target.2, now_ms, omega, zeta, false);
        self.h
            .retarget_with_damping(target.3, now_ms, omega, zeta, false);
        self.visible = true;
    }

    pub fn value(&self, now_ms: u64) -> Option<(f32, f32, f32, f32)> {
        if !self.visible {
            return None;
        }
        Some((
            self.x.value(now_ms),
            self.y.value(now_ms),
            self.w.value(now_ms).max(0.0),
            self.h.value(now_ms).max(0.0),
        ))
    }

    pub fn is_active(&self, now_ms: u64) -> bool {
        self.visible
            && (self.x.is_active(now_ms)
                || self.y.is_active(now_ms)
                || self.w.is_active(now_ms)
                || self.h.is_active(now_ms))
    }
}

/// 单个悬停底纹绘制条目（支持新项淡入与旧项淡出双通道叠加）。
#[derive(Debug, Clone, Copy)]
pub struct HoverRectOverlay {
    pub rect: LogicalRect,
    pub alpha: f32,
}

#[derive(Debug, Clone, Copy)]
pub struct HoverTransition {
    active_rect: Option<LogicalRect>,
    active_alpha: Tween,
    fading_rect: Option<LogicalRect>,
    fading_alpha: Tween,
}

impl Default for HoverTransition {
    fn default() -> Self {
        Self {
            active_rect: None,
            active_alpha: Tween::constant(0.0),
            fading_rect: None,
            fading_alpha: Tween::constant(0.0),
        }
    }
}

fn rect_approx_eq(a: LogicalRect, b: LogicalRect) -> bool {
    (a.x - b.x).abs() < 0.5
        && (a.y - b.y).abs() < 0.5
        && (a.w - b.w).abs() < 0.5
        && (a.h - b.h).abs() < 0.5
}

impl HoverTransition {
    pub fn clear(&mut self) {
        self.active_rect = None;
        self.active_alpha.snap(0.0);
        self.fading_rect = None;
        self.fading_alpha.snap(0.0);
    }

    /// 布局微调后同步当前活跃悬停框坐标而不重置淡入进度。
    pub fn sync_active_rect(&mut self, rect: Option<LogicalRect>) {
        match rect {
            Some(r) if self.active_rect.is_some() => {
                self.active_rect = Some(r);
            }
            None => {
                self.active_rect = None;
                self.active_alpha.snap(0.0);
            }
            _ => {}
        }
    }

    pub fn set_target(&mut self, rect: Option<LogicalRect>, now_ms: u64, tier: MotionTier) {
        if let (Some(a), Some(b)) = (self.active_rect, rect)
            && rect_approx_eq(a, b)
        {
            if tier != MotionTier::Full {
                self.fading_rect = None;
                self.fading_alpha.snap(0.0);
                self.active_alpha.snap(1.0);
            }
            return;
        }
        if self.active_rect.is_none() && rect.is_none() {
            if tier != MotionTier::Full {
                self.fading_rect = None;
                self.fading_alpha.snap(0.0);
            }
            return;
        }
        if tier != MotionTier::Full {
            self.fading_rect = None;
            self.fading_alpha.snap(0.0);
            self.active_rect = rect;
            self.active_alpha.snap(if rect.is_some() { 1.0 } else { 0.0 });
            return;
        }

        if let Some(prev_rect) = self.active_rect {
            let prev_a = self.active_alpha.value(now_ms).clamp(0.0, 1.0);
            if prev_a > 0.02 {
                self.fading_rect = Some(prev_rect);
                self.fading_alpha
                    .start(prev_a, 0.0, now_ms, HOVER_FADE_MS, Easing::EaseInQuad);
            }
        }
        if let Some(next_rect) = rect {
            self.active_rect = Some(next_rect);
            self.active_alpha
                .start(0.0, 1.0, now_ms, HOVER_FADE_MS, Easing::FluentDecel);
        } else {
            self.active_rect = None;
            self.active_alpha.snap(0.0);
        }
    }

    pub fn overlays(&self, now_ms: u64) -> [Option<HoverRectOverlay>; 2] {
        let fading = self.fading_rect.and_then(|rect| {
            let alpha = self.fading_alpha.value(now_ms).clamp(0.0, 1.0);
            (alpha > 0.01).then_some(HoverRectOverlay { rect, alpha })
        });
        let active = self.active_rect.and_then(|rect| {
            let alpha = self.active_alpha.value(now_ms).clamp(0.0, 1.0);
            (alpha > 0.01).then_some(HoverRectOverlay { rect, alpha })
        });
        [fading, active]
    }

    pub fn is_active(&self, now_ms: u64) -> bool {
        self.active_alpha.is_active(now_ms) || self.fading_alpha.is_active(now_ms)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VisibilityPhase {
    Hidden,
    Visible,
    Exiting,
}

#[derive(Debug, Clone)]
pub struct MotionState {
    pub phase: VisibilityPhase,
    pub entrance: Tween,
    pub exit_y: Tween,
    pub last_exit_reason: ExitReason,
    pub panel_w: Spring,
    pub panel_h: Spring,
    pub last_panel_expand_ms: u64,
    pub pill_x: Spring,
    pub pill_y: Spring,
    pub pill_w: Spring,
    pub pill_h: Spring,
    pub pill_visible: bool,
    pub caret_x: Spring,
    pub caret_visible: bool,
    pub caret_pulse: Tween,
    pub preedit_scroll_x: Spring,
    pub page_slide_x: Tween,
    pub page_alpha: Tween,
    pub diff_anim: Option<DiffSpanAnim>,
    pub hover: HoverTransition,
    pub prev_top1: String,
    pub prev_preedit: String,
    pub prev_preedit_len: usize,
    pub prev_caret_target: Option<f32>,
    pub prev_cursor_index: Option<usize>,
    pub prev_page_index: Option<i32>,
    /// 二维矩阵单高亮胶囊 2D 速度守恒弹簧（轻微欠阻尼）
    pub matrix_pill: RectSpring2D,
    /// 二维矩阵面板展开/收起进度（0.0 = 收起，1.0 = 展开）
    pub matrix_expand: Tween,
    /// 二维矩阵面板尺寸过渡（严格临界阻尼弹簧）
    pub matrix_panel_w: Spring,
    pub matrix_panel_h: Spring,
    /// 二维矩阵水平视口横移轻滑（±8px）
    pub matrix_viewport_slide_x: Tween,
    /// 二维矩阵单列纵向滚动轻滑（列下标 + ±7px 垂直偏移）
    pub matrix_col_scroll_slide: Option<(usize, Tween)>,
    pub prev_matrix_vis_col_start: Option<usize>,
    pub prev_matrix_col_scrolls: Vec<(usize, usize)>,
    /// 当前是否处于二维矩阵模式（用于区分单行/矩阵退场与折回过渡）
    pub matrix_mode: bool,
    /// 最近一次状态更新生效的动效档位（供入场位移与主色竖条缩放判断）
    pub last_tier: MotionTier,
}

impl Default for MotionState {
    fn default() -> Self {
        Self {
            phase: VisibilityPhase::Hidden,
            entrance: Tween::constant(0.0),
            exit_y: Tween::constant(0.0),
            last_exit_reason: ExitReason::Cancel,
            panel_w: Spring::constant(0.0),
            panel_h: Spring::constant(0.0),
            last_panel_expand_ms: 0,
            pill_x: Spring::constant(0.0),
            pill_y: Spring::constant(0.0),
            pill_w: Spring::constant(0.0),
            pill_h: Spring::constant(0.0),
            pill_visible: false,
            caret_x: Spring::constant(0.0),
            caret_visible: false,
            caret_pulse: Tween::constant(0.0),
            preedit_scroll_x: Spring::constant(0.0),
            page_slide_x: Tween::constant(0.0),
            page_alpha: Tween::constant(1.0),
            diff_anim: None,
            hover: HoverTransition::default(),
            prev_top1: String::new(),
            prev_preedit: String::new(),
            prev_preedit_len: 0,
            prev_caret_target: None,
            prev_cursor_index: None,
            prev_page_index: None,
            matrix_pill: RectSpring2D::hidden(),
            matrix_expand: Tween::constant(0.0),
            matrix_panel_w: Spring::constant(0.0),
            matrix_panel_h: Spring::constant(0.0),
            matrix_viewport_slide_x: Tween::constant(0.0),
            matrix_col_scroll_slide: None,
            prev_matrix_vis_col_start: None,
            prev_matrix_col_scrolls: Vec::new(),
            matrix_mode: false,
            last_tier: MotionTier::Full,
        }
    }
}

impl MotionState {
    /// 是否仍处于可见或退场淡出绘制阶段。
    pub fn is_drawable(&self, now_ms: u64) -> bool {
        match self.phase {
            VisibilityPhase::Hidden => false,
            VisibilityPhase::Visible => true,
            VisibilityPhase::Exiting => {
                self.entrance.is_active(now_ms) && self.entrance.value(now_ms) > 0.004
            }
        }
    }

    pub fn is_interactive(&self) -> bool {
        self.phase == VisibilityPhase::Visible
    }

    /// 若退场动画已结束则收敛为 Hidden。
    pub fn sync_phase(&mut self, now_ms: u64) {
        if self.phase == VisibilityPhase::Exiting && !self.is_drawable(now_ms) {
            self.hide_immediate();
        }
    }

    /// 立即隐藏（跳过退场动画，用于 suspend 切回 classicui 或退场结束收敛）。
    pub fn hide_immediate(&mut self) {
        self.phase = VisibilityPhase::Hidden;
        self.entrance.snap(0.0);
        self.exit_y.snap(0.0);
        self.last_exit_reason = ExitReason::Cancel;
        self.last_panel_expand_ms = 0;
        self.pill_visible = false;
        self.caret_visible = false;
        self.caret_pulse.snap(0.0);
        self.preedit_scroll_x.snap(0.0, 0);
        self.page_slide_x.snap(0.0);
        self.page_alpha.snap(1.0);
        self.diff_anim = None;
        self.hover.clear();
        self.prev_top1.clear();
        self.prev_preedit.clear();
        self.prev_preedit_len = 0;
        self.prev_caret_target = None;
        self.prev_cursor_index = None;
        self.prev_page_index = None;
        self.matrix_pill.hide();
        self.matrix_expand.snap(0.0);
        self.matrix_panel_w.snap(0.0, 0);
        self.matrix_panel_h.snap(0.0, 0);
        self.matrix_viewport_slide_x.snap(0.0);
        self.matrix_col_scroll_slide = None;
        self.prev_matrix_vis_col_start = None;
        self.prev_matrix_col_scrolls.clear();
        self.matrix_mode = false;
    }

    /// 启动极短语义化淡出（仅 Full 档位执行 Cancel 75ms 下沉 / Commit 65ms 轻上浮；Lite 与 Reduced 直接隐藏）。
    pub fn begin_exit(&mut self, now_ms: u64, tier: MotionTier, reason: ExitReason) {
        if tier != MotionTier::Full || self.phase == VisibilityPhase::Hidden {
            self.last_tier = tier;
            self.hide_immediate();
            return;
        }
        if self.phase == VisibilityPhase::Exiting {
            return;
        }
        let cur_alpha = self.entrance.value(now_ms).clamp(0.0, 1.0);
        if cur_alpha <= 0.02 {
            self.last_tier = tier;
            self.hide_immediate();
            return;
        }
        let cur_y = self.entrance_offset_y(now_ms);
        self.last_tier = tier;
        self.panel_w.advance(now_ms);
        self.panel_h.advance(now_ms);
        self.pill_x.advance(now_ms);
        self.pill_y.advance(now_ms);
        self.pill_w.advance(now_ms);
        self.pill_h.advance(now_ms);
        self.caret_x.advance(now_ms);
        self.preedit_scroll_x.advance(now_ms);
        // 冻结尺寸、胶囊与滚动位置，仅做极短透明淡出与语义位移
        let pw = self.panel_w.value(now_ms);
        let ph = self.panel_h.value(now_ms);
        self.panel_w.snap(pw, now_ms);
        self.panel_h.snap(ph, now_ms);
        let cx = self.caret_x.value(now_ms);
        self.caret_x.snap(cx, now_ms);
        let sx = self.preedit_scroll_x.value(now_ms);
        self.preedit_scroll_x.snap(sx, now_ms);
        self.caret_pulse.snap(0.0);
        self.page_slide_x.snap(0.0);
        self.page_alpha.snap(1.0);
        self.hover.clear();

        let (dur_ms, dy_delta) = match reason {
            ExitReason::Cancel => (EXIT_MS, 3.5),
            ExitReason::Commit => (COMMIT_EXIT_MS, -2.0),
        };
        self.last_exit_reason = reason;
        self.phase = VisibilityPhase::Exiting;
        self.entrance
            .start(cur_alpha, 0.0, now_ms, dur_ms, Easing::EaseInQuad);
        self.exit_y
            .start(cur_y, cur_y + dy_delta, now_ms, dur_ms, Easing::EaseInQuad);
        self.diff_anim = None;
        self.prev_top1.clear();
        self.prev_preedit.clear();
        self.prev_preedit_len = 0;
        self.prev_caret_target = None;
        self.prev_cursor_index = None;
        self.prev_page_index = None;
        self.matrix_pill.hide();
        self.matrix_expand.snap(0.0);
        self.matrix_panel_w.snap(0.0, now_ms);
        self.matrix_panel_h.snap(0.0, now_ms);
        self.matrix_viewport_slide_x.snap(0.0);
        self.matrix_col_scroll_slide = None;
        self.prev_matrix_vis_col_start = None;
        self.prev_matrix_col_scrolls.clear();
        self.matrix_mode = false;
    }

    #[allow(clippy::too_many_arguments)]
    pub fn on_layout_updated(
        &mut self,
        target_w: f32,
        target_h: f32,
        target_pill: Option<(f32, f32, f32, f32)>,
        target_caret_x: Option<f32>,
        target_preedit_scroll_x: f32,
        cursor_index: Option<usize>,
        page_index: Option<i32>,
        preedit: &str,
        top1_text: Option<&str>,
        now_ms: u64,
        tier: MotionTier,
    ) {
        let prev_phase = self.phase;
        let prev_was_matrix = self.matrix_mode && prev_phase == VisibilityPhase::Visible;
        let preedit_len = effective_preedit_len(preedit);
        let reduced = tier == MotionTier::Reduced;
        let snap_aux = tier != MotionTier::Full;
        self.phase = VisibilityPhase::Visible;
        self.matrix_mode = false;
        self.last_tier = tier;

        if prev_was_matrix {
            // 从二维矩阵折回单行候选框：承接矩阵实时尺寸收缩，保持不透明不闪烁
            let from_w = self.matrix_panel_w.value(now_ms).max(48.0);
            let from_h = self.matrix_panel_h.value(now_ms).max(32.0);
            let return_omega = match tier {
                MotionTier::Full => MATRIX_RETURN_OMEGA,
                MotionTier::Lite => LITE_PANEL_OMEGA,
                MotionTier::Reduced => MATRIX_RETURN_OMEGA,
            };
            self.panel_w.snap(from_w, now_ms);
            self.panel_h.snap(from_h, now_ms);
            self.panel_w.retarget(target_w, now_ms, return_omega, reduced);
            self.panel_h.retarget(target_h, now_ms, return_omega, reduced);
            self.entrance.snap(1.0);
            self.exit_y.snap(0.0);
            self.page_slide_x.snap(0.0);
            self.page_alpha.snap(1.0);
            self.diff_anim = None;
            self.hover.clear();
            self.matrix_pill.hide();
            self.matrix_expand.snap(0.0);
            self.matrix_viewport_slide_x.snap(0.0);
            self.matrix_col_scroll_slide = None;
            self.prev_matrix_vis_col_start = None;
            self.prev_matrix_col_scrolls.clear();

            if let Some((px, py, pw, ph)) = target_pill {
                self.pill_x.snap(px, now_ms);
                self.pill_y.snap(py, now_ms);
                self.pill_w.snap(pw, now_ms);
                self.pill_h.snap(ph, now_ms);
                self.pill_visible = true;
            } else {
                self.pill_visible = false;
            }
            if let Some(cx) = target_caret_x {
                self.caret_x
                    .retarget(cx, now_ms, CARET_SPRING_OMEGA, snap_aux);
                self.caret_visible = true;
            } else {
                self.caret_visible = false;
            }
            self.preedit_scroll_x.retarget(
                target_preedit_scroll_x,
                now_ms,
                PREEDIT_SCROLL_OMEGA,
                snap_aux,
            );
            self.caret_pulse.snap(0.0);
        } else if prev_phase != VisibilityPhase::Visible {
            // 首次呼出或打断退场：尺寸、胶囊、横滚与光标直接落位，按档位执行入场淡入
            self.panel_w.snap(target_w, now_ms);
            self.panel_h.snap(target_h, now_ms);
            self.last_panel_expand_ms = now_ms;
            if let Some((px, py, pw, ph)) = target_pill {
                self.pill_x.snap(px, now_ms);
                self.pill_y.snap(py, now_ms);
                self.pill_w.snap(pw, now_ms);
                self.pill_h.snap(ph, now_ms);
                self.pill_visible = true;
            } else {
                self.pill_visible = false;
            }
            if let Some(cx) = target_caret_x {
                self.caret_x.snap(cx, now_ms);
                self.caret_visible = true;
            } else {
                self.caret_visible = false;
            }
            self.preedit_scroll_x.snap(target_preedit_scroll_x, now_ms);
            self.page_slide_x.snap(0.0);
            self.page_alpha.snap(1.0);
            self.exit_y.snap(0.0);
            self.hover.clear();
            match tier {
                MotionTier::Reduced => {
                    self.entrance.snap(1.0);
                    self.caret_pulse.snap(0.0);
                }
                MotionTier::Lite => {
                    let start_alpha = if prev_phase == VisibilityPhase::Exiting {
                        self.entrance.value(now_ms).max(LITE_ENTRANCE_INITIAL_ALPHA)
                    } else {
                        LITE_ENTRANCE_INITIAL_ALPHA
                    };
                    self.entrance.start(
                        start_alpha,
                        1.0,
                        now_ms,
                        LITE_ENTRANCE_MS,
                        Easing::FluentDecel,
                    );
                    self.caret_pulse.snap(0.0);
                }
                MotionTier::Full => {
                    let start_alpha = if prev_phase == VisibilityPhase::Exiting {
                        self.entrance.value(now_ms).max(ENTRANCE_INITIAL_ALPHA)
                    } else {
                        ENTRANCE_INITIAL_ALPHA
                    };
                    self.entrance
                        .start(start_alpha, 1.0, now_ms, ENTRANCE_MS, Easing::FluentDecel);
                    if target_caret_x.is_some() {
                        self.caret_pulse
                            .start(1.0, 0.0, now_ms, CARET_PULSE_MS, Easing::EaseOutQuad);
                    } else {
                        self.caret_pulse.snap(0.0);
                    }
                }
            }
            self.diff_anim = None;
        } else {
            // 持续显示期间：Full 采用非对称刚度与微缩防抖；Lite 跳过微缩防抖统一高速临界阻尼；Reduced 直接落位
            if reduced {
                self.entrance.snap(1.0);
                self.panel_w.snap(target_w, now_ms);
                self.panel_h.snap(target_h, now_ms);
            } else if tier == MotionTier::Lite {
                self.panel_w.retarget(target_w, now_ms, LITE_PANEL_OMEGA, false);
                self.panel_h.retarget(target_h, now_ms, LITE_PANEL_OMEGA, false);
            } else {
                let cur_w = self.panel_w.value(now_ms);
                let cur_h = self.panel_h.value(now_ms);
                let w_omega = if target_w > cur_w + 0.5 {
                    self.last_panel_expand_ms = now_ms;
                    PANEL_EXPAND_OMEGA
                } else if preedit_len > self.prev_preedit_len
                    && now_ms.saturating_sub(self.last_panel_expand_ms) <= PANEL_SHRINK_HOLD_MS
                    && (cur_w - target_w) <= PANEL_MICRO_SHRINK_PX
                {
                    PANEL_MICRO_SHRINK_OMEGA
                } else {
                    PANEL_SHRINK_OMEGA
                };
                let h_omega = if target_h > cur_h + 0.5 {
                    PANEL_EXPAND_OMEGA
                } else {
                    PANEL_SHRINK_OMEGA
                };
                self.panel_w.retarget(target_w, now_ms, w_omega, false);
                self.panel_h.retarget(target_h, now_ms, h_omega, false);
            }

            // 检测同句翻页（预编辑不变且页码发生变化），仅 Full 档位触发 ±4px 方向滑入
            let page_dir: f32 = if preedit == self.prev_preedit
                && let (Some(curr_p), Some(prev_p)) = (page_index, self.prev_page_index)
                && curr_p != prev_p
            {
                if curr_p > prev_p { 1.0 } else { -1.0 }
            } else {
                0.0
            };

            if tier == MotionTier::Full && page_dir != 0.0 {
                self.page_slide_x.start(
                    4.0 * page_dir,
                    0.0,
                    now_ms,
                    PAGE_GLIDE_MS,
                    Easing::FluentDecel,
                );
                self.page_alpha
                    .start(0.65, 1.0, now_ms, PAGE_GLIDE_MS, Easing::FluentDecel);
            } else if snap_aux || preedit != self.prev_preedit {
                self.page_slide_x.snap(0.0);
                self.page_alpha.snap(1.0);
            }

            if let Some((px, py, pw, ph)) = target_pill {
                if !self.pill_visible || reduced || page_dir != 0.0 {
                    // 翻页或 Reduced 时焦点胶囊直接对齐目标，避免跨栏回飞
                    self.pill_x.snap(px, now_ms);
                    self.pill_y.snap(py, now_ms);
                    self.pill_w.snap(pw, now_ms);
                    self.pill_h.snap(ph, now_ms);
                } else {
                    // Full 选词切换启用轻微欠阻尼提供弹性余韵；Lite 统一高速临界阻尼去过冲
                    let (pill_omega, pill_zeta) = match tier {
                        MotionTier::Full => {
                            if cursor_index != self.prev_cursor_index {
                                (PILL_SWITCH_OMEGA, PILL_SWITCH_ZETA)
                            } else {
                                (PILL_TYPING_OMEGA, 1.0)
                            }
                        }
                        MotionTier::Lite => (LITE_PILL_OMEGA, 1.0),
                        MotionTier::Reduced => unreachable!(),
                    };
                    self.pill_x
                        .retarget_with_damping(px, now_ms, pill_omega, pill_zeta, false);
                    self.pill_y
                        .retarget_with_damping(py, now_ms, pill_omega, pill_zeta, false);
                    self.pill_w
                        .retarget_with_damping(pw, now_ms, pill_omega, pill_zeta, false);
                    self.pill_h
                        .retarget_with_damping(ph, now_ms, pill_omega, pill_zeta, false);
                }
                self.pill_visible = true;
            } else {
                self.pill_visible = false;
            }

            let caret_moved = match (target_caret_x, self.prev_caret_target) {
                (Some(a), Some(b)) => (a - b).abs() > 0.5,
                (Some(_), None) => true,
                _ => false,
            };
            if let Some(cx) = target_caret_x {
                if !self.caret_visible || snap_aux {
                    self.caret_x.snap(cx, now_ms);
                } else {
                    self.caret_x.retarget(cx, now_ms, CARET_SPRING_OMEGA, false);
                }
                self.caret_visible = true;
                if tier == MotionTier::Full && (preedit != self.prev_preedit || caret_moved) {
                    self.caret_pulse
                        .start(1.0, 0.0, now_ms, CARET_PULSE_MS, Easing::EaseOutQuad);
                } else if snap_aux {
                    self.caret_pulse.snap(0.0);
                }
            } else {
                self.caret_visible = false;
                self.caret_pulse.snap(0.0);
            }

            self.preedit_scroll_x.retarget(
                target_preedit_scroll_x,
                now_ms,
                PREEDIT_SCROLL_OMEGA,
                snap_aux,
            );

            // 差异字柔光与上浮：仅 Full 档位启用，Lite 与 Reduced 直接关闭
            if snap_aux || page_dir != 0.0 || preedit_len < self.prev_preedit_len {
                self.diff_anim = None;
            } else if let Some(curr) = top1_text
                && !self.prev_top1.is_empty()
                && curr != self.prev_top1
            {
                if preedit_len == self.prev_preedit_len {
                    if let Some((start_byte, end_byte)) =
                        compute_utf8_diff_span(&self.prev_top1, curr)
                    {
                        self.diff_anim = Some(DiffSpanAnim::single(
                            start_byte,
                            end_byte,
                            now_ms,
                            DIFF_LIFT_MS,
                            DIFF_GLOW_MS,
                            3.5,
                            1.0,
                        ));
                    }
                } else if let Some(rev) = compute_prefix_revision(&self.prev_top1, curr) {
                    let near_throttled = rev.dist_from_end <= 1
                        && self.diff_anim.is_some_and(|d| {
                            now_ms.saturating_sub(d.start_ms) < PREFIX_NEAR_COOLDOWN_MS
                        });
                    let same_span_throttled = self.diff_anim.is_some_and(|d| {
                        now_ms.saturating_sub(d.start_ms) < PREFIX_SAME_SPAN_COOLDOWN_MS
                            && d.overlaps_any(rev.active_spans())
                    });
                    if !near_throttled && !same_span_throttled {
                        self.diff_anim = Some(build_prefix_revision_anim(rev, now_ms));
                    }
                }
            }
        }

        self.prev_caret_target = target_caret_x;
        self.prev_cursor_index = cursor_index;
        self.prev_page_index = page_index;
        self.prev_preedit.clear();
        self.prev_preedit.push_str(preedit);
        self.prev_preedit_len = preedit_len;
        self.prev_top1.clear();
        if let Some(t) = top1_text {
            self.prev_top1.push_str(t);
        }
    }

    /// 二维矩阵展开/更新：
    /// - Full：面板采用临界阻尼弹簧，高亮胶囊采用轻微欠阻尼弹簧，保留视口横移与单列滚动轻滑；
    /// - Lite：展开缩短至 100ms，面板与 2D 高亮胶囊统一高速临界阻尼（ω = 68.0, ζ = 1.0），关闭视口横移与单列滚动轻滑；
    /// - Reduced：所有状态直接落位，无后续补间帧。
    #[allow(clippy::too_many_arguments)]
    pub fn on_matrix_updated(
        &mut self,
        target_w: f32,
        target_h: f32,
        target_pill: Option<(f32, f32, f32, f32)>,
        target_caret_x: Option<f32>,
        target_preedit_scroll_x: f32,
        vis_col_start: usize,
        col_scrolls: &[(usize, usize)],
        now_ms: u64,
        tier: MotionTier,
    ) {
        let prev_phase = self.phase;
        let was_matrix = self.matrix_mode && prev_phase == VisibilityPhase::Visible;
        let reduced = tier == MotionTier::Reduced;
        let snap_aux = tier != MotionTier::Full;
        self.phase = VisibilityPhase::Visible;
        self.matrix_mode = true;
        self.last_tier = tier;

        if !was_matrix {
            let from_single_line = prev_phase == VisibilityPhase::Visible;
            let start_w = if from_single_line {
                self.panel_w.value(now_ms).max(48.0)
            } else {
                target_w
            };
            let start_h = if from_single_line {
                self.panel_h.value(now_ms).max(32.0)
            } else {
                target_h
            };

            self.matrix_panel_w.snap(start_w, now_ms);
            self.matrix_panel_h.snap(start_h, now_ms);
            match tier {
                MotionTier::Reduced => {
                    self.matrix_panel_w.snap(target_w, now_ms);
                    self.matrix_panel_h.snap(target_h, now_ms);
                    self.matrix_expand.snap(1.0);
                    self.entrance.snap(1.0);
                }
                MotionTier::Lite => {
                    if from_single_line {
                        self.matrix_panel_w.retarget(
                            target_w,
                            now_ms,
                            LITE_MATRIX_OMEGA,
                            false,
                        );
                        self.matrix_panel_h.retarget(
                            target_h,
                            now_ms,
                            LITE_MATRIX_OMEGA,
                            false,
                        );
                    }
                    let start_expand = if prev_phase == VisibilityPhase::Exiting {
                        self.entrance.value(now_ms).max(LITE_ENTRANCE_INITIAL_ALPHA)
                    } else {
                        LITE_ENTRANCE_INITIAL_ALPHA
                    };
                    self.matrix_expand.start(
                        start_expand,
                        1.0,
                        now_ms,
                        LITE_MATRIX_EXPAND_MS,
                        Easing::FluentDecel,
                    );
                    let start_alpha = if from_single_line { 1.0 } else { start_expand };
                    self.entrance.start(
                        start_alpha,
                        1.0,
                        now_ms,
                        LITE_MATRIX_EXPAND_MS,
                        Easing::FluentDecel,
                    );
                }
                MotionTier::Full => {
                    if from_single_line {
                        self.matrix_panel_w.retarget(
                            target_w,
                            now_ms,
                            MATRIX_PANEL_EXPAND_OMEGA,
                            false,
                        );
                        self.matrix_panel_h.retarget(
                            target_h,
                            now_ms,
                            MATRIX_PANEL_EXPAND_OMEGA,
                            false,
                        );
                    }
                    let start_expand = if prev_phase == VisibilityPhase::Exiting {
                        self.entrance.value(now_ms).max(ENTRANCE_INITIAL_ALPHA)
                    } else {
                        ENTRANCE_INITIAL_ALPHA
                    };
                    self.matrix_expand.start(
                        start_expand,
                        1.0,
                        now_ms,
                        MATRIX_EXPAND_MS,
                        Easing::FluentDecel,
                    );
                    let start_alpha = if from_single_line { 1.0 } else { start_expand };
                    self.entrance.start(
                        start_alpha,
                        1.0,
                        now_ms,
                        MATRIX_EXPAND_MS,
                        Easing::FluentDecel,
                    );
                }
            }
            self.panel_w.snap(target_w, now_ms);
            self.panel_h.snap(target_h, now_ms);
            self.exit_y.snap(0.0);
            self.page_slide_x.snap(0.0);
            self.page_alpha.snap(1.0);
            self.diff_anim = None;
            self.hover.clear();
            self.matrix_viewport_slide_x.snap(0.0);
            self.matrix_col_scroll_slide = None;
            if let Some(rect) = target_pill {
                self.matrix_pill.snap(rect, now_ms);
            } else {
                self.matrix_pill.hide();
            }
            if let Some(cx) = target_caret_x {
                self.caret_x.snap(cx, now_ms);
                self.caret_visible = true;
            } else {
                self.caret_visible = false;
            }
            self.preedit_scroll_x.snap(target_preedit_scroll_x, now_ms);
            self.caret_pulse.snap(0.0);
        } else {
            // 持续矩阵态：按档位驱动面板尺寸与 2D 胶囊弹簧
            let (panel_omega, pill_omega, pill_zeta) = match tier {
                MotionTier::Full => (
                    MATRIX_PANEL_RESIZE_OMEGA,
                    MATRIX_PILL_OMEGA,
                    MATRIX_PILL_ZETA,
                ),
                MotionTier::Lite => (LITE_MATRIX_OMEGA, LITE_MATRIX_OMEGA, 1.0),
                MotionTier::Reduced => (MATRIX_PANEL_RESIZE_OMEGA, MATRIX_PILL_OMEGA, 1.0),
            };
            self.matrix_panel_w
                .retarget(target_w, now_ms, panel_omega, reduced);
            self.matrix_panel_h
                .retarget(target_h, now_ms, panel_omega, reduced);
            if reduced {
                self.matrix_expand.snap(1.0);
                self.entrance.snap(1.0);
            }
            self.panel_w.snap(target_w, now_ms);
            self.panel_h.snap(target_h, now_ms);

            if let Some(rect) = target_pill {
                self.matrix_pill
                    .retarget(rect, now_ms, pill_omega, pill_zeta, reduced);
            } else {
                self.matrix_pill.hide();
            }

            // 检测超长句水平视口横移（仅 Full 启用 ±8px 轻滑）
            if tier == MotionTier::Full
                && let Some(prev_vis) = self.prev_matrix_vis_col_start
                && prev_vis != vis_col_start
            {
                let dir = if vis_col_start > prev_vis { 1.0 } else { -1.0 };
                self.matrix_viewport_slide_x.start(
                    8.0 * dir,
                    0.0,
                    now_ms,
                    MATRIX_VIEWPORT_SLIDE_MS,
                    Easing::FluentDecel,
                );
            } else if snap_aux {
                self.matrix_viewport_slide_x.snap(0.0);
            }

            // 检测单列纵向滚动（仅 Full 启用 ±7px 轻滑）
            if snap_aux {
                self.matrix_col_scroll_slide = None;
            } else {
                for &(col_idx, new_off) in col_scrolls {
                    if let Some(&(_, old_off)) = self
                        .prev_matrix_col_scrolls
                        .iter()
                        .find(|&&(c, _)| c == col_idx)
                        && old_off != new_off
                    {
                        let dir = if new_off > old_off { 1.0 } else { -1.0 };
                        let mut tw = Tween::constant(0.0);
                        tw.start(
                            7.0 * dir,
                            0.0,
                            now_ms,
                            MATRIX_COL_SCROLL_MS,
                            Easing::FluentDecel,
                        );
                        self.matrix_col_scroll_slide = Some((col_idx, tw));
                        break;
                    }
                }
            }

            let caret_moved = match (target_caret_x, self.prev_caret_target) {
                (Some(a), Some(b)) => (a - b).abs() > 0.5,
                (Some(_), None) => true,
                _ => false,
            };
            if let Some(cx) = target_caret_x {
                if !self.caret_visible || snap_aux {
                    self.caret_x.snap(cx, now_ms);
                } else {
                    self.caret_x.retarget(cx, now_ms, CARET_SPRING_OMEGA, false);
                }
                self.caret_visible = true;
                if tier == MotionTier::Full && caret_moved {
                    self.caret_pulse
                        .start(1.0, 0.0, now_ms, CARET_PULSE_MS, Easing::EaseOutQuad);
                } else if snap_aux {
                    self.caret_pulse.snap(0.0);
                }
            } else {
                self.caret_visible = false;
                self.caret_pulse.snap(0.0);
            }

            self.preedit_scroll_x.retarget(
                target_preedit_scroll_x,
                now_ms,
                PREEDIT_SCROLL_OMEGA,
                snap_aux,
            );
        }

        self.prev_caret_target = target_caret_x;
        self.prev_matrix_vis_col_start = Some(vis_col_start);
        self.prev_matrix_col_scrolls.clear();
        self.prev_matrix_col_scrolls.extend_from_slice(col_scrolls);
    }

    /// 启动二维矩阵语义化收起过渡（仅 Full 档位执行 Cancel 90ms 下沉 / Commit 65ms 轻上浮；Lite 与 Reduced 直接隐藏）。
    pub fn begin_matrix_exit(&mut self, now_ms: u64, tier: MotionTier, reason: ExitReason) {
        if tier != MotionTier::Full || self.phase == VisibilityPhase::Hidden {
            self.last_tier = tier;
            self.hide_immediate();
            return;
        }
        if self.phase == VisibilityPhase::Exiting {
            return;
        }
        let cur_alpha = self.entrance.value(now_ms).clamp(0.0, 1.0);
        if cur_alpha <= 0.02 {
            self.last_tier = tier;
            self.hide_immediate();
            return;
        }
        let cur_y = self.entrance_offset_y(now_ms);
        self.last_tier = tier;
        let cw = self.matrix_panel_w.value(now_ms);
        let ch = self.matrix_panel_h.value(now_ms);
        self.matrix_panel_w.snap(cw, now_ms);
        self.matrix_panel_h.snap(ch, now_ms);
        self.matrix_pill.freeze(now_ms);
        self.hover.clear();
        self.caret_pulse.snap(0.0);
        self.matrix_viewport_slide_x.snap(0.0);
        self.matrix_col_scroll_slide = None;

        let (dur_ms, dy_delta) = match reason {
            ExitReason::Cancel => (MATRIX_COLLAPSE_MS, 4.0),
            ExitReason::Commit => (COMMIT_EXIT_MS, -2.0),
        };
        self.last_exit_reason = reason;
        self.phase = VisibilityPhase::Exiting;
        self.entrance
            .start(cur_alpha, 0.0, now_ms, dur_ms, Easing::EaseInQuad);
        self.matrix_expand
            .start(cur_alpha, 0.0, now_ms, dur_ms, Easing::EaseInQuad);
        self.exit_y
            .start(cur_y, cur_y + dy_delta, now_ms, dur_ms, Easing::EaseInQuad);
    }

    pub fn matrix_pill_rect(&self, now_ms: u64) -> Option<(f32, f32, f32, f32)> {
        self.matrix_pill.value(now_ms)
    }

    pub fn matrix_panel_size(&self, now_ms: u64) -> (f32, f32) {
        (
            self.matrix_panel_w.value(now_ms),
            self.matrix_panel_h.value(now_ms),
        )
    }

    pub fn matrix_col_scroll_offset_y(&self, col_idx: usize, now_ms: u64) -> f32 {
        match self.matrix_col_scroll_slide {
            Some((idx, tw)) if idx == col_idx => tw.value(now_ms),
            _ => 0.0,
        }
    }

    /// 焦点胶囊左侧 3px 主色竖条在高速横移时的微压缩比例（静止或非 Full 档位时恒为 1.0）。
    pub fn pill_accent_height_scale(&self, now_ms: u64) -> f32 {
        if self.last_tier != MotionTier::Full
            || !self.pill_visible
            || self.phase != VisibilityPhase::Visible
        {
            return 1.0;
        }
        let vx = self.pill_x.velocity(now_ms).abs();
        1.0 - (vx / 1800.0).clamp(0.0, 0.18)
    }

    pub fn caret_pulse_intensity(&self, now_ms: u64) -> f32 {
        if !self.caret_visible || self.phase != VisibilityPhase::Visible {
            return 0.0;
        }
        self.caret_pulse.value(now_ms).clamp(0.0, 1.0)
    }

    pub fn hover_overlays(&self, now_ms: u64) -> [Option<HoverRectOverlay>; 2] {
        if !self.is_interactive() {
            return [None, None];
        }
        self.hover.overlays(now_ms)
    }

    pub fn needs_next_frame(&self, now_ms: u64) -> bool {
        match self.phase {
            VisibilityPhase::Hidden => false,
            VisibilityPhase::Exiting => self.is_drawable(now_ms),
            VisibilityPhase::Visible => {
                if self.matrix_mode {
                    self.entrance.is_active(now_ms)
                        || self.matrix_expand.is_active(now_ms)
                        || self.matrix_panel_w.is_active(now_ms)
                        || self.matrix_panel_h.is_active(now_ms)
                        || self.matrix_pill.is_active(now_ms)
                        || self.matrix_viewport_slide_x.is_active(now_ms)
                        || self
                            .matrix_col_scroll_slide
                            .is_some_and(|(_, tw)| tw.is_active(now_ms))
                        || self.preedit_scroll_x.is_active(now_ms)
                        || self.hover.is_active(now_ms)
                        || (self.caret_visible
                            && (self.caret_x.is_active(now_ms)
                                || self.caret_pulse.is_active(now_ms)))
                } else {
                    self.entrance.is_active(now_ms)
                        || self.panel_w.is_active(now_ms)
                        || self.panel_h.is_active(now_ms)
                        || (self.pill_visible
                            && (self.pill_x.is_active(now_ms)
                                || self.pill_y.is_active(now_ms)
                                || self.pill_w.is_active(now_ms)
                                || self.pill_h.is_active(now_ms)))
                        || (self.caret_visible
                            && (self.caret_x.is_active(now_ms)
                                || self.caret_pulse.is_active(now_ms)))
                        || self.preedit_scroll_x.is_active(now_ms)
                        || self.hover.is_active(now_ms)
                        || self.page_slide_x.is_active(now_ms)
                        || self.page_alpha.is_active(now_ms)
                        || self.diff_anim.is_some_and(|d| d.is_active(now_ms))
                }
            }
        }
    }

    pub fn entrance_alpha(&self, now_ms: u64) -> f32 {
        if self.phase == VisibilityPhase::Hidden {
            return 0.0;
        }
        self.entrance.value(now_ms).clamp(0.0, 1.0)
    }

    pub fn entrance_offset_y(&self, now_ms: u64) -> f32 {
        match self.phase {
            VisibilityPhase::Hidden => 0.0,
            VisibilityPhase::Exiting => self.exit_y.value(now_ms),
            VisibilityPhase::Visible => {
                let (init_alpha, max_offset) = match self.last_tier {
                    MotionTier::Full => (ENTRANCE_INITIAL_ALPHA, 4.5),
                    MotionTier::Lite => (LITE_ENTRANCE_INITIAL_ALPHA, LITE_ENTRANCE_OFFSET_Y_PX),
                    MotionTier::Reduced => return 0.0,
                };
                let a = self.entrance.value(now_ms).clamp(0.0, 1.0);
                let norm = ((a - init_alpha) / (1.0 - init_alpha)).clamp(0.0, 1.0);
                max_offset * (1.0 - norm)
            }
        }
    }
}
