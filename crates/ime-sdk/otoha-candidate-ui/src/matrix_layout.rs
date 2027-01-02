//! 音节时间轴对齐的二维多粒度词组修订矩阵排版、视口裁剪与 2D 鼠标命中测试（零数字序号）。

use cosmic_text::{FontSystem, Weight};

use crate::layout::{
    LogicalRect, PreeditRowLayout, RenderConfig, ResolvedFonts, ShapedText, cursor_byte_to_x,
    shape_single_line,
};
use crate::tokens::{
    DEFAULT_MAX_LOGICAL_W, MATRIX_CELL_PAD_X, MATRIX_CELL_PAD_Y, MATRIX_CHAR_CELL_PAD_Y,
    MATRIX_CHUNK_EXTRA_PAD, MATRIX_COL_GAP, MATRIX_DEFAULT_LOW_MARGIN, MATRIX_HEADER_PAD_Y,
    MATRIX_MAX_WORD_ROWS, MATRIX_OVERFLOW_RAIL_W, MATRIX_ROW_GAP, MATRIX_SCROLL_CUE_H,
    MATRIX_VISIBLE_CHAR_ROWS, MATRIX_WELL_PAD_X, MATRIX_WELL_PAD_Y, MATRIX_ZONE_GAP, PANEL_PAD_X,
    PANEL_PAD_Y, PREEDIT_PAD_X, PREEDIT_PAD_Y, SHADOW_BOTTOM, SHADOW_LEFT, SHADOW_RIGHT,
    SHADOW_TOP,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MatrixZone {
    #[default]
    HeaderRow0 = 0,
    WordRows = 1,
    CharRows = 2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MatrixHit {
    #[default]
    None,
    HeaderRow0 {
        chunk_idx: usize,
        col_idx: usize,
    },
    WordCell {
        chunk_idx: usize,
        col_idx: usize,
        row_in_zone: usize,
    },
    CharCell {
        col_idx: usize,
        row_in_zone: usize,
    },
    ColScrollUp {
        col_idx: usize,
    },
    ColScrollDown {
        col_idx: usize,
    },
    ViewportPrev,
    ViewportNext,
}

#[derive(Debug, Clone)]
pub struct MatrixChunkInput {
    pub col_start: usize,
    pub col_end: usize,
    pub current_text: String,
    pub min_margin: f32,
    pub pinned: bool,
    pub explicit_pin: bool,
    pub alt_words: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct MatrixCharColInput {
    pub col_idx: usize,
    pub current_char: String,
    pub margin: f32,
    pub pinned: bool,
    pub scroll_offset: usize,
    pub alt_chars: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct MatrixSnapshot {
    pub preedit: String,
    pub preedit_cursor: Option<usize>,
    pub aux_up: String,
    /// TODO(auto-punct-v1): 可选句末幽灵标点 UTF-8（半透明窄体预览）。
    pub ghost_punct: Option<String>,
    pub chunks: Vec<MatrixChunkInput>,
    pub char_cols: Vec<MatrixCharColInput>,
    pub word_row_count: usize,
    pub visible_char_rows: usize,
    pub focus_zone: MatrixZone,
    pub focus_col_idx: usize,
    pub focus_row_in_zone: usize,
    pub low_margin_threshold: f32,
    pub visible: bool,
}

pub struct MatrixHeaderChunkLayout {
    pub chunk_idx: usize,
    pub col_start: usize,
    pub col_end: usize,
    pub rect: LogicalRect,
    pub text: ShapedText,
    pub text_x: f32,
    pub text_y: f32,
    pub pinned: bool,
    pub explicit_pin: bool,
    pub is_low_margin: bool,
    pub clipped_left: bool,
    pub clipped_right: bool,
}

pub struct MatrixWordCellLayout {
    pub chunk_idx: usize,
    pub col_start: usize,
    pub col_end: usize,
    pub row_in_zone: usize,
    pub rect: LogicalRect,
    pub text: Option<ShapedText>,
    pub text_x: f32,
    pub text_y: f32,
    pub empty_dash: Option<ShapedText>,
    pub empty_dash_x: f32,
    pub empty_dash_y: f32,
    pub is_focused: bool,
    pub clipped_left: bool,
    pub clipped_right: bool,
}

pub struct MatrixCharCellLayout {
    pub col_idx: usize,
    pub row_in_zone: usize,
    pub rect: LogicalRect,
    pub text: Option<ShapedText>,
    pub text_x: f32,
    pub text_y: f32,
    pub is_focused: bool,
}

pub struct MatrixCharColLayout {
    pub col_idx: usize,
    pub x: f32,
    pub w: f32,
    pub can_scroll_up: bool,
    pub can_scroll_down: bool,
    pub scroll_up_rect: Option<LogicalRect>,
    pub scroll_down_rect: Option<LogicalRect>,
    pub cells: Vec<MatrixCharCellLayout>,
}

pub struct MatrixLayout {
    pub panel_w: f32,
    pub panel_h: f32,
    pub total_w: f32,
    pub total_h: f32,
    pub preedit_row: Option<PreeditRowLayout>,
    /// 所有逻辑音节列宽（长度 = M）
    pub col_widths: Vec<f32>,
    /// 当前水平可见列窗口 `[vis_col_start..vis_col_end)`
    pub vis_col_start: usize,
    pub vis_col_end: usize,
    /// 可见列在面板内部坐标系下的起点 X（`vis_col_x[i]` 对应列 `vis_col_start + i`）
    pub vis_col_x: Vec<f32>,
    pub has_left_overflow: bool,
    pub has_right_overflow: bool,
    pub left_rail_rect: Option<LogicalRect>,
    pub right_rail_rect: Option<LogicalRect>,
    /// Row 0 浮起卡片容器矩形
    pub header_card_rect: LogicalRect,
    pub header_chunks: Vec<MatrixHeaderChunkLayout>,
    /// TODO(auto-punct-v1): Row 0 句末幽灵标点
    pub ghost_punct: Option<ShapedText>,
    pub ghost_punct_x: f32,
    pub ghost_punct_y: f32,
    /// WordRows 行数（0..=3）
    pub word_row_count: usize,
    pub word_cells: Vec<MatrixWordCellLayout>,
    /// WordRows 与 CharRows 之间的 1px Fluent 横向分隔线 Y
    pub zone_divider_y: Option<f32>,
    /// CharRows 微沉凹槽（sunken well）外框矩形
    pub char_well_rect: LogicalRect,
    pub char_cols: Vec<MatrixCharColLayout>,
    pub visible_char_rows: usize,
    /// 当前聚焦目标矩形（用于 2D 弹簧胶囊插值）
    pub active_pill_rect: Option<(f32, f32, f32, f32)>,
    pub focus_zone: MatrixZone,
    pub focus_col_idx: usize,
    pub focus_row_in_zone: usize,
}

impl MatrixLayout {
    pub fn empty() -> Self {
        Self {
            panel_w: 0.0,
            panel_h: 0.0,
            total_w: 0.0,
            total_h: 0.0,
            preedit_row: None,
            col_widths: Vec::new(),
            vis_col_start: 0,
            vis_col_end: 0,
            vis_col_x: Vec::new(),
            has_left_overflow: false,
            has_right_overflow: false,
            left_rail_rect: None,
            right_rail_rect: None,
            header_card_rect: LogicalRect::default(),
            header_chunks: Vec::new(),
            ghost_punct: None,
            ghost_punct_x: 0.0,
            ghost_punct_y: 0.0,
            word_row_count: 0,
            word_cells: Vec::new(),
            zone_divider_y: None,
            char_well_rect: LogicalRect::default(),
            char_cols: Vec::new(),
            visible_char_rows: MATRIX_VISIBLE_CHAR_ROWS,
            active_pill_rect: None,
            focus_zone: MatrixZone::HeaderRow0,
            focus_col_idx: 0,
            focus_row_in_zone: 0,
        }
    }

    /// 给定面板坐标 X，定位所覆盖可见列区间 `[c0..c1)` 中最接近指针的音节列。
    fn col_at_x(&self, px: f32, c0: usize, c1: usize) -> usize {
        if c0 >= c1 {
            return c0;
        }
        for col in c0..c1 {
            if col < self.vis_col_start || col >= self.vis_col_end {
                continue;
            }
            let local = col - self.vis_col_start;
            let cx = self.vis_col_x[local];
            let cw = self.col_widths[col];
            if px <= cx + cw + MATRIX_COL_GAP * 0.5 {
                return col;
            }
        }
        (c1 - 1).min(self.vis_col_end.saturating_sub(1))
    }

    /// 2D 鼠标命中测试（传入相对窗口左上角的逻辑像素坐标）。
    pub fn hit_test(&self, logical_x: f32, logical_y: f32) -> MatrixHit {
        if self.panel_w <= 0.0 || self.panel_h <= 0.0 {
            return MatrixHit::None;
        }
        let px = logical_x - SHADOW_LEFT;
        let py = logical_y - SHADOW_TOP;

        if let Some(r) = self.left_rail_rect
            && r.contains(px, py)
        {
            return MatrixHit::ViewportPrev;
        }
        if let Some(r) = self.right_rail_rect
            && r.contains(px, py)
        {
            return MatrixHit::ViewportNext;
        }

        // 单列独立上下滚动热区优先于单字单元格
        for col in &self.char_cols {
            if col.can_scroll_up
                && let Some(r) = col.scroll_up_rect
                && r.contains(px, py)
            {
                return MatrixHit::ColScrollUp {
                    col_idx: col.col_idx,
                };
            }
            if col.can_scroll_down
                && let Some(r) = col.scroll_down_rect
                && r.contains(px, py)
            {
                return MatrixHit::ColScrollDown {
                    col_idx: col.col_idx,
                };
            }
        }

        for ch in &self.header_chunks {
            if ch.rect.contains(px, py) {
                let c0 = ch.col_start.max(self.vis_col_start);
                let c1 = ch.col_end.min(self.vis_col_end);
                return MatrixHit::HeaderRow0 {
                    chunk_idx: ch.chunk_idx,
                    col_idx: self.col_at_x(px, c0, c1),
                };
            }
        }

        for cell in &self.word_cells {
            if cell.text.is_some() && cell.rect.contains(px, py) {
                let c0 = cell.col_start.max(self.vis_col_start);
                let c1 = cell.col_end.min(self.vis_col_end);
                return MatrixHit::WordCell {
                    chunk_idx: cell.chunk_idx,
                    col_idx: self.col_at_x(px, c0, c1),
                    row_in_zone: cell.row_in_zone,
                };
            }
        }

        for col in &self.char_cols {
            for cell in &col.cells {
                if cell.text.is_some() && cell.rect.contains(px, py) {
                    return MatrixHit::CharCell {
                        col_idx: cell.col_idx,
                        row_in_zone: cell.row_in_zone,
                    };
                }
            }
        }

        MatrixHit::None
    }
}

/// 计算可见列窗口 `[vis_col_start..vis_col_end)`，以 `active_col` 为中心展开。
fn compute_visible_window(
    col_widths: &[f32],
    active_col: usize,
    avail_grid_w: f32,
) -> (usize, usize, bool, bool) {
    let n = col_widths.len();
    if n == 0 {
        return (0, 0, false, false);
    }
    let total_w: f32 = col_widths.iter().sum::<f32>() + (n.saturating_sub(1) as f32) * MATRIX_COL_GAP;
    if total_w <= avail_grid_w {
        return (0, n, false, false);
    }

    let active = active_col.min(n - 1);
    let inner_budget = (avail_grid_w - MATRIX_OVERFLOW_RAIL_W * 2.0).max(col_widths[active]);

    let mut start = active;
    let mut end = active + 1;
    let mut used = col_widths[active];
    let mut prefer_left = false;

    loop {
        let can_left = start > 0 && used + MATRIX_COL_GAP + col_widths[start - 1] <= inner_budget;
        let can_right = end < n && used + MATRIX_COL_GAP + col_widths[end] <= inner_budget;
        if !can_left && !can_right {
            break;
        }
        let take_left = if can_left && can_right {
            let left_dist = active - start;
            let right_dist = (end - 1) - active;
            if left_dist < right_dist {
                true
            } else if right_dist < left_dist {
                false
            } else {
                prefer_left
            }
        } else {
            can_left
        };

        if take_left {
            start -= 1;
            used += MATRIX_COL_GAP + col_widths[start];
            prefer_left = false;
        } else {
            used += MATRIX_COL_GAP + col_widths[end];
            end += 1;
            prefer_left = true;
        }
    }

    (start, end, start > 0, end < n)
}

pub fn build_matrix_layout(
    font_system: &mut FontSystem,
    fonts: &ResolvedFonts,
    snap: &MatrixSnapshot,
    cfg: &RenderConfig,
) -> MatrixLayout {
    let max_chunk_col = snap
        .chunks
        .iter()
        .map(|c| c.col_end)
        .max()
        .unwrap_or(0);
    let col_count = snap.char_cols.len().max(max_chunk_col);
    if col_count == 0 {
        return MatrixLayout::empty();
    }

    let base_fs = cfg.font_size_px.clamp(11.0, 28.0);
    let header_fs = base_fs;
    let header_lh = (header_fs * 1.38).round();
    let word_fs = (base_fs * 0.96).round().max(11.0);
    let word_lh = (word_fs * 1.35).round();
    let char_fs = (base_fs * 0.96).round().max(11.0);
    let char_lh = (char_fs * 1.34).round();
    let preedit_fs = (base_fs * 0.88).round().max(12.0);
    let preedit_lh = (preedit_fs * 1.34).round();
    let ghost_fs = (base_fs * 0.86).round().max(11.0);
    let ghost_lh = (ghost_fs * 1.30).round();

    let visible_char_rows = if snap.visible_char_rows == 0 {
        MATRIX_VISIBLE_CHAR_ROWS
    } else {
        snap.visible_char_rows.clamp(1, 8)
    };
    let low_margin_threshold = if snap.low_margin_threshold.is_finite()
        && snap.low_margin_threshold > 0.0
    {
        snap.low_margin_threshold
    } else {
        MATRIX_DEFAULT_LOW_MARGIN
    };

    let inferred_word_rows = snap
        .chunks
        .iter()
        .map(|c| c.alt_words.len())
        .max()
        .unwrap_or(0)
        .min(MATRIX_MAX_WORD_ROWS);
    let word_row_count = snap.word_row_count.max(inferred_word_rows).min(MATRIX_MAX_WORD_ROWS);

    // 1. 基准单字格宽度（确保单字窄列整齐统一）
    let baseline_hanzi = shape_single_line(
        font_system,
        "汉",
        char_fs,
        char_lh,
        Weight::NORMAL,
        fonts.cjk_family(),
    );
    let baseline_single_w = (baseline_hanzi.width + MATRIX_CELL_PAD_X * 2.0).ceil();

    let mut col_widths = vec![baseline_single_w; col_count];

    // 按每列实际单字（current_char 与当前可视窗口内 alt_chars）更新单字最小列宽
    let mut col_by_idx: Vec<Option<&MatrixCharColInput>> = vec![None; col_count];
    for c in &snap.char_cols {
        if c.col_idx < col_count {
            col_by_idx[c.col_idx] = Some(c);
        }
    }
    for (i, opt_col) in col_by_idx.iter().enumerate() {
        let Some(col) = opt_col else {
            continue;
        };
        let mut w = col_widths[i];
        if !col.current_char.is_empty() {
            let st = shape_single_line(
                font_system,
                &col.current_char,
                header_fs,
                header_lh,
                Weight::MEDIUM,
                fonts.cjk_family(),
            );
            w = w.max((st.width + MATRIX_CELL_PAD_X * 2.0).ceil());
        }
        let scroll_offset = col.scroll_offset.min(col.alt_chars.len());
        let end = scroll_offset
            .saturating_add(visible_char_rows)
            .min(col.alt_chars.len());
        for ch in col.alt_chars.get(scroll_offset..end).unwrap_or(&[]) {
            let st = shape_single_line(
                font_system,
                ch,
                char_fs,
                char_lh,
                Weight::NORMAL,
                fonts.cjk_family(),
            );
            w = w.max((st.width + MATRIX_CELL_PAD_X * 2.0).ceil());
        }
        col_widths[i] = w.ceil();
    }

    // 2. 跨列词块均摊宽度：col_w[i] = max(single_char_cell_w, evenly_distributed_chunk_word_w)
    for ch in &snap.chunks {
        let c0 = ch.col_start.min(col_count);
        let c1 = ch.col_end.min(col_count);
        if c0 >= c1 {
            continue;
        }
        let span = c1 - c0;
        let mut needed_w = 0.0_f32;
        if !ch.current_text.is_empty() {
            let st = shape_single_line(
                font_system,
                &ch.current_text,
                header_fs,
                header_lh,
                Weight::MEDIUM,
                fonts.cjk_family(),
            );
            needed_w = needed_w.max(st.width + MATRIX_CELL_PAD_X * 2.0 + MATRIX_CHUNK_EXTRA_PAD);
        }
        for word in ch.alt_words.iter().take(word_row_count.max(1)) {
            if !word.is_empty() {
                let st = shape_single_line(
                    font_system,
                    word,
                    word_fs,
                    word_lh,
                    Weight::MEDIUM,
                    fonts.cjk_family(),
                );
                needed_w = needed_w.max(st.width + MATRIX_CELL_PAD_X * 2.0 + MATRIX_CHUNK_EXTRA_PAD);
            }
        }
        let internal_gaps = (span.saturating_sub(1) as f32) * MATRIX_COL_GAP;
        let even_w = ((needed_w - internal_gaps) / span as f32).ceil();
        for w in &mut col_widths[c0..c1] {
            *w = (*w).max(even_w);
        }
    }

    // 3. 水平视口裁剪（超长句以 focus_col_idx 为中心并预留 ‹/› 边缘提示）
    let max_panel_w = if cfg.max_logical_w.is_finite() && cfg.max_logical_w >= 320.0 {
        cfg.max_logical_w
    } else {
        DEFAULT_MAX_LOGICAL_W
    };
    let avail_grid_w = (max_panel_w - PANEL_PAD_X * 2.0 - MATRIX_WELL_PAD_X * 2.0).max(200.0);
    let focus_col = snap.focus_col_idx.min(col_count - 1);
    let (vis_col_start, vis_col_end, has_left_overflow, has_right_overflow) =
        compute_visible_window(&col_widths, focus_col, avail_grid_w);

    let grid_x_offset = PANEL_PAD_X
        + MATRIX_WELL_PAD_X
        + if has_left_overflow {
            MATRIX_OVERFLOW_RAIL_W
        } else {
            0.0
        };

    let mut vis_col_x = Vec::with_capacity(vis_col_end - vis_col_start);
    let mut run_x = grid_x_offset;
    for w in &col_widths[vis_col_start..vis_col_end] {
        vis_col_x.push(run_x);
        run_x += *w + MATRIX_COL_GAP;
    }
    let vis_grid_w = if vis_col_end > vis_col_start {
        run_x - MATRIX_COL_GAP - grid_x_offset
    } else {
        0.0
    };

    let mut cur_y = PANEL_PAD_Y;

    // 4. 顶部预编辑 / AuxUp 行
    let show_preedit_str = !snap.preedit.is_empty();
    let show_aux_up = !snap.aux_up.is_empty();
    let mut max_content_w = vis_grid_w
        + MATRIX_WELL_PAD_X * 2.0
        + if has_left_overflow {
            MATRIX_OVERFLOW_RAIL_W
        } else {
            0.0
        }
        + if has_right_overflow {
            MATRIX_OVERFLOW_RAIL_W
        } else {
            0.0
        };

    let preedit_row = if show_preedit_str || show_aux_up {
        let mut x = PANEL_PAD_X + PREEDIT_PAD_X;
        let y = cur_y + PREEDIT_PAD_Y;
        let aux_shaped = if show_aux_up {
            let st = shape_single_line(
                font_system,
                &snap.aux_up,
                preedit_fs,
                preedit_lh,
                Weight::NORMAL,
                fonts.cjk_family(),
            );
            let ax = x;
            x += st.width + if show_preedit_str { 8.0 } else { 0.0 };
            Some((st, ax))
        } else {
            None
        };

        let avail_pre_w = (max_panel_w - PANEL_PAD_X * 2.0 - PREEDIT_PAD_X - (x - PANEL_PAD_X))
            .max(160.0);
        let (pre_shaped, pre_x, pre_scroll_x, pre_view_w, caret_x) = if show_preedit_str {
            let st = shape_single_line(
                font_system,
                &snap.preedit,
                preedit_fs,
                preedit_lh,
                Weight::MEDIUM,
                fonts.preedit_family(&snap.preedit),
            );
            let px = x;
            let caret_rel = snap
                .preedit_cursor
                .map(|c| cursor_byte_to_x(&st.buffer, c.min(snap.preedit.len())));
            let (scroll_x, view_w) = if st.width > avail_pre_w {
                let focus_x = caret_rel.unwrap_or(st.width);
                let max_scroll = (st.width - avail_pre_w).max(0.0);
                let sx = (focus_x - (avail_pre_w - 14.0)).clamp(0.0, max_scroll);
                (sx, avail_pre_w)
            } else {
                (0.0, st.width)
            };
            let cx = caret_rel.map(|rel| px + (rel - scroll_x).clamp(0.0, view_w));
            x += view_w + 2.0;
            (Some(st), px, scroll_x, view_w, cx)
        } else {
            (None, x, 0.0, 0.0, None)
        };

        max_content_w = max_content_w.max(x + PREEDIT_PAD_X - PANEL_PAD_X);
        let row_h = preedit_lh + PREEDIT_PAD_Y * 2.0;
        let divider_y = cur_y + row_h + 2.0;
        cur_y = divider_y + 5.0;

        let (aux_up, aux_up_x) = match aux_shaped {
            Some((st, ax)) => (Some(st), ax),
            None => (None, 0.0),
        };
        Some(PreeditRowLayout {
            preedit: pre_shaped,
            preedit_x: pre_x,
            preedit_y: y,
            preedit_scroll_x: pre_scroll_x,
            preedit_view_w: pre_view_w,
            caret_x,
            aux_up,
            aux_up_x,
            aux_up_y: y,
            divider_y,
            row_h,
        })
    } else {
        None
    };

    // 辅助函数：将任意逻辑列区间 [c0..c1) 映射到可见矩形 (x, w, clipped_left, clipped_right)
    let span_to_vis_x = |c0: usize, c1: usize| -> Option<(f32, f32, bool, bool)> {
        if c0 >= c1 || c1 <= vis_col_start || c0 >= vis_col_end {
            return None;
        }
        let vc0 = c0.max(vis_col_start);
        let vc1 = c1.min(vis_col_end);
        let x0 = vis_col_x[vc0 - vis_col_start];
        let last = vc1 - 1;
        let x1 = vis_col_x[last - vis_col_start] + col_widths[last];
        Some((x0, (x1 - x0).max(1.0), c0 < vis_col_start, c1 > vis_col_end))
    };

    // TODO(auto-punct-v1): 自动标点模型启用后在 Row 0 句末绘制半透明窄体幽灵标点。
    let ghost_punct_shaped = snap
        .ghost_punct
        .as_deref()
        .filter(|g| !g.is_empty() && !has_right_overflow)
        .map(|g| {
            shape_single_line(
                font_system,
                g,
                ghost_fs,
                ghost_lh,
                Weight::LIGHT,
                fonts.cjk_family(),
            )
        });
    let ghost_extra_w = ghost_punct_shaped
        .as_ref()
        .map(|g| g.width + 6.0)
        .unwrap_or(0.0);
    let left_rail_w = if has_left_overflow {
        MATRIX_OVERFLOW_RAIL_W
    } else {
        0.0
    };
    let right_rail_w = if has_right_overflow {
        MATRIX_OVERFLOW_RAIL_W
    } else {
        0.0
    };
    let unified_card_w = vis_grid_w + MATRIX_WELL_PAD_X * 2.0 + ghost_extra_w;
    if ghost_extra_w > 0.0 {
        max_content_w = max_content_w.max(unified_card_w + left_rail_w + right_rail_w);
    }

    let grid_top_y = cur_y;
    let mut active_pill_rect = None;

    // 5. Row 0（当前整句浮起卡片条）
    let header_row_h = (header_lh + MATRIX_HEADER_PAD_Y * 2.0 + 4.0).ceil();
    let header_card_rect = LogicalRect {
        x: grid_x_offset - MATRIX_WELL_PAD_X,
        y: cur_y,
        w: unified_card_w,
        h: header_row_h,
    };

    let mut header_chunks = Vec::with_capacity(snap.chunks.len());
    for (chunk_idx, ch) in snap.chunks.iter().enumerate() {
        let Some((sx, sw, clipped_left, clipped_right)) = span_to_vis_x(ch.col_start, ch.col_end)
        else {
            continue;
        };
        let is_focused = snap.focus_zone == MatrixZone::HeaderRow0
            && focus_col >= ch.col_start
            && focus_col < ch.col_end;
        let rect = LogicalRect {
            x: sx,
            y: cur_y + 2.5,
            w: sw,
            h: header_row_h - 6.5,
        };
        if is_focused {
            active_pill_rect = Some((rect.x, rect.y, rect.w, rect.h));
        }
        let text = shape_single_line(
            font_system,
            &ch.current_text,
            header_fs,
            header_lh,
            Weight::MEDIUM,
            fonts.cjk_family(),
        );
        let text_x = rect.x + ((rect.w - text.width) * 0.5).max(MATRIX_CELL_PAD_X * 0.5);
        let text_y = rect.y + (rect.h - 2.0 - header_lh) * 0.5;
        let is_low_margin = !ch.pinned && ch.min_margin < low_margin_threshold;
        header_chunks.push(MatrixHeaderChunkLayout {
            chunk_idx,
            col_start: ch.col_start,
            col_end: ch.col_end,
            rect,
            text,
            text_x,
            text_y,
            pinned: ch.pinned,
            explicit_pin: ch.explicit_pin,
            is_low_margin,
            clipped_left,
            clipped_right,
        });
    }

    let (ghost_punct_x, ghost_punct_y) = if let Some(gp) = &ghost_punct_shaped {
        let gx = header_chunks
            .last()
            .map(|c| (c.text_x + c.text.width + 4.0).min(header_card_rect.x + header_card_rect.w - gp.width - 5.0))
            .unwrap_or(grid_x_offset + vis_grid_w + 2.0);
        (gx, cur_y + (header_row_h - ghost_lh) * 0.5)
    } else {
        (0.0, 0.0)
    };

    cur_y += header_row_h + MATRIX_ZONE_GAP;

    // 6. WordRows（跨列多字替换备选词区，无更多词时绘安静 `—` 空槽）
    let mut word_cells = Vec::new();
    let word_row_h = (word_lh + MATRIX_CELL_PAD_Y * 2.0).ceil();
    if word_row_count > 0 {
        for r in 0..word_row_count {
            for (chunk_idx, ch) in snap.chunks.iter().enumerate() {
                let Some((sx, sw, clipped_left, clipped_right)) =
                    span_to_vis_x(ch.col_start, ch.col_end)
                else {
                    continue;
                };
                let rect = LogicalRect {
                    x: sx,
                    y: cur_y,
                    w: sw,
                    h: word_row_h,
                };
                let alt_word = ch.alt_words.get(r).filter(|w| !w.is_empty());
                let is_focused = snap.focus_zone == MatrixZone::WordRows
                    && snap.focus_row_in_zone == r
                    && focus_col >= ch.col_start
                    && focus_col < ch.col_end;
                if is_focused {
                    active_pill_rect = Some((rect.x, rect.y, rect.w, rect.h));
                }

                let (text, text_x, text_y, empty_dash, empty_dash_x, empty_dash_y) =
                    if let Some(word) = alt_word {
                        let st = shape_single_line(
                            font_system,
                            word,
                            word_fs,
                            word_lh,
                            if is_focused {
                                Weight::MEDIUM
                            } else {
                                Weight::NORMAL
                            },
                            fonts.cjk_family(),
                        );
                        let tx = rect.x + ((rect.w - st.width) * 0.5).max(MATRIX_CELL_PAD_X * 0.5);
                        let ty = rect.y + (rect.h - word_lh) * 0.5;
                        (Some(st), tx, ty, None, 0.0, 0.0)
                    } else {
                        let dash = shape_single_line(
                            font_system,
                            "—",
                            word_fs,
                            word_lh,
                            Weight::NORMAL,
                            fonts.cjk_family(),
                        );
                        let dx = rect.x + (rect.w - dash.width) * 0.5;
                        let dy = rect.y + (rect.h - word_lh) * 0.5;
                        (None, 0.0, 0.0, Some(dash), dx, dy)
                    };

                word_cells.push(MatrixWordCellLayout {
                    chunk_idx,
                    col_start: ch.col_start,
                    col_end: ch.col_end,
                    row_in_zone: r,
                    rect,
                    text,
                    text_x,
                    text_y,
                    empty_dash,
                    empty_dash_x,
                    empty_dash_y,
                    is_focused,
                    clipped_left,
                    clipped_right,
                });
            }
            cur_y += word_row_h + MATRIX_ROW_GAP;
        }
        cur_y -= MATRIX_ROW_GAP;
        cur_y += MATRIX_ZONE_GAP;
    }

    // 7. 分隔线 + CharRows 微沉凹槽（sunken well）
    let zone_divider_y = Some(cur_y - MATRIX_ZONE_GAP * 0.5);

    let has_any_scroll_up = (vis_col_start..vis_col_end).any(|ci| {
        col_by_idx[ci].is_some_and(|c| c.scroll_offset > 0)
    });
    let has_any_scroll_down = (vis_col_start..vis_col_end).any(|ci| {
        col_by_idx[ci].is_some_and(|c| {
            let scroll = c.scroll_offset.min(c.alt_chars.len());
            scroll.saturating_add(visible_char_rows) < c.alt_chars.len()
        })
    });
    let top_cue_band = if has_any_scroll_up {
        MATRIX_SCROLL_CUE_H
    } else {
        0.0
    };
    let bot_cue_band = if has_any_scroll_down {
        MATRIX_SCROLL_CUE_H
    } else {
        0.0
    };

    let char_row_h = (char_lh + MATRIX_CHAR_CELL_PAD_Y * 2.0).ceil();
    let well_y = cur_y;
    let cells_top_y = well_y + MATRIX_WELL_PAD_Y + top_cue_band;
    let cells_total_h =
        char_row_h * visible_char_rows as f32 + (visible_char_rows.saturating_sub(1) as f32) * MATRIX_ROW_GAP;
    let well_h = MATRIX_WELL_PAD_Y * 2.0 + top_cue_band + cells_total_h + bot_cue_band;

    let char_well_rect = LogicalRect {
        x: grid_x_offset - MATRIX_WELL_PAD_X,
        y: well_y,
        w: unified_card_w,
        h: well_h,
    };

    let mut char_cols = Vec::with_capacity(vis_col_end - vis_col_start);
    for (local, col_idx) in (vis_col_start..vis_col_end).enumerate() {
        let col_x = vis_col_x[local];
        let col_w = col_widths[col_idx];
        let col_in = col_by_idx[col_idx];
        let alt_len = col_in.map(|c| c.alt_chars.len()).unwrap_or(0);
        let scroll_offset = col_in
            .map(|c| c.scroll_offset.min(c.alt_chars.len()))
            .unwrap_or(0);
        let can_scroll_up = scroll_offset > 0;
        let can_scroll_down = scroll_offset.saturating_add(visible_char_rows) < alt_len;

        let scroll_up_rect = if can_scroll_up {
            Some(LogicalRect {
                x: col_x,
                y: well_y + 1.0,
                w: col_w,
                h: MATRIX_SCROLL_CUE_H + 1.0,
            })
        } else {
            None
        };
        let scroll_down_rect = if can_scroll_down {
            Some(LogicalRect {
                x: col_x,
                y: cells_top_y + cells_total_h,
                w: col_w,
                h: MATRIX_SCROLL_CUE_H + 1.0,
            })
        } else {
            None
        };

        let mut cells = Vec::with_capacity(visible_char_rows);
        for r in 0..visible_char_rows {
            let cy = cells_top_y + r as f32 * (char_row_h + MATRIX_ROW_GAP);
            let rect = LogicalRect {
                x: col_x,
                y: cy,
                w: col_w,
                h: char_row_h,
            };
            let is_focused = snap.focus_zone == MatrixZone::CharRows
                && focus_col == col_idx
                && snap.focus_row_in_zone == r;
            if is_focused {
                active_pill_rect = Some((rect.x, rect.y, rect.w, rect.h));
            }
            let ch_str = col_in
                .and_then(|c| c.alt_chars.get(scroll_offset.saturating_add(r)))
                .filter(|s| !s.is_empty());
            let (text, text_x, text_y) = if let Some(s) = ch_str {
                let st = shape_single_line(
                    font_system,
                    s,
                    char_fs,
                    char_lh,
                    if is_focused {
                        Weight::MEDIUM
                    } else {
                        Weight::NORMAL
                    },
                    fonts.cjk_family(),
                );
                let tx = rect.x + (rect.w - st.width) * 0.5;
                let ty = rect.y + (rect.h - char_lh) * 0.5;
                (Some(st), tx, ty)
            } else {
                (None, 0.0, 0.0)
            };

            cells.push(MatrixCharCellLayout {
                col_idx,
                row_in_zone: r,
                rect,
                text,
                text_x,
                text_y,
                is_focused,
            });
        }

        char_cols.push(MatrixCharColLayout {
            col_idx,
            x: col_x,
            w: col_w,
            can_scroll_up,
            can_scroll_down,
            scroll_up_rect,
            scroll_down_rect,
            cells,
        });
    }

    cur_y = well_y + well_h;
    let grid_bottom_y = cur_y;

    let left_rail_rect = if has_left_overflow {
        Some(LogicalRect {
            x: PANEL_PAD_X,
            y: grid_top_y,
            w: MATRIX_OVERFLOW_RAIL_W - 2.0,
            h: (grid_bottom_y - grid_top_y).max(24.0),
        })
    } else {
        None
    };
    let right_rail_rect = if has_right_overflow {
        Some(LogicalRect {
            x: grid_x_offset + vis_grid_w + MATRIX_WELL_PAD_X + 2.0,
            y: grid_top_y,
            w: MATRIX_OVERFLOW_RAIL_W - 2.0,
            h: (grid_bottom_y - grid_top_y).max(24.0),
        })
    } else {
        None
    };

    let panel_w = (max_content_w + PANEL_PAD_X * 2.0).max(96.0).ceil();
    let panel_h = (cur_y + PANEL_PAD_Y).max(64.0).ceil();
    let total_w = (panel_w + SHADOW_LEFT + SHADOW_RIGHT).ceil();
    let total_h = (panel_h + SHADOW_TOP + SHADOW_BOTTOM).ceil();

    MatrixLayout {
        panel_w,
        panel_h,
        total_w,
        total_h,
        preedit_row,
        col_widths,
        vis_col_start,
        vis_col_end,
        vis_col_x,
        has_left_overflow,
        has_right_overflow,
        left_rail_rect,
        right_rail_rect,
        header_card_rect,
        header_chunks,
        ghost_punct: ghost_punct_shaped,
        ghost_punct_x,
        ghost_punct_y,
        word_row_count,
        word_cells,
        zone_divider_y,
        char_well_rect,
        char_cols,
        visible_char_rows,
        active_pill_rect,
        focus_zone: snap.focus_zone,
        focus_col_idx: focus_col,
        focus_row_in_zone: snap.focus_row_in_zone,
    }
}
