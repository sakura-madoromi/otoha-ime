//! 二维多粒度词组修订矩阵 tiny-skia 光栅化（Magpie WinUI 3 / Fluent 2 × CLI Proxy API 风格）。

use cosmic_text::{FontSystem, SwashCache};
use tiny_skia::{
    FillRule, GradientStop, LineCap, Mask, Paint, PathBuilder, Pixmap, PixmapPaint, Point,
    RadialGradient, SpreadMode, Stroke, StrokeDash, Transform,
};

use crate::layout::RenderConfig;
use crate::matrix_layout::{MatrixHit, MatrixLayout};
use crate::motion::MotionState;
use crate::paint::{
    build_rounded_rect, draw_buffer, draw_chevron, draw_elevation_border, draw_soft_shadow,
    lerp_rgba,
};
use crate::tokens::{
    MATRIX_CELL_RADIUS, MATRIX_PIN_BAR_H, MATRIX_WELL_RADIUS, PANEL_RADIUS, Palette, Rgba,
    SHADOW_LEFT, SHADOW_TOP,
};

/// 绘制单列独立纵向滚动微三角指示（▴ / ▾）。
fn draw_micro_triangle(
    pixmap: &mut Pixmap,
    cx: f32,
    cy: f32,
    up: bool,
    color: Rgba,
    transform: Transform,
) {
    let half_w = 3.2;
    let half_h = 2.1;
    let mut pb = PathBuilder::new();
    if up {
        pb.move_to(cx, cy - half_h);
        pb.line_to(cx + half_w, cy + half_h);
        pb.line_to(cx - half_w, cy + half_h);
    } else {
        pb.move_to(cx - half_w, cy - half_h);
        pb.line_to(cx + half_w, cy - half_h);
        pb.line_to(cx, cy + half_h);
    }
    pb.close();
    if let Some(path) = pb.finish() {
        let mut paint = Paint::default();
        paint.set_color(color.to_skia());
        paint.anti_alias = true;
        pixmap.fill_path(&path, &paint, FillRule::Winding, transform, None);
    }
}

/// 将二维矩阵一帧渲染至预乘 RGBA Pixmap（复用调用方提供的离屏层与遮罩，避免过渡期逐帧堆分配）。
#[allow(clippy::too_many_arguments)]
pub fn render_matrix_pixmap(
    pixmap: &mut Pixmap,
    scratch_layer: &mut Option<Pixmap>,
    scratch_mask: &mut Option<Mask>,
    font_system: &mut FontSystem,
    swash_cache: &mut SwashCache,
    layout: &MatrixLayout,
    motion: &MotionState,
    cfg: &RenderConfig,
    hovered_hit: MatrixHit,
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

    let (anim_w_raw, anim_h_raw) = motion.matrix_panel_size(now_ms);
    let anim_w = if anim_w_raw > 1.0 {
        anim_w_raw
    } else {
        layout.panel_w
    }
    .max(64.0);
    let anim_h = if anim_h_raw > 1.0 {
        anim_h_raw
    } else {
        layout.panel_h
    }
    .max(48.0);

    let panel_x = SHADOW_LEFT;
    let panel_y = SHADOW_TOP + dy;
    let panel_right = panel_x + anim_w - 2.0;
    let panel_bottom = panel_y + anim_h - 2.0;
    let text_clip = (
        ((panel_x + 2.0) * scale).floor() as i32,
        ((panel_y + 2.0) * scale).floor() as i32,
        (panel_right * scale).ceil() as i32,
        (panel_bottom * scale).ceil() as i32,
    );
    let transform = Transform::from_scale(scale, scale);

    // 1. 柔和投影 + Mica 面板主体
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

    let Some(panel_path) = build_rounded_rect(panel_x, panel_y, anim_w, anim_h, PANEL_RADIUS) else {
        return;
    };
    let mut panel_paint = Paint::default();
    panel_paint.set_color(pal.panel_bg.with_alpha_mul(alpha).to_skia());
    panel_paint.anti_alias = true;
    pixmap.fill_path(&panel_path, &panel_paint, FillRule::Winding, transform, None);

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
        let sheen_paint = Paint {
            shader,
            anti_alias: true,
            ..Paint::default()
        };
        pixmap.fill_path(&panel_path, &sheen_paint, FillRule::Winding, transform, None);
    }

    // 2-12. 面板内部内容（展开/缩放过渡期复用离屏 Pixmap + Mask 严格裁切，杜绝穿帮与逐帧堆分配）
    let _ = hovered_hit;
    let needs_clip = anim_w + 0.5 < layout.panel_w || anim_h + 0.5 < layout.panel_h;
    if needs_clip {
        let pw = pixmap.width();
        let ph = pixmap.height();
        if scratch_layer
            .as_ref()
            .is_none_or(|p| p.width() != pw || p.height() != ph)
        {
            *scratch_layer = Pixmap::new(pw, ph);
        }
        if scratch_mask
            .as_ref()
            .is_none_or(|m| m.width() != pw || m.height() != ph)
        {
            *scratch_mask = Mask::new(pw, ph);
        }
        if let (Some(layer), Some(mask)) = (scratch_layer.as_mut(), scratch_mask.as_mut()) {
            layer.fill(tiny_skia::Color::TRANSPARENT);
            mask.clear();
            mask.fill_path(&panel_path, FillRule::Winding, true, transform);
            draw_matrix_interior(
                layer,
                font_system,
                swash_cache,
                layout,
                motion,
                &pal,
                alpha,
                scale,
                panel_x,
                panel_y,
                anim_w,
                panel_right,
                panel_bottom,
                text_clip,
                transform,
                now_ms,
            );
            pixmap.draw_pixmap(
                0,
                0,
                layer.as_ref(),
                &PixmapPaint::default(),
                Transform::identity(),
                Some(mask),
            );
        }
    } else {
        draw_matrix_interior(
            pixmap,
            font_system,
            swash_cache,
            layout,
            motion,
            &pal,
            alpha,
            scale,
            panel_x,
            panel_y,
            anim_w,
            panel_right,
            panel_bottom,
            text_clip,
            transform,
            now_ms,
        );
    }

    // 13. 面板外层 WinUI 3 ControlElevationBorder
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

#[allow(clippy::too_many_arguments)]
fn draw_matrix_interior(
    pixmap: &mut Pixmap,
    font_system: &mut FontSystem,
    swash_cache: &mut SwashCache,
    layout: &MatrixLayout,
    motion: &MotionState,
    pal: &Palette,
    alpha: f32,
    scale: f32,
    panel_x: f32,
    panel_y: f32,
    anim_w: f32,
    panel_right: f32,
    panel_bottom: f32,
    text_clip: (i32, i32, i32, i32),
    transform: Transform,
    now_ms: u64,
) {
    // 2. 顶部预编辑 / AuxUp 行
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
        let mut pb = PathBuilder::new();
        pb.move_to(panel_x + 8.0, panel_y + pre.divider_y);
        pb.line_to(panel_x + anim_w - 8.0, panel_y + pre.divider_y);
        if let Some(line) = pb.finish() {
            let mut lp = Paint::default();
            lp.set_color(pal.divider.with_alpha_mul(alpha).to_skia());
            pixmap.stroke_path(
                &line,
                &lp,
                &Stroke {
                    width: 1.0,
                    ..Stroke::default()
                },
                transform,
                None,
            );
        }
    }

    // 3. Row 0（当前整句浮起卡片主层）
    let hc = layout.header_card_rect;
    if hc.w > 4.0 && hc.h > 4.0
        && let Some(hpath) = build_rounded_rect(
            panel_x + hc.x,
            panel_y + hc.y,
            hc.w,
            hc.h,
            MATRIX_WELL_RADIUS,
        )
    {
        let mut hp = Paint::default();
        hp.set_color(pal.header_card_bg.with_alpha_mul(alpha).to_skia());
        hp.anti_alias = true;
        pixmap.fill_path(&hpath, &hp, FillRule::Winding, transform, None);

        draw_elevation_border(
            pixmap,
            panel_x + hc.x,
            panel_y + hc.y,
            hc.w,
            hc.h,
            MATRIX_WELL_RADIUS,
            pal.header_card_border,
            pal.pill_highlight,
            pal.border_bottom,
            alpha * 0.72,
            transform,
        );
    }

    // 4. CharRows 微沉凹槽（sunken well）背景（位于文字与高亮胶囊下方）
    let well = layout.char_well_rect;
    if well.w > 4.0 && well.h > 4.0
        && let Some(wpath) = build_rounded_rect(
            panel_x + well.x,
            panel_y + well.y,
            well.w,
            well.h,
            MATRIX_WELL_RADIUS,
        )
    {
        let mut wp = Paint::default();
        wp.set_color(pal.sunken_well_bg.with_alpha_mul(alpha).to_skia());
        wp.anti_alias = true;
        pixmap.fill_path(&wpath, &wp, FillRule::Winding, transform, None);

        let mut bp = Paint::default();
        bp.set_color(pal.sunken_well_border.with_alpha_mul(alpha).to_skia());
        bp.anti_alias = true;
        pixmap.stroke_path(
            &wpath,
            &bp,
            &Stroke {
                width: 1.0,
                ..Stroke::default()
            },
            transform,
            None,
        );
    }

    // 5. WordRows 与 CharRows 之间的 1px Fluent 横向分隔线
    if let Some(div_y) = layout.zone_divider_y {
        let mut pb = PathBuilder::new();
        pb.move_to(panel_x + well.x + 2.0, panel_y + div_y);
        pb.line_to(panel_x + well.x + well.w - 2.0, panel_y + div_y);
        if let Some(line) = pb.finish() {
            let mut lp = Paint::default();
            lp.set_color(pal.divider.with_alpha_mul(alpha).to_skia());
            pixmap.stroke_path(
                &line,
                &lp,
                &Stroke {
                    width: 1.0,
                    ..Stroke::default()
                },
                transform,
                None,
            );
        }
    }

    // 6. 单列细微纵分割参考线（辅助对齐词块与单字窄列，保持极低对比度）
    if layout.char_cols.len() > 1 {
        let mut line_paint = Paint::default();
        line_paint.set_color(pal.cell_border.with_alpha_mul(alpha).to_skia());
        let stroke = Stroke {
            width: 1.0,
            ..Stroke::default()
        };
        for col in layout.char_cols.iter().skip(1) {
            let lx = panel_x + col.x - 1.0;
            let mut pb = PathBuilder::new();
            pb.move_to(lx, panel_y + well.y + 4.0);
            pb.line_to(lx, panel_y + well.y + well.h - 4.0);
            if let Some(path) = pb.finish() {
                pixmap.stroke_path(&path, &line_paint, &stroke, transform, None);
            }
        }
    }

    // 7. 鼠标悬停 85ms 交叉淡入淡出轻质底纹（非焦点格）
    for ov in motion.hover_overlays(now_ms).into_iter().flatten() {
        let hover_a = alpha * ov.alpha;
        if hover_a > 0.005
            && let Some(hp) = build_rounded_rect(
                panel_x + ov.rect.x,
                panel_y + ov.rect.y,
                ov.rect.w,
                ov.rect.h,
                MATRIX_CELL_RADIUS,
            )
        {
            let mut hpaint = Paint::default();
            hpaint.set_color(pal.hover_bg.with_alpha_mul(hover_a).to_skia());
            hpaint.anti_alias = true;
            pixmap.fill_path(&hp, &hpaint, FillRule::Winding, transform, None);
        }
    }

    let vp_dx = motion.matrix_viewport_slide_x.value(now_ms);
    let content_x0 = ((panel_x + hc.x + 1.0).max(panel_x + 2.0) * scale).floor() as i32;
    let content_x1 = ((panel_x + hc.x + hc.w - 1.0).min(panel_right) * scale).ceil() as i32;

    // 8. 单一 2D 欠阻尼弹簧高亮胶囊（ControlElevationBorder + 克制主色轻填充，无霓虹光晕）
    if let Some((px_rel, py_rel, pw, ph)) = motion.matrix_pill_rect(now_ms) {
        let px = panel_x + px_rel;
        let py = panel_y + py_rel;
        let clamped_w = pw.min((panel_right - px - 1.0).max(0.0));
        let clamped_h = ph.min((panel_bottom - py - 1.0).max(0.0));
        if clamped_w > 6.0
            && clamped_h > 6.0
            && let Some(pill_path) =
                build_rounded_rect(px, py, clamped_w, clamped_h, MATRIX_CELL_RADIUS)
        {
            let mut base_p = Paint::default();
            base_p.set_color(pal.pill_bg.with_alpha_mul(alpha).to_skia());
            base_p.anti_alias = true;
            pixmap.fill_path(&pill_path, &base_p, FillRule::Winding, transform, None);

            let mut tint_p = Paint::default();
            tint_p.set_color(pal.matrix_pill_fill.with_alpha_mul(alpha).to_skia());
            tint_p.anti_alias = true;
            pixmap.fill_path(&pill_path, &tint_p, FillRule::Winding, transform, None);

            draw_elevation_border(
                pixmap,
                px,
                py,
                clamped_w,
                clamped_h,
                MATRIX_CELL_RADIUS,
                pal.primary.with_alpha_mul(0.55),
                pal.pill_highlight,
                pal.pill_border,
                alpha,
                transform,
            );
        }
    }

    // 9. 绘制 Row 0 词块、锁定 2px 实线 / 低置信琥珀细虚线与可选幽灵标点（含视口横移轻滑）
    for ch in &layout.header_chunks {
        let cell_clip = (
            (((panel_x + ch.rect.x + 1.0).max(panel_x + 2.0) * scale).floor() as i32)
                .max(content_x0),
            text_clip.1,
            (((panel_x + ch.rect.x + ch.rect.w - 1.0).min(panel_right) * scale).ceil() as i32)
                .min(content_x1),
            text_clip.3,
        );
        draw_buffer(
            pixmap,
            font_system,
            swash_cache,
            &ch.text.buffer,
            panel_x + ch.text_x + vp_dx,
            panel_y + ch.text_y,
            scale,
            pal.text_active.with_alpha_mul(alpha),
            cell_clip,
            None,
        );

        let bar_x0 = panel_x + ch.rect.x + 5.0;
        let bar_x1 = (panel_x + ch.rect.x + ch.rect.w - 5.0).min(panel_right - 2.0);
        let bar_y = panel_y + ch.rect.y + ch.rect.h - 0.5;
        if bar_x1 > bar_x0 + 4.0 {
            if ch.pinned {
                if let Some(bar_path) = build_rounded_rect(
                    bar_x0,
                    bar_y - MATRIX_PIN_BAR_H * 0.5,
                    bar_x1 - bar_x0,
                    MATRIX_PIN_BAR_H,
                    MATRIX_PIN_BAR_H * 0.5,
                ) {
                    let mut bp = Paint::default();
                    bp.set_color(pal.pin_bar.with_alpha_mul(alpha).to_skia());
                    bp.anti_alias = true;
                    pixmap.fill_path(&bar_path, &bp, FillRule::Winding, transform, None);
                }
            } else if ch.is_low_margin {
                let mut pb = PathBuilder::new();
                pb.move_to(bar_x0, bar_y);
                pb.line_to(bar_x1, bar_y);
                if let Some(line) = pb.finish() {
                    let mut ap = Paint::default();
                    ap.set_color(pal.low_margin_amber.with_alpha_mul(alpha).to_skia());
                    ap.anti_alias = true;
                    let stroke = Stroke {
                        width: 1.5,
                        line_cap: LineCap::Round,
                        dash: StrokeDash::new(vec![3.5, 3.0], 0.0),
                        ..Stroke::default()
                    };
                    pixmap.stroke_path(&line, &ap, &stroke, transform, None);
                }
            }
        }
    }

    // TODO(auto-punct-v1): 自动标点模型上线后绘制 Row 0 句末半透明窄体幽灵标点。
    if let Some(gp) = &layout.ghost_punct {
        draw_buffer(
            pixmap,
            font_system,
            swash_cache,
            &gp.buffer,
            panel_x + layout.ghost_punct_x,
            panel_y + layout.ghost_punct_y,
            scale,
            pal.ghost_punct.with_alpha_mul(alpha),
            text_clip,
            None,
        );
    }

    // 10. 绘制 WordRows 跨列备选词（空槽渲染安静的 `—`，支持视口横移轻滑）
    for cell in &layout.word_cells {
        let cell_clip = (
            (((panel_x + cell.rect.x + 1.0).max(panel_x + 2.0) * scale).floor() as i32)
                .max(content_x0),
            text_clip.1,
            (((panel_x + cell.rect.x + cell.rect.w - 1.0).min(panel_right) * scale).ceil() as i32)
                .min(content_x1),
            text_clip.3,
        );
        if let Some(word) = &cell.text {
            let color = if cell.is_focused {
                pal.text_active
            } else {
                pal.text
            };
            draw_buffer(
                pixmap,
                font_system,
                swash_cache,
                &word.buffer,
                panel_x + cell.text_x + vp_dx,
                panel_y + cell.text_y,
                scale,
                color.with_alpha_mul(alpha),
                cell_clip,
                None,
            );
        } else if let Some(dash) = &cell.empty_dash {
            draw_buffer(
                pixmap,
                font_system,
                swash_cache,
                &dash.buffer,
                panel_x + cell.empty_dash_x + vp_dx,
                panel_y + cell.empty_dash_y,
                scale,
                pal.slot_empty_dash.with_alpha_mul(alpha),
                cell_clip,
                None,
            );
        }
    }

    // 11. 绘制 CharRows 分裂单字列与每列独立 ▴/▾ 滚动微提示（含单列纵向微滑与视口横移轻滑）
    let well_clip_y0 = ((panel_y + well.y + 1.0) * scale).floor() as i32;
    let well_clip_y1 = ((panel_y + well.y + well.h - 1.0).min(panel_bottom) * scale).ceil() as i32;
    for col in &layout.char_cols {
        if col.can_scroll_up
            && let Some(r) = col.scroll_up_rect
        {
            draw_micro_triangle(
                pixmap,
                panel_x + r.x + r.w * 0.5,
                panel_y + r.y + r.h * 0.5,
                true,
                pal.overflow_cue.with_alpha_mul(alpha),
                transform,
            );
        }
        if col.can_scroll_down
            && let Some(r) = col.scroll_down_rect
        {
            draw_micro_triangle(
                pixmap,
                panel_x + r.x + r.w * 0.5,
                panel_y + r.y + r.h * 0.5,
                false,
                pal.overflow_cue.with_alpha_mul(alpha),
                transform,
            );
        }

        let col_dy = motion.matrix_col_scroll_offset_y(col.col_idx, now_ms);
        let col_cells_y0 = col
            .cells
            .first()
            .map(|c| ((panel_y + c.rect.y) * scale).floor() as i32)
            .unwrap_or(well_clip_y0)
            .max(well_clip_y0);
        let col_cells_y1 = col
            .cells
            .last()
            .map(|c| ((panel_y + c.rect.y + c.rect.h) * scale).ceil() as i32)
            .unwrap_or(well_clip_y1)
            .min(well_clip_y1);

        for cell in &col.cells {
            if let Some(st) = &cell.text {
                let color = if cell.is_focused {
                    pal.text_active
                } else {
                    pal.text
                };
                let cell_clip = (
                    (((panel_x + cell.rect.x + 1.0).max(panel_x + 2.0) * scale).floor() as i32)
                        .max(content_x0),
                    col_cells_y0.max(text_clip.1),
                    (((panel_x + cell.rect.x + cell.rect.w - 1.0).min(panel_right) * scale).ceil()
                        as i32)
                        .min(content_x1),
                    col_cells_y1.min(text_clip.3),
                );
                draw_buffer(
                    pixmap,
                    font_system,
                    swash_cache,
                    &st.buffer,
                    panel_x + cell.text_x + vp_dx,
                    panel_y + cell.text_y + col_dy,
                    scale,
                    color.with_alpha_mul(alpha),
                    cell_clip,
                    None,
                );
            }
        }
    }

    // 12. 左右视口溢出指示（‹ / ›）
    if layout.has_left_overflow
        && let Some(lr) = layout.left_rail_rect
    {
        draw_chevron(
            pixmap,
            panel_x + lr.x + lr.w * 0.5,
            panel_y + lr.y + lr.h * 0.5,
            true,
            pal.overflow_cue.with_alpha_mul(alpha),
            transform,
        );
    }
    if layout.has_right_overflow
        && let Some(rr) = layout.right_rail_rect
    {
        draw_chevron(
            pixmap,
            panel_x + rr.x + rr.w * 0.5,
            panel_y + rr.y + rr.h * 0.5,
            false,
            pal.overflow_cue.with_alpha_mul(alpha),
            transform,
        );
    }
}
