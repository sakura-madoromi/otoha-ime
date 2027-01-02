//! tiny-skia SIMD 矢量绘制与 cosmic-text / swash 抗锯齿文字合成（输出预乘 BGRA8888）。

use cosmic_text::{Buffer, FontSystem, SwashCache, SwashContent};
use tiny_skia::{
    FillRule, GradientStop, LineCap, LineJoin, LinearGradient, Paint, Path, PathBuilder, Pixmap,
    Point, RadialGradient, Rect, SpreadMode, Stroke, Transform,
};

use crate::layout::{PanelLayout, RenderConfig, byte_range_x_span};
use crate::motion::MotionState;
use crate::tokens::{
    ACCENT_BAR_INSET_X, ACCENT_BAR_W, COMMENT_BADGE_RADIUS, PAGER_BTN_W, PANEL_PAD_X,
    PANEL_RADIUS, PILL_RADIUS, Palette, Rgba, SHADOW_LEFT, SHADOW_TOP,
};

/// 构造圆角矩形 Path（各角等半径）。
pub(crate) fn build_rounded_rect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> {
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let r = r.min(w * 0.5).min(h * 0.5).max(0.0);
    if r <= 0.01 {
        return Rect::from_xywh(x, y, w, h).map(PathBuilder::from_rect);
    }
    // 标准 90° 圆弧三次贝塞尔控制点系数 kappa = 4*(sqrt(2)-1)/3
    let k = r * 0.552_284_8;
    let x1 = x + w;
    let y1 = y + h;
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x1 - r, y);
    pb.cubic_to(x1 - r + k, y, x1, y + r - k, x1, y + r);
    pb.line_to(x1, y1 - r);
    pb.cubic_to(x1, y1 - r + k, x1 - r + k, y1, x1 - r, y1);
    pb.line_to(x + r, y1);
    pb.cubic_to(x + r - k, y1, x, y1 - r + k, x, y1 - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    pb.close();
    pb.finish()
}

/// 绘制多层平滑扩散投影（6 层加权三次衰减，兼顾柔和边缘与亚毫秒 CPU 光栅化开销）。
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_soft_shadow(
    pixmap: &mut Pixmap,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    radius: f32,
    pal: &Palette,
    alpha_mul: f32,
    transform: Transform,
) {
    const STEPS: usize = 6;
    let (sr, sg, sb) = pal.shadow_rgb;
    for i in (0..STEPS).rev() {
        let t = i as f32 / (STEPS - 1) as f32; // 1.0 = 最外圈, 0.0 = 最内圈
        let spread = 0.8 + t * 8.2;
        let dy = 1.0 + t * 6.2;
        let falloff = (1.0 - t).powf(1.85);
        let a = (pal.shadow_peak_alpha * 0.42 * falloff * alpha_mul).clamp(0.0, 1.0);
        if a <= 0.002 {
            continue;
        }
        if let Some(path) = build_rounded_rect(
            x - spread,
            y + dy - spread * 0.65,
            w + spread * 2.0,
            h + spread * 1.65,
            radius + spread * 0.72,
        ) {
            let mut paint = Paint::default();
            paint.set_color(Rgba::new(sr, sg, sb, a).to_skia());
            paint.anti_alias = true;
            pixmap.fill_path(&path, &paint, FillRule::Winding, transform, None);
        }
    }
}

/// 按权重 `t`（0..=1）在线性空间混合两种 RGBA 颜色（用于光标击键脉冲微提亮）。
pub(crate) fn lerp_rgba(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let t = t.clamp(0.0, 1.0);
    let mix = |u: u8, v: u8| -> u8 {
        ((u as f32) + ((v as f32) - (u as f32)) * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Rgba::new(
        mix(a.r, b.r),
        mix(a.g, b.g),
        mix(a.b, b.b),
        (a.a + (b.a - a.a) * t).clamp(0.0, 1.0),
    )
}

/// 绘制 WinUI 3 ControlElevationBorder（整圈连续垂直线性渐变描边：顶边高光 → 常规边框 → 底边压重，消除圆角接缝断点）。
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_elevation_border(
    pixmap: &mut Pixmap,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    radius: f32,
    border: Rgba,
    top_edge: Rgba,
    bottom_edge: Rgba,
    alpha_mul: f32,
    transform: Transform,
) {
    let stroke = Stroke {
        width: 1.0,
        ..Stroke::default()
    };

    let Some(path) = build_rounded_rect(x + 0.5, y + 0.5, w - 1.0, h - 1.0, radius) else {
        return;
    };
    let mut paint = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    if h > 2.0
        && let Some(shader) = LinearGradient::new(
            Point::from_xy(x, y),
            Point::from_xy(x, y + h),
            vec![
                GradientStop::new(0.0, top_edge.with_alpha_mul(alpha_mul).to_skia()),
                GradientStop::new(0.18, border.with_alpha_mul(alpha_mul).to_skia()),
                GradientStop::new(0.82, border.with_alpha_mul(alpha_mul).to_skia()),
                GradientStop::new(1.0, bottom_edge.with_alpha_mul(alpha_mul).to_skia()),
            ],
            SpreadMode::Pad,
            Transform::identity(),
        )
    {
        paint.shader = shader;
    } else {
        paint.set_color(border.with_alpha_mul(alpha_mul).to_skia());
    }
    pixmap.stroke_path(&path, &paint, &stroke, transform, None);
}

/// 绘制圆角翻页箭头（1.5px 纤细线宽，与 Studio Lucide 1.7px 风格统一）。
pub(crate) fn draw_chevron(
    pixmap: &mut Pixmap,
    cx: f32,
    cy: f32,
    left: bool,
    color: Rgba,
    transform: Transform,
) {
    let dx = if left { 2.4 } else { -2.4 };
    let mut pb = PathBuilder::new();
    pb.move_to(cx + dx, cy - 4.0);
    pb.line_to(cx - dx, cy);
    pb.line_to(cx + dx, cy + 4.0);
    if let Some(path) = pb.finish() {
        let mut paint = Paint::default();
        paint.set_color(color.to_skia());
        paint.anti_alias = true;
        let stroke = Stroke {
            width: 1.5,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Stroke::default()
        };
        pixmap.stroke_path(&path, &paint, &stroke, transform, None);
    }
}

/// 差异字形局部上浮与透明度样式（用于 Tab 轮换与停手后前文多段净差异高亮）。
#[derive(Clone, Copy)]
pub(crate) struct DiffGlyphStyle<'a> {
    pub spans: &'a [(usize, usize)],
    pub lift_y: f32,
    pub alpha: f32,
}

/// 将单行 cosmic-text Buffer 光栅化并预乘合成至 tiny-skia Pixmap（带面板边界像素级裁切，支持多段独立差异高亮）。
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_buffer(
    pixmap: &mut Pixmap,
    font_system: &mut FontSystem,
    swash_cache: &mut SwashCache,
    buffer: &Buffer,
    origin_x: f32,
    origin_y: f32,
    scale: f32,
    color: Rgba,
    clip_rect: (i32, i32, i32, i32),
    diff_style: Option<DiffGlyphStyle<'_>>,
) {
    let pix_w = pixmap.width() as i32;
    let pix_h = pixmap.height() as i32;
    let clip_x0 = clip_rect.0.clamp(0, pix_w);
    let clip_y0 = clip_rect.1.clamp(0, pix_h);
    let clip_x1 = clip_rect.2.clamp(clip_x0, pix_w);
    let clip_y1 = clip_rect.3.clamp(clip_y0, pix_h);
    if clip_x0 >= clip_x1 || clip_y0 >= clip_y1 {
        return;
    }
    let dst = pixmap.data_mut();

    for run in buffer.layout_runs() {
        let line_y = run.line_y;
        for glyph in run.glyphs {
            let (dy_logical, alpha_mul) = if let Some(style) = diff_style {
                if style
                    .spans
                    .iter()
                    .any(|&(ds, de)| glyph.end > ds && glyph.start < de)
                {
                    (style.lift_y, style.alpha)
                } else {
                    (0.0, 1.0)
                }
            } else {
                (0.0, 1.0)
            };

            let physical = glyph.physical(
                (
                    (origin_x) * scale,
                    (origin_y + line_y + dy_logical) * scale,
                ),
                scale,
            );

            let Some(image) = swash_cache.get_image(font_system, physical.cache_key) else {
                continue;
            };
            let img_w = image.placement.width as i32;
            let img_h = image.placement.height as i32;
            if img_w <= 0 || img_h <= 0 {
                continue;
            }

            let base_x = physical.x + image.placement.left;
            let base_y = physical.y - image.placement.top;

            // 提前整字形剔除与循环区间钳制，既防形变溢出又省去逐像素边界判断
            let row_start = (clip_y0 - base_y).max(0);
            let row_end = (clip_y1 - base_y).min(img_h);
            let col_start = (clip_x0 - base_x).max(0);
            let col_end = (clip_x1 - base_x).min(img_w);
            if row_start >= row_end || col_start >= col_end {
                continue;
            }

            let base_alpha = (color.a * alpha_mul).clamp(0.0, 1.0);
            if base_alpha <= 0.002 {
                continue;
            }

            match image.content {
                SwashContent::Mask => {
                    let sr = color.r as f32;
                    let sg = color.g as f32;
                    let sb = color.b as f32;
                    for row in row_start..row_end {
                        let py = base_y + row;
                        let src_row = (row * img_w) as usize;
                        let dst_row = (py * pix_w) as usize;
                        for col in col_start..col_end {
                            let cov = image.data[src_row + col as usize];
                            if cov == 0 {
                                continue;
                            }
                            let px = base_x + col;
                            let sa = (cov as f32 / 255.0) * base_alpha;
                            let inv = 1.0 - sa;
                            let off = (dst_row + px as usize) * 4;
                            // tiny-skia Pixmap 为预乘 RGBA
                            dst[off] = (sr * sa + dst[off] as f32 * inv).round().clamp(0.0, 255.0) as u8;
                            dst[off + 1] = (sg * sa + dst[off + 1] as f32 * inv).round().clamp(0.0, 255.0) as u8;
                            dst[off + 2] = (sb * sa + dst[off + 2] as f32 * inv).round().clamp(0.0, 255.0) as u8;
                            dst[off + 3] = (255.0 * sa + dst[off + 3] as f32 * inv).round().clamp(0.0, 255.0) as u8;
                        }
                    }
                }
                SwashContent::Color => {
                    // 彩色 Emoji / 位图字形（swash 返回非预乘 RGBA）
                    for row in row_start..row_end {
                        let py = base_y + row;
                        let src_row = (row * img_w) as usize;
                        let dst_row = (py * pix_w) as usize;
                        for col in col_start..col_end {
                            let si = (src_row + col as usize) * 4;
                            let a_u8 = image.data[si + 3];
                            if a_u8 == 0 {
                                continue;
                            }
                            let px = base_x + col;
                            let sa = (a_u8 as f32 / 255.0) * base_alpha;
                            let inv = 1.0 - sa;
                            let off = (dst_row + px as usize) * 4;
                            dst[off] = (image.data[si] as f32 * sa + dst[off] as f32 * inv)
                                .round()
                                .clamp(0.0, 255.0) as u8;
                            dst[off + 1] = (image.data[si + 1] as f32 * sa + dst[off + 1] as f32 * inv)
                                .round()
                                .clamp(0.0, 255.0) as u8;
                            dst[off + 2] = (image.data[si + 2] as f32 * sa + dst[off + 2] as f32 * inv)
                                .round()
                                .clamp(0.0, 255.0) as u8;
                            dst[off + 3] = (255.0 * sa + dst[off + 3] as f32 * inv)
                                .round()
                                .clamp(0.0, 255.0) as u8;
                        }
                    }
                }
                SwashContent::SubpixelMask => {
                    // 回落取均值灰度覆盖率
                    let sr = color.r as f32;
                    let sg = color.g as f32;
                    let sb = color.b as f32;
                    for row in row_start..row_end {
                        let py = base_y + row;
                        let src_row = (row * img_w) as usize;
                        let dst_row = (py * pix_w) as usize;
                        for col in col_start..col_end {
                            let si = (src_row + col as usize) * 4;
                            let cov = ((image.data[si] as u16
                                + image.data[si + 1] as u16
                                + image.data[si + 2] as u16)
                                / 3) as u8;
                            if cov == 0 {
                                continue;
                            }
                            let px = base_x + col;
                            let sa = (cov as f32 / 255.0) * base_alpha;
                            let inv = 1.0 - sa;
                            let off = (dst_row + px as usize) * 4;
                            dst[off] = (sr * sa + dst[off] as f32 * inv).round().clamp(0.0, 255.0) as u8;
                            dst[off + 1] = (sg * sa + dst[off + 1] as f32 * inv).round().clamp(0.0, 255.0) as u8;
                            dst[off + 2] = (sb * sa + dst[off + 2] as f32 * inv).round().clamp(0.0, 255.0) as u8;
                            dst[off + 3] = (255.0 * sa + dst[off + 3] as f32 * inv).round().clamp(0.0, 255.0) as u8;
                        }
                    }
                }
            }
        }
    }
}

/// 将完整一帧渲染至预乘 RGBA Pixmap。
#[allow(clippy::too_many_arguments)]
pub fn render_frame_pixmap(
    pixmap: &mut Pixmap,
    font_system: &mut FontSystem,
    swash_cache: &mut SwashCache,
    layout: &PanelLayout,
    motion: &MotionState,
    cfg: &RenderConfig,
    hovered_hit: i32,
    now_ms: u64,
) {
    pixmap.fill(tiny_skia::Color::TRANSPARENT);
    if !motion.is_drawable(now_ms) || layout.panel_w <= 0.0 || layout.panel_h <= 0.0 {
        return;
    }

    let scale = cfg.scale_factor.clamp(0.75, 4.0);
    let pal = Palette::for_theme(cfg.theme);

    let alpha = motion.entrance_alpha(now_ms);
    if alpha <= 0.002 {
        return;
    }
    let dy = motion.entrance_offset_y(now_ms);

    let panel_x = SHADOW_LEFT;
    let panel_y = SHADOW_TOP + dy;
    let anim_w = motion.panel_w.value(now_ms).max(48.0);
    let anim_h = motion.panel_h.value(now_ms).max(32.0);
    let panel_right = panel_x + anim_w - 2.0;
    let panel_bottom = panel_y + anim_h - 2.0;
    let text_clip = (
        ((panel_x + 2.0) * scale).floor() as i32,
        ((panel_y + 2.0) * scale).floor() as i32,
        (panel_right * scale).ceil() as i32,
        (panel_bottom * scale).ceil() as i32,
    );
    let transform = Transform::from_scale(scale, scale);

    // 1. 柔和投影
    draw_soft_shadow(
        pixmap,
        panel_x,
        panel_y,
        anim_w,
        anim_h,
        PANEL_RADIUS,
        &pal,
        alpha,
        transform,
    );

    // 2. 96% 不透明圆角 Mica 面板（直接复用 panel_path 填充微光，零全屏 Mask 堆分配与光栅化开销）
    let Some(panel_path) = build_rounded_rect(panel_x, panel_y, anim_w, anim_h, PANEL_RADIUS) else {
        return;
    };
    let mut panel_paint = Paint::default();
    panel_paint.set_color(pal.panel_bg.with_alpha_mul(alpha).to_skia());
    panel_paint.anti_alias = true;
    pixmap.fill_path(&panel_path, &panel_paint, FillRule::Winding, transform, None);

    // 左上角微妙 Mica 青蓝环境光梯度（天然受 panel_path 圆角路径约束）
    if let Some(shader) = RadialGradient::new(
        Point::from_xy(panel_x + anim_w * 0.12, panel_y + anim_h * 0.08),
        Point::from_xy(panel_x + anim_w * 0.12, panel_y + anim_h * 0.08),
        (anim_w.max(anim_h) * 0.85).max(40.0),
        vec![
            GradientStop::new(0.0, pal.mica_sheen.with_alpha_mul(alpha).to_skia()),
            GradientStop::new(1.0, tiny_skia::Color::TRANSPARENT),
        ],
        SpreadMode::Pad,
        Transform::identity(),
    ) {
        let mut sheen_paint = Paint {
            shader,
            anti_alias: true,
            ..Paint::default()
        };
        sheen_paint.anti_alias = true;
        pixmap.fill_path(&panel_path, &sheen_paint, FillRule::Winding, transform, None);
    }

    // 3. 候选窗顶部预编辑区与分隔线
    if let Some(pre) = &layout.preedit_row {
        if let Some(aux) = &pre.aux_up {
            draw_buffer(
                pixmap,
                font_system,
                swash_cache,
                &aux.buffer,
                panel_x + pre.aux_up_x,
                panel_y + pre.aux_up_y,
                scale,
                pal.text_muted.with_alpha_mul(alpha),
                text_clip,
                None,
            );
        }
        if let Some(pbuf) = &pre.preedit {
            let pre_clip_x0 = ((panel_x + pre.preedit_x).max(panel_x + 2.0) * scale).floor() as i32;
            let pre_clip_x1 = ((panel_x + pre.preedit_x + pre.preedit_view_w + 2.0)
                .min(panel_right)
                * scale)
                .ceil() as i32;
            let pre_clip = (pre_clip_x0, text_clip.1, pre_clip_x1, text_clip.3);
            let scroll_x = motion.preedit_scroll_x.value(now_ms).max(0.0);
            draw_buffer(
                pixmap,
                font_system,
                swash_cache,
                &pbuf.buffer,
                panel_x + pre.preedit_x - scroll_x,
                panel_y + pre.preedit_y,
                scale,
                pal.text_secondary.with_alpha_mul(alpha),
                pre_clip,
                None,
            );
        }
        if motion.caret_visible {
            let cx = motion.caret_x.value(now_ms);
            if panel_x + cx >= panel_x + pre.preedit_x - 1.0 && panel_x + cx + 1.6 <= panel_right {
                let pulse = motion.caret_pulse_intensity(now_ms);
                let caret_h = (pre.row_h - 8.0).max(12.0) + pulse;
                let caret_y = panel_y + pre.preedit_y + 1.5 - pulse * 0.5;
                if let Some(rect) = build_rounded_rect(panel_x + cx, caret_y, 1.6, caret_h, 0.8) {
                    let caret_col = lerp_rgba(pal.primary, pal.text_active, pulse * 0.30);
                    let mut cp = Paint::default();
                    cp.set_color(caret_col.with_alpha_mul(alpha).to_skia());
                    cp.anti_alias = true;
                    pixmap.fill_path(&rect, &cp, FillRule::Winding, transform, None);
                }
            }
        }
        if !layout.candidates.is_empty() && anim_w > 20.0 {
            let mut pb = PathBuilder::new();
            pb.move_to(panel_x + 8.0, panel_y + pre.divider_y);
            pb.line_to(panel_x + anim_w - 8.0, panel_y + pre.divider_y);
            if let Some(line) = pb.finish() {
                let mut lp = Paint::default();
                lp.set_color(pal.divider.with_alpha_mul(alpha).to_skia());
                let stroke = Stroke {
                    width: 1.0,
                    ..Stroke::default()
                };
                pixmap.stroke_path(&line, &lp, &stroke, transform, None);
            }
        }
    }

    let page_dx = motion.page_slide_x.value(now_ms);
    let cand_alpha = alpha * motion.page_alpha.value(now_ms).clamp(0.0, 1.0);
    let is_expanding_w = anim_w + 0.5 < layout.panel_w;
    let _ = hovered_hit;

    // 预计算贴靠实时右缘的翻页按钮锚点与候选项右裁切线（避免展开期翻页按钮突兀闪现或与文字重叠）
    let (eff_prev_x, eff_next_x, pager_dx, cand_clip_right) =
        if let (Some(pb), Some(nb)) = (layout.prev_btn, layout.next_btn) {
            let dyn_right_rel = (anim_w - PANEL_PAD_X).min(layout.panel_w - PANEL_PAD_X);
            let next_rel = (dyn_right_rel - PAGER_BTN_W).min(nb.x);
            let prev_rel = (next_rel - PAGER_BTN_W - 2.0).min(pb.x);
            let dx = next_rel - nb.x;
            let right_limit = if prev_rel > PANEL_PAD_X + 16.0 {
                (panel_x + prev_rel - 4.0).min(panel_right)
            } else {
                panel_right
            };
            (Some(prev_rel), Some(next_rel), dx, right_limit)
        } else {
            (None, None, 0.0, panel_right)
        };

    let cand_text_clip = (
        text_clip.0,
        text_clip.1,
        ((cand_clip_right * scale).ceil() as i32).clamp(text_clip.0, text_clip.2),
        text_clip.3,
    );

    // 4a. 鼠标悬停 85ms 交叉淡入淡出轻质底纹（同时覆盖候选项与翻页按钮）
    let pager_start_x = layout.prev_btn.map(|r| r.x - 1.0);
    for ov in motion.hover_overlays(now_ms).into_iter().flatten() {
        let is_pager = pager_start_x.is_some_and(|px0| ov.rect.x >= px0);
        let dx = if is_pager { pager_dx } else { page_dx };
        let radius = if is_pager { 5.0 } else { PILL_RADIUS };
        let right_bound = if is_pager { panel_right } else { cand_clip_right };
        let hx = panel_x + ov.rect.x + dx;
        let hy = panel_y + ov.rect.y;
        let hw = ov.rect.w.min((right_bound - hx - 1.0).max(0.0));
        let hh = ov.rect.h.min((panel_bottom - hy - 1.0).max(0.0));
        let hover_a = (if is_pager { alpha } else { cand_alpha }) * ov.alpha;
        if hw > 6.0
            && hh > 6.0
            && hover_a > 0.005
            && let Some(hp) = build_rounded_rect(hx, hy, hw, hh, radius)
        {
            let mut hpaint = Paint::default();
            hpaint.set_color(pal.hover_bg.with_alpha_mul(hover_a).to_skia());
            hpaint.anti_alias = true;
            pixmap.fill_path(&hp, &hpaint, FillRule::Winding, transform, None);
        }
    }

    // 4. 物理滑动的高亮候选焦点胶囊 + WinUI 3 左侧 3px 主色竖条（带横移速度微压缩弹性）
    if motion.pill_visible {
        let px = panel_x + motion.pill_x.value(now_ms) + page_dx;
        let py = panel_y + motion.pill_y.value(now_ms);
        let max_pw = (cand_clip_right - px - 1.0).max(0.0);
        let max_ph = (panel_bottom - py - 2.0).max(0.0);
        let pw = motion.pill_w.value(now_ms).min(max_pw);
        let ph = motion.pill_h.value(now_ms).min(max_ph);
        if pw > 8.0
            && ph > 8.0
            && let Some(pill_path) = build_rounded_rect(px, py, pw, ph, PILL_RADIUS)
        {
            let mut pp = Paint::default();
            pp.set_color(pal.pill_bg.with_alpha_mul(cand_alpha).to_skia());
            pp.anti_alias = true;
            pixmap.fill_path(&pill_path, &pp, FillRule::Winding, transform, None);

            draw_elevation_border(
                pixmap,
                px,
                py,
                pw,
                ph,
                PILL_RADIUS,
                pal.pill_border,
                pal.pill_highlight,
                pal.pill_border,
                cand_alpha,
                transform,
            );

            // Magpie / WinUI 3 签名 3px 左侧竖条（横向切选高速移动时柔和压高，落位舒展回弹）
            let base_bar_h = (ph * 0.50).clamp(11.0, 16.0);
            let bar_h = (base_bar_h * motion.pill_accent_height_scale(now_ms)).max(8.0);
            let bar_y = py + (ph - bar_h) * 0.5;
            if let Some(bar_path) = build_rounded_rect(
                px + ACCENT_BAR_INSET_X,
                bar_y,
                ACCENT_BAR_W,
                bar_h,
                ACCENT_BAR_W * 0.5,
            ) {
                let mut bp = Paint::default();
                bp.set_color(pal.primary.with_alpha_mul(cand_alpha).to_skia());
                bp.anti_alias = true;
                pixmap.fill_path(&bar_path, &bp, FillRule::Winding, transform, None);
            }
        }
    }

    // 5. 绘制候选词（Tab / 前文纠错柔光 -> 神经下划线 -> 序号/候选/注释文字，展开期右缘柔和渐显）
    let active_diff = motion.diff_anim.filter(|d| d.is_active(now_ms));

    for cand in &layout.candidates {
        let is_active = layout.cursor_index == Some(cand.index);
        let item_left = panel_x + cand.rect.x + page_dx;
        let tx = panel_x + cand.text_x + page_dx;
        let ty = panel_y + cand.text_y;
        if item_left >= cand_clip_right || panel_y + cand.rect.y >= panel_bottom {
            continue;
        }
        let reveal_mul = if is_expanding_w {
            let fade_span = cand.rect.w.clamp(24.0, 56.0);
            ((cand_clip_right - item_left) / fade_span).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let item_alpha = cand_alpha * reveal_mul;
        if item_alpha <= 0.004 {
            continue;
        }

        // 5a. 差异字青蓝/微樱柔光背景（支持多段独立胶囊高亮，仅作用于候选 #0）
        let diff_glyph_params = if cand.index == 0
            && let Some(diff) = active_diff.as_ref()
        {
            let spans = diff.active_spans();
            let glow = diff.glow_intensity(now_ms);
            if glow > 0.01 {
                for &(ds, de) in spans {
                    if let Some((x0, x1)) = byte_range_x_span(&cand.text.buffer, ds, de) {
                        let gx0 = tx + x0 - 2.5;
                        let gx1 = (tx + x1 + 2.5).min(cand_clip_right - 2.0);
                        if gx1 > gx0 + 2.0
                            && let Some(glow_path) = build_rounded_rect(
                                gx0,
                                ty + 1.0,
                                gx1 - gx0,
                                cand.text.height - 2.0,
                                4.5,
                            )
                        {
                            let mut gp = Paint::default();
                            gp.set_color(pal.diff_glow.with_alpha_mul(item_alpha * glow).to_skia());
                            gp.anti_alias = true;
                            pixmap.fill_path(&glow_path, &gp, FillRule::Winding, transform, None);
                        }
                    }
                }
            }
            Some(DiffGlyphStyle {
                spans,
                lift_y: diff.lift_offset_y(now_ms),
                alpha: diff.glyph_alpha(now_ms),
            })
        } else {
            None
        };

        // 5b. 精致圆头神经预测下划线（受 cand_clip_right 裁切）
        if let Some((u0, u1)) = cand.underline_x {
            let ux0 = tx + u0 + 0.5;
            let ux1 = (tx + u1 - 0.5).min(cand_clip_right - 3.0);
            if ux1 > ux0 + 1.0 {
                let uy = ty + cand.text.height - 1.5;
                let mut pb = PathBuilder::new();
                pb.move_to(ux0, uy);
                pb.line_to(ux1, uy);
                if let Some(upath) = pb.finish() {
                    let mut up = Paint::default();
                    up.set_color(pal.neural_underline.with_alpha_mul(item_alpha).to_skia());
                    up.anti_alias = true;
                    let stroke = Stroke {
                        width: 1.5,
                        line_cap: LineCap::Round,
                        ..Stroke::default()
                    };
                    pixmap.stroke_path(&upath, &up, &stroke, transform, None);
                }
            }
        }

        // 5c. 序号、正文、注释
        if let Some(lb) = &cand.label {
            draw_buffer(
                pixmap,
                font_system,
                swash_cache,
                &lb.buffer,
                panel_x + cand.label_x + page_dx,
                panel_y + cand.label_y,
                scale,
                (if is_active { pal.label_active } else { pal.label }).with_alpha_mul(item_alpha),
                cand_text_clip,
                None,
            );
        }

        draw_buffer(
            pixmap,
            font_system,
            swash_cache,
            &cand.text.buffer,
            tx,
            ty,
            scale,
            (if is_active { pal.text_active } else { pal.text }).with_alpha_mul(item_alpha),
            cand_text_clip,
            diff_glyph_params,
        );

        // TODO(auto-punct-v1): 自动标点模型上线后在此处渲染候选句末半透明窄体幽灵标点。
        if let Some(gp) = &cand.ghost_punct {
            draw_buffer(
                pixmap,
                font_system,
                swash_cache,
                &gp.buffer,
                panel_x + cand.ghost_punct_x + page_dx,
                panel_y + cand.ghost_punct_y,
                scale,
                pal.ghost_punct.with_alpha_mul(item_alpha),
                cand_text_clip,
                None,
            );
        }

        if let Some(cm) = &cand.comment {
            if let Some(badge) = cand.comment_badge {
                let bx = panel_x + badge.x + page_dx;
                let by = panel_y + badge.y;
                let bw = badge.w.min((cand_clip_right - bx - 1.0).max(0.0));
                if bw > 4.0
                    && badge.h > 4.0
                    && let Some(bpath) =
                        build_rounded_rect(bx, by, bw, badge.h, COMMENT_BADGE_RADIUS)
                {
                    let mut bp = Paint::default();
                    bp.set_color(pal.sunken_well_bg.with_alpha_mul(item_alpha * 0.72).to_skia());
                    bp.anti_alias = true;
                    pixmap.fill_path(&bpath, &bp, FillRule::Winding, transform, None);

                    let mut bs = Paint::default();
                    bs.set_color(pal.cell_border.with_alpha_mul(item_alpha).to_skia());
                    bs.anti_alias = true;
                    let stroke = Stroke {
                        width: 1.0,
                        ..Stroke::default()
                    };
                    pixmap.stroke_path(&bpath, &bs, &stroke, transform, None);
                }
            }
            draw_buffer(
                pixmap,
                font_system,
                swash_cache,
                &cm.buffer,
                panel_x + cand.comment_x + page_dx,
                panel_y + cand.comment_y,
                scale,
                pal.text_muted.with_alpha_mul(item_alpha),
                cand_text_clip,
                None,
            );
        }
    }

    // 6. 翻页箭头（贴靠实时面板右缘平滑跟随，不再跨阈值突兀闪现）
    if let (Some(pb), Some(px_rel)) = (layout.prev_btn, eff_prev_x)
        && px_rel >= PANEL_PAD_X
        && panel_y + pb.y + pb.h <= panel_bottom + 1.0
    {
        draw_chevron(
            pixmap,
            panel_x + px_rel + pb.w * 0.5,
            panel_y + pb.y + pb.h * 0.5,
            true,
            (if layout.has_prev_page { pal.pager } else { pal.pager_disabled })
                .with_alpha_mul(alpha),
            transform,
        );
    }
    if let (Some(nb), Some(nx_rel)) = (layout.next_btn, eff_next_x)
        && nx_rel >= PANEL_PAD_X
        && panel_y + nb.y + nb.h <= panel_bottom + 1.0
    {
        draw_chevron(
            pixmap,
            panel_x + nx_rel + nb.w * 0.5,
            panel_y + nb.y + nb.h * 0.5,
            false,
            (if layout.has_next_page { pal.pager } else { pal.pager_disabled })
                .with_alpha_mul(alpha),
            transform,
        );
    }

    // 6. 底部 AuxDown 提示
    if let Some(aux) = &layout.aux_down
        && panel_y + aux.divider_y < panel_bottom
    {
        if !layout.candidates.is_empty() {
            let mut pb = PathBuilder::new();
            pb.move_to(panel_x + 8.0, panel_y + aux.divider_y);
            pb.line_to(panel_x + anim_w - 8.0, panel_y + aux.divider_y);
            if let Some(line) = pb.finish() {
                let mut lp = Paint::default();
                lp.set_color(pal.divider.with_alpha_mul(alpha).to_skia());
                let stroke = Stroke {
                    width: 1.0,
                    ..Stroke::default()
                };
                pixmap.stroke_path(&line, &lp, &stroke, transform, None);
            }
        }
        draw_buffer(
            pixmap,
            font_system,
            swash_cache,
            &aux.text.buffer,
            panel_x + aux.x,
            panel_y + aux.y,
            scale,
            pal.text_muted.with_alpha_mul(alpha),
            text_clip,
            None,
        );
    }

    // 8. 面板外层 WinUI 3 ControlElevationBorder（最后绘制保证 1px 高光锐利）
    draw_elevation_border(
        pixmap,
        panel_x,
        panel_y,
        anim_w,
        anim_h,
        PANEL_RADIUS,
        pal.border,
        pal.border_top,
        pal.border_bottom,
        alpha,
        transform,
    );
}

/// 将 tiny-skia 预乘 RGBA8888 拷贝并通道交换为预乘 BGRA8888（适配 Wayland ARGB8888 / XCB）。
pub fn copy_rgba_to_bgra(
    pixmap: &Pixmap,
    dst: &mut [u8],
    dst_width: u32,
    dst_height: u32,
    dst_stride: u32,
) {
    let w = pixmap.width().min(dst_width) as usize;
    let h = pixmap.height().min(dst_height) as usize;
    let src = pixmap.data();
    let src_stride = pixmap.width() as usize * 4;
    let dst_stride = dst_stride as usize;

    for row in 0..h {
        let s_row = &src[row * src_stride..row * src_stride + w * 4];
        let d_off = row * dst_stride;
        if d_off + w * 4 > dst.len() {
            break;
        }
        let d_row = &mut dst[d_off..d_off + w * 4];
        for (s_px, d_px) in s_row
            .as_chunks::<4>()
            .0
            .iter()
            .zip(d_row.as_chunks_mut::<4>().0.iter_mut())
        {
            d_px[0] = s_px[2]; // B
            d_px[1] = s_px[1]; // G
            d_px[2] = s_px[0]; // R
            d_px[3] = s_px[3]; // A
        }
    }
}
