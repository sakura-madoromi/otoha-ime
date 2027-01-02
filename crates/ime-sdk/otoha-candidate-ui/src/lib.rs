//! Otoha 纯 Rust Fluent 2 候选框动效、排版与光栅化引擎（C99 FFI + Rust API）。

pub mod layout;
pub mod matrix_layout;
pub mod matrix_paint;
pub mod motion;
pub mod paint;
pub mod tokens;

use std::slice;

use cosmic_text::{FontSystem, SwashCache, fontdb};
use tiny_skia::{Mask, Pixmap};

use crate::layout::{
    CandidateInput, LogicalRect, PanelLayout, PanelSnapshot, RenderConfig, ResolvedFonts,
    build_layout,
};
use crate::matrix_layout::{
    MatrixCharColInput, MatrixChunkInput, MatrixHit, MatrixLayout, MatrixSnapshot, MatrixZone,
    build_matrix_layout,
};
use crate::matrix_paint::render_matrix_pixmap;
use crate::motion::{ExitReason, MotionState, VisibilityPhase};
pub use crate::motion::MotionTier;
use crate::paint::{copy_rgba_to_bgra, render_frame_pixmap};
use crate::tokens::{
    DEFAULT_MAX_LOGICAL_W, SHADOW_BOTTOM, SHADOW_LEFT, SHADOW_RIGHT, SHADOW_TOP, ThemeMode,
};

/// C99 ABI 结构体定义（与 `include/otoha_ui_renderer.h` 逐字段对齐）。
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct OtohaUiConfig {
    pub theme: u8,
    pub reduced_motion: u8,
    pub font_size_px: f32,
    pub scale_factor: f32,
    pub max_logical_w: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct OtohaUiCandidateInput {
    pub label_ptr: *const u8,
    pub label_len: usize,
    pub text_ptr: *const u8,
    pub text_len: usize,
    pub comment_ptr: *const u8,
    pub comment_len: usize,
    pub underline_start: usize,
    pub underline_end: usize,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct OtohaUiSnapshotInput {
    pub preedit_ptr: *const u8,
    pub preedit_len: usize,
    pub preedit_cursor: i32,
    pub aux_up_ptr: *const u8,
    pub aux_up_len: usize,
    pub aux_down_ptr: *const u8,
    pub aux_down_len: usize,
    pub candidates: *const OtohaUiCandidateInput,
    pub candidate_count: usize,
    pub cursor_index: i32,
    pub page_index: i32,
    pub has_prev_page: u8,
    pub has_next_page: u8,
    pub visible: u8,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct OtohaUiFrameMetrics {
    pub logical_w: u32,
    pub logical_h: u32,
    pub buffer_w: u32,
    pub buffer_h: u32,
    pub anchor_offset_x: i32,
    pub anchor_offset_y: i32,
    pub visible: u8,
    pub needs_next_frame: u8,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct OtohaUiUtf8Slice {
    pub ptr: *const u8,
    pub len: usize,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct OtohaUiMatrixChunk {
    pub col_start: u32,
    pub col_end: u32,
    pub current_text_ptr: *const u8,
    pub current_text_len: usize,
    pub min_margin: f32,
    pub pinned: u8,
    pub explicit_pin: u8,
    pub alt_words: *const OtohaUiUtf8Slice,
    pub alt_word_count: usize,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct OtohaUiMatrixCharCol {
    pub col_idx: u32,
    pub current_char_ptr: *const u8,
    pub current_char_len: usize,
    pub margin: f32,
    pub pinned: u8,
    pub scroll_offset: u32,
    pub alt_chars: *const OtohaUiUtf8Slice,
    pub alt_char_count: usize,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct OtohaUiMatrixState {
    pub preedit_ptr: *const u8,
    pub preedit_len: usize,
    pub preedit_cursor: i32,
    pub aux_up_ptr: *const u8,
    pub aux_up_len: usize,
    pub ghost_punct_ptr: *const u8,
    pub ghost_punct_len: usize,
    pub chunks: *const OtohaUiMatrixChunk,
    pub chunk_count: usize,
    pub char_cols: *const OtohaUiMatrixCharCol,
    pub char_col_count: usize,
    pub word_row_count: u32,
    pub visible_char_rows: u32,
    pub focus_zone: u8,
    pub focus_col_idx: u32,
    pub focus_row_in_zone: u32,
    pub low_margin_threshold: f32,
    pub visible: u8,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct OtohaUiMatrixHit {
    pub kind: u8,
    pub chunk_idx: u32,
    pub col_idx: u32,
    pub row_in_zone: u32,
}

pub const OTOHA_UI_MATRIX_HIT_NONE: u8 = 0;
pub const OTOHA_UI_MATRIX_HIT_HEADER_ROW0: u8 = 1;
pub const OTOHA_UI_MATRIX_HIT_WORD_CELL: u8 = 2;
pub const OTOHA_UI_MATRIX_HIT_CHAR_CELL: u8 = 3;
pub const OTOHA_UI_MATRIX_HIT_COL_SCROLL_UP: u8 = 4;
pub const OTOHA_UI_MATRIX_HIT_COL_SCROLL_DOWN: u8 = 5;
pub const OTOHA_UI_MATRIX_HIT_VIEWPORT_PREV: u8 = 6;
pub const OTOHA_UI_MATRIX_HIT_VIEWPORT_NEXT: u8 = 7;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveMode {
    SingleLine,
    Matrix,
}

impl From<MatrixHit> for OtohaUiMatrixHit {
    fn from(hit: MatrixHit) -> Self {
        match hit {
            MatrixHit::None => Self {
                kind: OTOHA_UI_MATRIX_HIT_NONE,
                ..Self::default()
            },
            MatrixHit::HeaderRow0 { chunk_idx, col_idx } => Self {
                kind: OTOHA_UI_MATRIX_HIT_HEADER_ROW0,
                chunk_idx: chunk_idx as u32,
                col_idx: col_idx as u32,
                row_in_zone: 0,
            },
            MatrixHit::WordCell {
                chunk_idx,
                col_idx,
                row_in_zone,
            } => Self {
                kind: OTOHA_UI_MATRIX_HIT_WORD_CELL,
                chunk_idx: chunk_idx as u32,
                col_idx: col_idx as u32,
                row_in_zone: row_in_zone as u32,
            },
            MatrixHit::CharCell {
                col_idx,
                row_in_zone,
            } => Self {
                kind: OTOHA_UI_MATRIX_HIT_CHAR_CELL,
                chunk_idx: 0,
                col_idx: col_idx as u32,
                row_in_zone: row_in_zone as u32,
            },
            MatrixHit::ColScrollUp { col_idx } => Self {
                kind: OTOHA_UI_MATRIX_HIT_COL_SCROLL_UP,
                chunk_idx: 0,
                col_idx: col_idx as u32,
                row_in_zone: 0,
            },
            MatrixHit::ColScrollDown { col_idx } => Self {
                kind: OTOHA_UI_MATRIX_HIT_COL_SCROLL_DOWN,
                chunk_idx: 0,
                col_idx: col_idx as u32,
                row_in_zone: 0,
            },
            MatrixHit::ViewportPrev => Self {
                kind: OTOHA_UI_MATRIX_HIT_VIEWPORT_PREV,
                ..Self::default()
            },
            MatrixHit::ViewportNext => Self {
                kind: OTOHA_UI_MATRIX_HIT_VIEWPORT_NEXT,
                ..Self::default()
            },
        }
    }
}

impl OtohaUiMatrixHit {
    fn to_internal(self) -> MatrixHit {
        match self.kind {
            OTOHA_UI_MATRIX_HIT_HEADER_ROW0 => MatrixHit::HeaderRow0 {
                chunk_idx: self.chunk_idx as usize,
                col_idx: self.col_idx as usize,
            },
            OTOHA_UI_MATRIX_HIT_WORD_CELL => MatrixHit::WordCell {
                chunk_idx: self.chunk_idx as usize,
                col_idx: self.col_idx as usize,
                row_in_zone: self.row_in_zone as usize,
            },
            OTOHA_UI_MATRIX_HIT_CHAR_CELL => MatrixHit::CharCell {
                col_idx: self.col_idx as usize,
                row_in_zone: self.row_in_zone as usize,
            },
            OTOHA_UI_MATRIX_HIT_COL_SCROLL_UP => MatrixHit::ColScrollUp {
                col_idx: self.col_idx as usize,
            },
            OTOHA_UI_MATRIX_HIT_COL_SCROLL_DOWN => MatrixHit::ColScrollDown {
                col_idx: self.col_idx as usize,
            },
            OTOHA_UI_MATRIX_HIT_VIEWPORT_PREV => MatrixHit::ViewportPrev,
            OTOHA_UI_MATRIX_HIT_VIEWPORT_NEXT => MatrixHit::ViewportNext,
            _ => MatrixHit::None,
        }
    }
}

pub struct OtohaUiRenderer {
    font_system: FontSystem,
    fonts: ResolvedFonts,
    swash_cache: SwashCache,
    config: RenderConfig,
    motion_tier: MotionTier,
    mode: ActiveMode,
    snapshot: PanelSnapshot,
    layout: PanelLayout,
    matrix_snapshot: MatrixSnapshot,
    matrix_layout: MatrixLayout,
    motion: MotionState,
    pixmap: Option<Pixmap>,
    scratch_layer: Option<Pixmap>,
    scratch_mask: Option<Mask>,
    last_now_ms: u64,
    next_exit_reason: ExitReason,
    layout_dirty: bool,
    wrap_candidates: bool,
    hovered_hit: i32,
    matrix_hovered_hit: MatrixHit,
    pending_ghost_punct: Option<String>,
}

impl OtohaUiRenderer {
    pub fn new() -> Self {
        let mut db = fontdb::Database::new();
        db.load_system_fonts();
        Self::from_database(db)
    }

    /// 优先读取宿主指定的字体，未找到简体中文字体时回退到系统查找。
    pub fn with_font_files(files: impl IntoIterator<Item = std::path::PathBuf>) -> Self {
        let mut db = fontdb::Database::new();
        for path in files {
            let _ = db.load_font_file(path);
        }
        let renderer = Self::from_database(db);
        if renderer.resolved_fonts().cjk_sc.is_some() {
            renderer
        } else {
            Self::new()
        }
    }

    fn from_database(db: fontdb::Database) -> Self {
        let mut font_system = FontSystem::new_with_locale_and_db("zh-CN".to_string(), db);
        let fonts = ResolvedFonts::detect_and_lock(&mut font_system);
        Self {
            font_system,
            fonts,
            swash_cache: SwashCache::new(),
            config: RenderConfig::default(),
            motion_tier: MotionTier::Full,
            mode: ActiveMode::SingleLine,
            snapshot: PanelSnapshot::default(),
            layout: PanelLayout::empty(),
            matrix_snapshot: MatrixSnapshot::default(),
            matrix_layout: MatrixLayout::empty(),
            motion: MotionState::default(),
            pixmap: None,
            scratch_layer: None,
            scratch_mask: None,
            last_now_ms: 0,
            next_exit_reason: ExitReason::Cancel,
            layout_dirty: false,
            wrap_candidates: false,
            hovered_hit: -1,
            matrix_hovered_hit: MatrixHit::None,
            pending_ghost_punct: None,
        }
    }

    pub fn resolved_fonts(&self) -> &ResolvedFonts {
        &self.fonts
    }

    /// 允许横排候选按可用宽度换行，预编辑和候选共用同一宽度上限。
    pub fn set_wrap_candidates(&mut self, wrap: bool) {
        if self.wrap_candidates != wrap {
            self.wrap_candidates = wrap;
            self.layout_dirty = true;
        }
    }

    /// TODO(auto-punct-v1): 预留单行候选框句末幽灵标点覆盖（作用于候选 #0）。
    pub fn set_ghost_punct(&mut self, punct: Option<String>) {
        let normalized = punct.filter(|s| !s.is_empty());
        if self.pending_ghost_punct != normalized {
            self.pending_ghost_punct = normalized;
            if self.mode == ActiveMode::SingleLine && self.snapshot.visible {
                self.layout_dirty = true;
            }
        }
    }

    /// 计算当前生效的动效档位；当 `config.reduced_motion` 启用时始终优先降级为 `Reduced`。
    pub fn effective_motion_tier(&self) -> MotionTier {
        if self.config.reduced_motion {
            MotionTier::Reduced
        } else {
            self.motion_tier
        }
    }

    fn cleanup_for_reduced_motion(&mut self) {
        self.hovered_hit = -1;
        self.matrix_hovered_hit = MatrixHit::None;
        self.motion.hover.clear();
        if self.motion.phase == VisibilityPhase::Exiting {
            self.motion.hide_immediate();
            self.layout = PanelLayout::empty();
            self.matrix_layout = MatrixLayout::empty();
            self.mode = ActiveMode::SingleLine;
        } else if self.snapshot.visible || self.matrix_snapshot.visible {
            self.layout_dirty = true;
        }
    }

    /// 设置动效性能感知档位；仅在生效档位实际切入 `Reduced` 时清理悬停与退场状态。
    pub fn set_motion_tier(&mut self, tier: MotionTier) {
        if self.motion_tier == tier {
            return;
        }
        let prev_effective = self.effective_motion_tier();
        self.motion_tier = tier;
        if prev_effective != MotionTier::Reduced
            && self.effective_motion_tier() == MotionTier::Reduced
        {
            self.cleanup_for_reduced_motion();
        }
    }

    pub fn set_config(&mut self, cfg: RenderConfig) {
        let prev_effective = self.effective_motion_tier();
        let changed = self.config.theme != cfg.theme
            || self.config.reduced_motion != cfg.reduced_motion
            || (self.config.font_size_px - cfg.font_size_px).abs() > 0.05
            || (self.config.scale_factor - cfg.scale_factor).abs() > 0.005
            || (self.config.max_logical_w - cfg.max_logical_w).abs() > 1.0;
        self.config = cfg;
        if prev_effective != MotionTier::Reduced
            && self.effective_motion_tier() == MotionTier::Reduced
        {
            self.cleanup_for_reduced_motion();
        }
        if changed && (self.snapshot.visible || self.matrix_snapshot.visible) {
            self.layout_dirty = true;
        }
    }

    fn single_hover_rect(&self, hit_index: i32) -> Option<LogicalRect> {
        if hit_index >= 0 {
            if self.layout.cursor_index == Some(hit_index as usize) {
                return None;
            }
            self.layout.candidates.get(hit_index as usize).map(|c| c.rect)
        } else if hit_index == -2 && self.layout.has_prev_page {
            self.layout.prev_btn
        } else if hit_index == -3 && self.layout.has_next_page {
            self.layout.next_btn
        } else {
            None
        }
    }

    fn matrix_hover_rect(&self, hit: MatrixHit) -> Option<LogicalRect> {
        match hit {
            MatrixHit::HeaderRow0 { chunk_idx, .. } => self
                .matrix_layout
                .header_chunks
                .iter()
                .find(|c| c.chunk_idx == chunk_idx)
                .map(|c| c.rect),
            MatrixHit::WordCell {
                chunk_idx,
                row_in_zone,
                ..
            } => self
                .matrix_layout
                .word_cells
                .iter()
                .find(|c| {
                    c.chunk_idx == chunk_idx && c.row_in_zone == row_in_zone && c.text.is_some()
                })
                .map(|c| c.rect),
            MatrixHit::CharCell {
                col_idx,
                row_in_zone,
            } => self
                .matrix_layout
                .char_cols
                .iter()
                .find(|c| c.col_idx == col_idx)
                .and_then(|c| c.cells.get(row_in_zone))
                .filter(|c| c.text.is_some())
                .map(|c| c.rect),
            MatrixHit::ColScrollUp { col_idx } => self
                .matrix_layout
                .char_cols
                .iter()
                .find(|c| c.col_idx == col_idx)
                .and_then(|c| c.scroll_up_rect),
            MatrixHit::ColScrollDown { col_idx } => self
                .matrix_layout
                .char_cols
                .iter()
                .find(|c| c.col_idx == col_idx)
                .and_then(|c| c.scroll_down_rect),
            MatrixHit::ViewportPrev => self.matrix_layout.left_rail_rect,
            MatrixHit::ViewportNext => self.matrix_layout.right_rail_rect,
            MatrixHit::None => None,
        }
    }

    /// 设定下一次退场语义（单次生效，触发隐藏或切回可见态后自动恢复默认 Cancel）。
    pub fn set_next_exit_reason(&mut self, reason: ExitReason) {
        self.next_exit_reason = reason;
    }

    /// 更新当前指针悬停目标（取值同 `hit_test`），带单调毫秒时间戳以驱动 85ms 交叉淡入淡出。
    pub fn set_hover_at(&mut self, hit_index: i32, now_ms: u64) -> bool {
        self.last_now_ms = self.last_now_ms.max(now_ms);
        let normalized = if !self.motion.is_interactive() {
            -1
        } else if hit_index >= 0 {
            if (hit_index as usize) < self.layout.candidates.len() {
                hit_index
            } else {
                -1
            }
        } else if (hit_index == -2 && self.layout.has_prev_page)
            || (hit_index == -3 && self.layout.has_next_page)
        {
            hit_index
        } else {
            -1
        };
        if self.hovered_hit == normalized {
            return false;
        }
        self.hovered_hit = normalized;
        let rect = self.single_hover_rect(normalized);
        let tier = self.effective_motion_tier();
        self.motion.hover.set_target(rect, now_ms, tier);
        true
    }

    /// 更新当前指针悬停目标（向后兼容接口，复用最近已知时间戳）。
    pub fn set_hover(&mut self, hit_index: i32) -> bool {
        self.set_hover_at(hit_index, self.last_now_ms)
    }

    /// 立即重置隐藏（跳过退场淡出，用于 suspend 切换回 classicui 或 Wayland 上屏防位移）。
    pub fn reset_immediate(&mut self) {
        self.mode = ActiveMode::SingleLine;
        self.snapshot = PanelSnapshot::default();
        self.layout = PanelLayout::empty();
        self.matrix_snapshot = MatrixSnapshot::default();
        self.matrix_layout = MatrixLayout::empty();
        self.motion.hide_immediate();
        self.next_exit_reason = ExitReason::Cancel;
        self.layout_dirty = false;
        self.hovered_hit = -1;
        self.matrix_hovered_hit = MatrixHit::None;
        self.pending_ghost_punct = None;
    }

    pub fn update_snapshot(&mut self, mut snap: PanelSnapshot, now_ms: u64) {
        self.last_now_ms = self.last_now_ms.max(now_ms);
        if let Some(gp) = &self.pending_ghost_punct
            && let Some(first) = snap.candidates.first_mut()
            && first.ghost_punct.is_none()
        {
            first.ghost_punct = Some(gp.clone());
        }

        let has_content = snap.visible
            && (!snap.candidates.is_empty()
                || !snap.preedit.is_empty()
                || !snap.aux_up.is_empty()
                || !snap.aux_down.is_empty());

        if !has_content {
            let reason = std::mem::take(&mut self.next_exit_reason);
            self.snapshot = PanelSnapshot::default();
            self.layout_dirty = false;
            self.hovered_hit = -1;
            self.matrix_hovered_hit = MatrixHit::None;
            let tier = self.effective_motion_tier();
            if self.mode == ActiveMode::Matrix {
                if tier != MotionTier::Full
                    || self.matrix_layout.panel_w <= 0.0
                    || self.matrix_layout.panel_h <= 0.0
                {
                    self.matrix_snapshot = MatrixSnapshot::default();
                    self.matrix_layout = MatrixLayout::empty();
                    self.mode = ActiveMode::SingleLine;
                    self.motion.hide_immediate();
                } else {
                    self.matrix_snapshot = MatrixSnapshot::default();
                    self.motion.begin_matrix_exit(now_ms, tier, reason);
                }
                return;
            }
            if tier != MotionTier::Full || self.layout.panel_w <= 0.0 || self.layout.panel_h <= 0.0 {
                self.layout = PanelLayout::empty();
                self.motion.hide_immediate();
            } else {
                // 保留上一帧 layout 进行极短语义化淡出，随时可被新按键打断
                self.motion.begin_exit(now_ms, tier, reason);
            }
            return;
        }

        self.next_exit_reason = ExitReason::Cancel;
        self.mode = ActiveMode::SingleLine;
        self.matrix_snapshot = MatrixSnapshot::default();
        self.matrix_hovered_hit = MatrixHit::None;
        self.snapshot = snap;
        self.rebuild_layout(now_ms);
    }

    pub fn update_matrix(&mut self, snap: MatrixSnapshot, now_ms: u64) {
        self.last_now_ms = self.last_now_ms.max(now_ms);
        let has_content = snap.visible && (!snap.chunks.is_empty() || !snap.char_cols.is_empty());
        if !has_content {
            let reason = std::mem::take(&mut self.next_exit_reason);
            let tier = self.effective_motion_tier();
            self.matrix_snapshot = MatrixSnapshot::default();
            self.layout_dirty = false;
            self.matrix_hovered_hit = MatrixHit::None;
            if tier != MotionTier::Full
                || self.matrix_layout.panel_w <= 0.0
                || self.matrix_layout.panel_h <= 0.0
            {
                self.matrix_layout = MatrixLayout::empty();
                self.motion.hide_immediate();
            } else {
                self.motion.begin_matrix_exit(now_ms, tier, reason);
            }
            return;
        }

        self.next_exit_reason = ExitReason::Cancel;
        self.mode = ActiveMode::Matrix;
        self.hovered_hit = -1;
        self.matrix_snapshot = snap;
        self.rebuild_matrix_layout(now_ms);
    }

    pub fn matrix_set_hover_at(&mut self, hit: MatrixHit, now_ms: u64) -> bool {
        self.last_now_ms = self.last_now_ms.max(now_ms);
        let normalized = if !self.motion.is_interactive() || self.mode != ActiveMode::Matrix {
            MatrixHit::None
        } else {
            hit
        };
        if self.matrix_hovered_hit == normalized {
            return false;
        }
        self.matrix_hovered_hit = normalized;
        let rect = self.matrix_hover_rect(normalized);
        let tier = self.effective_motion_tier();
        self.motion.hover.set_target(rect, now_ms, tier);
        true
    }

    pub fn matrix_set_hover(&mut self, hit: MatrixHit) -> bool {
        self.matrix_set_hover_at(hit, self.last_now_ms)
    }

    fn rebuild_layout(&mut self, now_ms: u64) {
        if let Some(gp) = &self.pending_ghost_punct
            && let Some(first) = self.snapshot.candidates.first_mut()
            && first.ghost_punct.is_none()
        {
            first.ghost_punct = Some(gp.clone());
        }
        self.layout = if self.wrap_candidates {
            layout::build_layout_inner(&mut self.font_system, &self.fonts, &self.snapshot, &self.config, true)
        } else {
            build_layout(&mut self.font_system, &self.fonts, &self.snapshot, &self.config)
        };
        let top1 = self.snapshot.candidates.first().map(|c| c.text.as_str());
        let target_caret_x = self.layout.preedit_row.as_ref().and_then(|p| p.caret_x);
        let target_preedit_scroll_x = self
            .layout
            .preedit_row
            .as_ref()
            .map_or(0.0, |p| p.preedit_scroll_x);
        // 布局重建后校验当前悬停下标仍有效，避免候选数缩小后悬停错位
        if (self.hovered_hit >= 0 && (self.hovered_hit as usize) >= self.layout.candidates.len())
            || (self.hovered_hit == -2 && !self.layout.has_prev_page)
            || (self.hovered_hit == -3 && !self.layout.has_next_page)
        {
            self.hovered_hit = -1;
        }
        let tier = self.effective_motion_tier();
        self.motion.on_layout_updated(
            self.layout.panel_w,
            self.layout.panel_h,
            self.layout.active_pill_rect(),
            target_caret_x,
            target_preedit_scroll_x,
            self.layout.cursor_index,
            self.snapshot.page_index,
            &self.snapshot.preedit,
            top1,
            now_ms,
            tier,
        );
        self.motion
            .hover
            .sync_active_rect(self.single_hover_rect(self.hovered_hit));
        self.layout_dirty = false;
    }

    fn rebuild_matrix_layout(&mut self, now_ms: u64) {
        self.matrix_layout = build_matrix_layout(
            &mut self.font_system,
            &self.fonts,
            &self.matrix_snapshot,
            &self.config,
        );
        let target_caret_x = self
            .matrix_layout
            .preedit_row
            .as_ref()
            .and_then(|p| p.caret_x);
        let target_preedit_scroll_x = self
            .matrix_layout
            .preedit_row
            .as_ref()
            .map_or(0.0, |p| p.preedit_scroll_x);
        let col_scrolls: Vec<(usize, usize)> = self
            .matrix_snapshot
            .char_cols
            .iter()
            .map(|c| (c.col_idx, c.scroll_offset))
            .collect();
        let tier = self.effective_motion_tier();
        self.motion.on_matrix_updated(
            self.matrix_layout.panel_w,
            self.matrix_layout.panel_h,
            self.matrix_layout.active_pill_rect,
            target_caret_x,
            target_preedit_scroll_x,
            self.matrix_layout.vis_col_start,
            &col_scrolls,
            now_ms,
            tier,
        );
        self.motion
            .hover
            .sync_active_rect(self.matrix_hover_rect(self.matrix_hovered_hit));
        self.layout_dirty = false;
    }

    pub fn measure(&mut self, now_ms: u64) -> OtohaUiFrameMetrics {
        if self.mode == ActiveMode::Matrix {
            return self.measure_matrix(now_ms);
        }
        if self.layout_dirty && self.snapshot.visible {
            self.rebuild_layout(now_ms);
        }
        self.motion.sync_phase(now_ms);
        if !self.motion.is_drawable(now_ms) || self.layout.panel_w <= 0.0 || self.layout.panel_h <= 0.0 {
            if !self.motion.is_drawable(now_ms) && !self.snapshot.visible {
                self.layout = PanelLayout::empty();
            }
            return OtohaUiFrameMetrics::default();
        }
        let cur_w = self.motion.panel_w.value(now_ms).max(self.layout.panel_w);
        let cur_h = self.motion.panel_h.value(now_ms).max(self.layout.panel_h);
        let logical_w = (cur_w + SHADOW_LEFT + SHADOW_RIGHT).ceil().max(1.0) as u32;
        let logical_h = (cur_h + SHADOW_TOP + SHADOW_BOTTOM + 8.0).ceil().max(1.0) as u32;
        let scale = self.config.scale_factor.clamp(0.75, 4.0);
        let buffer_w = ((logical_w as f32) * scale).ceil().max(1.0) as u32;
        let buffer_h = ((logical_h as f32) * scale).ceil().max(1.0) as u32;

        OtohaUiFrameMetrics {
            logical_w,
            logical_h,
            buffer_w,
            buffer_h,
            anchor_offset_x: SHADOW_LEFT.round() as i32,
            anchor_offset_y: SHADOW_TOP.round() as i32,
            visible: 1,
            needs_next_frame: u8::from(self.motion.needs_next_frame(now_ms)),
        }
    }

    pub fn measure_matrix(&mut self, now_ms: u64) -> OtohaUiFrameMetrics {
        if self.layout_dirty && self.matrix_snapshot.visible {
            self.rebuild_matrix_layout(now_ms);
        }
        self.motion.sync_phase(now_ms);
        if !self.motion.is_drawable(now_ms)
            || self.matrix_layout.panel_w <= 0.0
            || self.matrix_layout.panel_h <= 0.0
        {
            if !self.motion.is_drawable(now_ms) && !self.matrix_snapshot.visible {
                self.matrix_layout = MatrixLayout::empty();
            }
            return OtohaUiFrameMetrics::default();
        }
        let (anim_w, anim_h) = self.motion.matrix_panel_size(now_ms);
        let cur_w = anim_w.max(self.matrix_layout.panel_w);
        let cur_h = anim_h.max(self.matrix_layout.panel_h);
        let logical_w = (cur_w + SHADOW_LEFT + SHADOW_RIGHT).ceil().max(1.0) as u32;
        let logical_h = (cur_h + SHADOW_TOP + SHADOW_BOTTOM + 8.0).ceil().max(1.0) as u32;
        let scale = self.config.scale_factor.clamp(0.75, 4.0);
        let buffer_w = ((logical_w as f32) * scale).ceil().max(1.0) as u32;
        let buffer_h = ((logical_h as f32) * scale).ceil().max(1.0) as u32;

        OtohaUiFrameMetrics {
            logical_w,
            logical_h,
            buffer_w,
            buffer_h,
            anchor_offset_x: SHADOW_LEFT.round() as i32,
            anchor_offset_y: SHADOW_TOP.round() as i32,
            visible: 1,
            needs_next_frame: u8::from(self.motion.needs_next_frame(now_ms)),
        }
    }

    pub fn render_rgba(&mut self, now_ms: u64) -> Option<&Pixmap> {
        let m = self.measure(now_ms);
        if m.visible == 0 || m.buffer_w == 0 || m.buffer_h == 0 {
            return None;
        }
        let need_alloc = self
            .pixmap
            .as_ref()
            .is_none_or(|p| p.width() != m.buffer_w || p.height() != m.buffer_h);
        if need_alloc {
            self.pixmap = Pixmap::new(m.buffer_w, m.buffer_h);
        }
        let pix = self.pixmap.as_mut()?;
        match self.mode {
            ActiveMode::SingleLine => render_frame_pixmap(
                pix,
                &mut self.font_system,
                &mut self.swash_cache,
                &self.layout,
                &self.motion,
                &self.config,
                self.hovered_hit,
                now_ms,
            ),
            ActiveMode::Matrix => render_matrix_pixmap(
                pix,
                &mut self.scratch_layer,
                &mut self.scratch_mask,
                &mut self.font_system,
                &mut self.swash_cache,
                &self.matrix_layout,
                &self.motion,
                &self.config,
                self.matrix_hovered_hit,
                now_ms,
            ),
        }
        self.pixmap.as_ref()
    }

    pub fn render_bgra(
        &mut self,
        now_ms: u64,
        dst: &mut [u8],
        width: u32,
        height: u32,
        stride_bytes: u32,
    ) -> bool {
        if self.mode == ActiveMode::Matrix {
            return self.render_matrix_bgra(now_ms, dst, width, height, stride_bytes);
        }
        if self.layout_dirty && self.snapshot.visible {
            self.rebuild_layout(now_ms);
        }
        self.motion.sync_phase(now_ms);
        if !self.motion.is_drawable(now_ms) || width == 0 || height == 0 {
            dst.fill(0);
            return false;
        }
        let need_alloc = self
            .pixmap
            .as_ref()
            .is_none_or(|p| p.width() != width || p.height() != height);
        if need_alloc {
            self.pixmap = Pixmap::new(width, height);
        }
        if let Some(pix) = self.pixmap.as_mut() {
            render_frame_pixmap(
                pix,
                &mut self.font_system,
                &mut self.swash_cache,
                &self.layout,
                &self.motion,
                &self.config,
                self.hovered_hit,
                now_ms,
            );
            copy_rgba_to_bgra(pix, dst, width, height, stride_bytes);
        }
        self.motion.needs_next_frame(now_ms)
    }

    pub fn render_matrix_bgra(
        &mut self,
        now_ms: u64,
        dst: &mut [u8],
        width: u32,
        height: u32,
        stride_bytes: u32,
    ) -> bool {
        if self.layout_dirty && self.matrix_snapshot.visible {
            self.rebuild_matrix_layout(now_ms);
        }
        self.motion.sync_phase(now_ms);
        if !self.motion.is_drawable(now_ms) || width == 0 || height == 0 {
            dst.fill(0);
            return false;
        }
        let need_alloc = self
            .pixmap
            .as_ref()
            .is_none_or(|p| p.width() != width || p.height() != height);
        if need_alloc {
            self.pixmap = Pixmap::new(width, height);
        }
        if let Some(pix) = self.pixmap.as_mut() {
            render_matrix_pixmap(
                pix,
                &mut self.scratch_layer,
                &mut self.scratch_mask,
                &mut self.font_system,
                &mut self.swash_cache,
                &self.matrix_layout,
                &self.motion,
                &self.config,
                self.matrix_hovered_hit,
                now_ms,
            );
            copy_rgba_to_bgra(pix, dst, width, height, stride_bytes);
        }
        self.motion.needs_next_frame(now_ms)
    }

    pub fn hit_test(&self, logical_x: f32, logical_y: f32) -> i32 {
        if !self.motion.is_interactive() || self.mode != ActiveMode::SingleLine {
            return -1;
        }
        self.layout.hit_test(logical_x, logical_y)
    }

    pub fn matrix_hit_test(&self, logical_x: f32, logical_y: f32) -> MatrixHit {
        if !self.motion.is_interactive() || self.mode != ActiveMode::Matrix {
            return MatrixHit::None;
        }
        self.matrix_layout.hit_test(logical_x, logical_y)
    }

    pub fn matrix_layout(&self) -> &MatrixLayout {
        &self.matrix_layout
    }
}

impl Default for OtohaUiRenderer {
    fn default() -> Self {
        Self::new()
    }
}

fn c_utf8_lossy(ptr: *const u8, len: usize) -> String {
    if ptr.is_null() || len == 0 {
        return String::new();
    }
    // SAFETY: 调用方保证 ptr 在 len 字节内可读。
    let bytes = unsafe { slice::from_raw_parts(ptr, len) };
    String::from_utf8_lossy(bytes).into_owned()
}

#[unsafe(no_mangle)]
pub extern "C" fn otoha_ui_new() -> *mut OtohaUiRenderer {
    Box::into_raw(Box::new(OtohaUiRenderer::new()))
}

/// # Safety
/// `ui` 必须由 `otoha_ui_new()` 返回，或为 NULL；释放后不得再使用。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn otoha_ui_free(ui: *mut OtohaUiRenderer) {
    if !ui.is_null() {
        // SAFETY: `ui` 由 `Box::into_raw` 创建。
        unsafe {
            drop(Box::from_raw(ui));
        }
    }
}

/// # Safety
/// `ui` 与 `cfg` 必须为有效指针（任一为 NULL 时安全无操作）。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn otoha_ui_set_config(
    ui: *mut OtohaUiRenderer,
    cfg: *const OtohaUiConfig,
) {
    if ui.is_null() || cfg.is_null() {
        return;
    }
    // SAFETY: 指针非空且有效。
    let (renderer, c) = unsafe { (&mut *ui, &*cfg) };
    renderer.set_config(RenderConfig {
        theme: match c.theme {
            1 => ThemeMode::Light,
            2 => ThemeMode::SakuraDark,
            3 => ThemeMode::SakuraLight,
            _ => ThemeMode::Dark,
        },
        reduced_motion: c.reduced_motion != 0,
        font_size_px: if c.font_size_px.is_finite() && c.font_size_px > 0.0 {
            c.font_size_px.clamp(11.0, 28.0)
        } else {
            17.5
        },
        scale_factor: if c.scale_factor.is_finite() && c.scale_factor > 0.0 {
            c.scale_factor.clamp(0.75, 4.0)
        } else {
            1.0
        },
        max_logical_w: if c.max_logical_w > 0 {
            (c.max_logical_w as f32).clamp(320.0, 2400.0)
        } else {
            DEFAULT_MAX_LOGICAL_W
        },
    });
}

/// # Safety
/// `ui` 必须有效或为 NULL。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn otoha_ui_set_motion_tier(ui: *mut OtohaUiRenderer, tier: u8) {
    if ui.is_null() {
        return;
    }
    let parsed = match tier {
        1 => MotionTier::Lite,
        2 => MotionTier::Reduced,
        _ => MotionTier::Full,
    };
    // SAFETY: 非空指针。
    unsafe { (&mut *ui).set_motion_tier(parsed) };
}

/// # Safety
/// `ui` 与 `snap` 及内部指针在本次调用期间必须有效。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn otoha_ui_update_snapshot(
    ui: *mut OtohaUiRenderer,
    snap: *const OtohaUiSnapshotInput,
    now_ms: u64,
) {
    if ui.is_null() || snap.is_null() {
        return;
    }
    // SAFETY: 指针非空且有效。
    let (renderer, s) = unsafe { (&mut *ui, &*snap) };
    let mut candidates = Vec::with_capacity(s.candidate_count.min(32));
    if !s.candidates.is_null() && s.candidate_count > 0 {
        // SAFETY: 调用方保证数组长度至少为 candidate_count。
        let slice_cands = unsafe { slice::from_raw_parts(s.candidates, s.candidate_count.min(32)) };
        for c in slice_cands {
            candidates.push(CandidateInput {
                label: c_utf8_lossy(c.label_ptr, c.label_len),
                text: c_utf8_lossy(c.text_ptr, c.text_len),
                comment: c_utf8_lossy(c.comment_ptr, c.comment_len),
                underline_start: c.underline_start,
                underline_end: c.underline_end,
                ghost_punct: None,
            });
        }
    }

    let cursor_index = if s.cursor_index >= 0 && (s.cursor_index as usize) < candidates.len() {
        Some(s.cursor_index as usize)
    } else {
        None
    };

    renderer.update_snapshot(
        PanelSnapshot {
            preedit: c_utf8_lossy(s.preedit_ptr, s.preedit_len),
            preedit_cursor: if s.preedit_cursor >= 0 {
                Some(s.preedit_cursor as usize)
            } else {
                None
            },
            aux_up: c_utf8_lossy(s.aux_up_ptr, s.aux_up_len),
            aux_down: c_utf8_lossy(s.aux_down_ptr, s.aux_down_len),
            candidates,
            cursor_index,
            page_index: if s.page_index >= 0 {
                Some(s.page_index)
            } else {
                None
            },
            has_prev_page: s.has_prev_page != 0,
            has_next_page: s.has_next_page != 0,
            visible: s.visible != 0,
        },
        now_ms,
    );
}

/// # Safety
/// `ui` 必须有效或为 NULL。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn otoha_ui_reset_immediate(ui: *mut OtohaUiRenderer) {
    if !ui.is_null() {
        // SAFETY: 非空指针。
        unsafe { (&mut *ui).reset_immediate() };
    }
}

/// # Safety
/// `ui` 必须有效或为 NULL。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn otoha_ui_measure(
    ui: *mut OtohaUiRenderer,
    now_ms: u64,
) -> OtohaUiFrameMetrics {
    if ui.is_null() {
        return OtohaUiFrameMetrics::default();
    }
    // SAFETY: 非空指针。
    unsafe { (&mut *ui).measure(now_ms) }
}

fn validate_bgra_buffer_len(width: u32, height: u32, stride_bytes: u32) -> Option<usize> {
    if width == 0 || height == 0 {
        return None;
    }
    let min_stride = width.checked_mul(4)?;
    if stride_bytes < min_stride {
        return None;
    }
    let total_bytes = (stride_bytes as usize).checked_mul(height as usize)?;
    if total_bytes > isize::MAX as usize {
        return None;
    }
    Some(total_bytes)
}

/// # Safety
/// `ui` 必须有效，`dst_bgra` 必须至少可写 `stride_bytes * height` 字节。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn otoha_ui_render_bgra(
    ui: *mut OtohaUiRenderer,
    now_ms: u64,
    dst_bgra: *mut u8,
    width: u32,
    height: u32,
    stride_bytes: u32,
) -> bool {
    if ui.is_null() || dst_bgra.is_null() {
        return false;
    }
    let Some(total_bytes) = validate_bgra_buffer_len(width, height, stride_bytes) else {
        return false;
    };
    // SAFETY: 调用方保证缓冲区容量满足 stride_bytes * height，且已校验无溢出且 <= isize::MAX。
    let dst = unsafe { slice::from_raw_parts_mut(dst_bgra, total_bytes) };
    let renderer = unsafe { &mut *ui };
    renderer.render_bgra(now_ms, dst, width, height, stride_bytes)
}

/// # Safety
/// `ui` 必须有效或为 NULL。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn otoha_ui_hit_test(
    ui: *const OtohaUiRenderer,
    logical_x: f32,
    logical_y: f32,
) -> i32 {
    if ui.is_null() {
        return -1;
    }
    // SAFETY: 非空指针。
    unsafe { (&*ui).hit_test(logical_x, logical_y) }
}

/// # Safety
/// `ui` 必须有效或为 NULL。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn otoha_ui_set_hover(ui: *mut OtohaUiRenderer, hit_index: i32) -> bool {
    if ui.is_null() {
        return false;
    }
    // SAFETY: 非空指针。
    unsafe { (&mut *ui).set_hover(hit_index) }
}

/// # Safety
/// `ui` 必须有效或为 NULL。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn otoha_ui_set_hover_at(
    ui: *mut OtohaUiRenderer,
    hit_index: i32,
    now_ms: u64,
) -> bool {
    if ui.is_null() {
        return false;
    }
    // SAFETY: 非空指针。
    unsafe { (&mut *ui).set_hover_at(hit_index, now_ms) }
}

/// # Safety
/// `ui` 必须有效或为 NULL。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn otoha_ui_set_next_exit_reason(ui: *mut OtohaUiRenderer, reason: u8) {
    if ui.is_null() {
        return;
    }
    let parsed = match reason {
        1 => ExitReason::Commit,
        _ => ExitReason::Cancel,
    };
    // SAFETY: 非空指针。
    unsafe { (&mut *ui).set_next_exit_reason(parsed) };
}

/// # Safety
/// `ui` 必须有效或为 NULL；`utf8_ptr` 在 `utf8_len` 字节内有效。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn otoha_ui_set_ghost_punct(
    ui: *mut OtohaUiRenderer,
    utf8_ptr: *const u8,
    utf8_len: usize,
) {
    if ui.is_null() {
        return;
    }
    // SAFETY: 调用方保证 pointer 与 length 合法。
    let renderer = unsafe { &mut *ui };
    let text = c_utf8_lossy(utf8_ptr, utf8_len);
    renderer.set_ghost_punct(if text.is_empty() { None } else { Some(text) });
}

fn decode_matrix_state(s: &OtohaUiMatrixState) -> MatrixSnapshot {
    let mut chunks = Vec::with_capacity(s.chunk_count.min(256));
    if !s.chunks.is_null() && s.chunk_count > 0 {
        let slice_chunks = unsafe { slice::from_raw_parts(s.chunks, s.chunk_count.min(256)) };
        for ch in slice_chunks {
            let mut alt_words = Vec::with_capacity(ch.alt_word_count.min(8));
            if !ch.alt_words.is_null() && ch.alt_word_count > 0 {
                let words =
                    unsafe { slice::from_raw_parts(ch.alt_words, ch.alt_word_count.min(8)) };
                for w in words {
                    alt_words.push(c_utf8_lossy(w.ptr, w.len));
                }
            }
            chunks.push(MatrixChunkInput {
                col_start: ch.col_start as usize,
                col_end: ch.col_end as usize,
                current_text: c_utf8_lossy(ch.current_text_ptr, ch.current_text_len),
                min_margin: ch.min_margin,
                pinned: ch.pinned != 0,
                explicit_pin: ch.explicit_pin != 0,
                alt_words,
            });
        }
    }

    let mut char_cols = Vec::with_capacity(s.char_col_count.min(256));
    if !s.char_cols.is_null() && s.char_col_count > 0 {
        let slice_cols = unsafe { slice::from_raw_parts(s.char_cols, s.char_col_count.min(256)) };
        for col in slice_cols {
            let mut alt_chars = Vec::with_capacity(col.alt_char_count.min(512));
            if !col.alt_chars.is_null() && col.alt_char_count > 0 {
                let chars =
                    unsafe { slice::from_raw_parts(col.alt_chars, col.alt_char_count.min(512)) };
                for c in chars {
                    alt_chars.push(c_utf8_lossy(c.ptr, c.len));
                }
            }
            char_cols.push(MatrixCharColInput {
                col_idx: col.col_idx as usize,
                current_char: c_utf8_lossy(col.current_char_ptr, col.current_char_len),
                margin: col.margin,
                pinned: col.pinned != 0,
                scroll_offset: (col.scroll_offset as usize).min(alt_chars.len()),
                alt_chars,
            });
        }
    }

    let ghost_raw = c_utf8_lossy(s.ghost_punct_ptr, s.ghost_punct_len);
    let focus_zone = match s.focus_zone {
        1 => MatrixZone::WordRows,
        2 => MatrixZone::CharRows,
        _ => MatrixZone::HeaderRow0,
    };

    MatrixSnapshot {
        preedit: c_utf8_lossy(s.preedit_ptr, s.preedit_len),
        preedit_cursor: if s.preedit_cursor >= 0 {
            Some(s.preedit_cursor as usize)
        } else {
            None
        },
        aux_up: c_utf8_lossy(s.aux_up_ptr, s.aux_up_len),
        ghost_punct: if ghost_raw.is_empty() {
            None
        } else {
            Some(ghost_raw)
        },
        chunks,
        char_cols,
        word_row_count: s.word_row_count as usize,
        visible_char_rows: s.visible_char_rows as usize,
        focus_zone,
        focus_col_idx: s.focus_col_idx as usize,
        focus_row_in_zone: s.focus_row_in_zone as usize,
        low_margin_threshold: s.low_margin_threshold,
        visible: s.visible != 0,
    }
}

/// # Safety
/// `ui` 与 `state` 及内部借用切片在本次调用期间必须有效。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn otoha_ui_update_matrix(
    ui: *mut OtohaUiRenderer,
    state: *const OtohaUiMatrixState,
    now_ms: u64,
) {
    if ui.is_null() || state.is_null() {
        return;
    }
    let (renderer, s) = unsafe { (&mut *ui, &*state) };
    renderer.update_matrix(decode_matrix_state(s), now_ms);
}

/// # Safety
/// `ui` 必须有效或为 NULL。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn otoha_ui_measure_matrix(
    ui: *mut OtohaUiRenderer,
    now_ms: u64,
) -> OtohaUiFrameMetrics {
    if ui.is_null() {
        return OtohaUiFrameMetrics::default();
    }
    unsafe { (&mut *ui).measure_matrix(now_ms) }
}

/// # Safety
/// `ui` 必须有效，`dst_bgra` 必须至少可写 `stride_bytes * height` 字节。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn otoha_ui_render_matrix_bgra(
    ui: *mut OtohaUiRenderer,
    now_ms: u64,
    dst_bgra: *mut u8,
    width: u32,
    height: u32,
    stride_bytes: u32,
) -> bool {
    if ui.is_null() || dst_bgra.is_null() {
        return false;
    }
    let Some(total_bytes) = validate_bgra_buffer_len(width, height, stride_bytes) else {
        return false;
    };
    let dst = unsafe { slice::from_raw_parts_mut(dst_bgra, total_bytes) };
    let renderer = unsafe { &mut *ui };
    renderer.render_matrix_bgra(now_ms, dst, width, height, stride_bytes)
}

/// # Safety
/// `ui` 与 `state` 必须有效；`dst_bgra` 可为 NULL（仅测算 `out_metrics`）。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn otoha_ui_render_matrix(
    ui: *mut OtohaUiRenderer,
    state: *const OtohaUiMatrixState,
    now_ms: u64,
    dst_bgra: *mut u8,
    width: u32,
    height: u32,
    stride_bytes: u32,
    out_metrics: *mut OtohaUiFrameMetrics,
) -> bool {
    if ui.is_null() || state.is_null() {
        return false;
    }
    let (renderer, s) = unsafe { (&mut *ui, &*state) };
    renderer.update_matrix(decode_matrix_state(s), now_ms);
    let metrics = renderer.measure_matrix(now_ms);
    if !out_metrics.is_null() {
        unsafe { *out_metrics = metrics };
    }
    if dst_bgra.is_null() || width == 0 || height == 0 {
        return metrics.needs_next_frame != 0;
    }
    let Some(total_bytes) = validate_bgra_buffer_len(width, height, stride_bytes) else {
        return false;
    };
    let dst = unsafe { slice::from_raw_parts_mut(dst_bgra, total_bytes) };
    renderer.render_matrix_bgra(now_ms, dst, width, height, stride_bytes)
}

/// # Safety
/// `ui` 必须有效或为 NULL。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn otoha_ui_matrix_hit_test(
    ui: *const OtohaUiRenderer,
    logical_x: f32,
    logical_y: f32,
) -> OtohaUiMatrixHit {
    if ui.is_null() {
        return OtohaUiMatrixHit::default();
    }
    unsafe { (&*ui).matrix_hit_test(logical_x, logical_y).into() }
}

/// # Safety
/// `ui` 必须有效或为 NULL。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn otoha_ui_matrix_set_hover(
    ui: *mut OtohaUiRenderer,
    hit: *const OtohaUiMatrixHit,
) -> bool {
    if ui.is_null() {
        return false;
    }
    let h = if hit.is_null() {
        MatrixHit::None
    } else {
        unsafe { (*hit).to_internal() }
    };
    unsafe { (&mut *ui).matrix_set_hover(h) }
}

/// # Safety
/// `ui` 必须有效或为 NULL。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn otoha_ui_matrix_set_hover_at(
    ui: *mut OtohaUiRenderer,
    hit: *const OtohaUiMatrixHit,
    now_ms: u64,
) -> bool {
    if ui.is_null() {
        return false;
    }
    let h = if hit.is_null() {
        MatrixHit::None
    } else {
        unsafe { (*hit).to_internal() }
    };
    unsafe { (&mut *ui).matrix_set_hover_at(h, now_ms) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::motion::{ExitReason, compute_prefix_revision, compute_utf8_diff_span};
    use std::fs::File;
    use std::io::BufWriter;
    use std::path::PathBuf;

    fn save_pixmap_png(pixmap: &Pixmap, name: &str) {
        let mut dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        dir.push("../../../target/test-renders");
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join(name);
        let file = File::create(path).expect("create test png");
        let mut encoder = png::Encoder::new(BufWriter::new(file), pixmap.width(), pixmap.height());
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().expect("png header");
        // tiny-skia 为预乘 RGBA，导出 PNG 前还原为直通 RGBA 便于看图软件准确显示
        let mut straight = pixmap.data().to_vec();
        for px in straight.as_chunks_mut::<4>().0 {
            let a = px[3] as u32;
            if a > 0 && a < 255 {
                px[0] = ((px[0] as u32 * 255) / a).min(255) as u8;
                px[1] = ((px[1] as u32 * 255) / a).min(255) as u8;
                px[2] = ((px[2] as u32 * 255) / a).min(255) as u8;
            }
        }
        writer.write_image_data(&straight).expect("write png");
    }

    fn sample_snapshot(top1: &str, comment: &str, cursor_idx: usize) -> PanelSnapshot {
        PanelSnapshot {
            preedit: "jin'tian'tian'qi'zhen'bu'cuo".into(),
            preedit_cursor: Some(28),
            aux_up: String::new(),
            aux_down: String::new(),
            candidates: vec![
                CandidateInput {
                    label: "1".into(),
                    text: top1.into(),
                    comment: comment.into(),
                    underline_start: 0,
                    underline_end: top1.len(),
                    ghost_punct: None,
                },
                CandidateInput {
                    label: "2".into(),
                    text: "今天".into(),
                    comment: String::new(),
                    underline_start: 0,
                    underline_end: 6,
                    ghost_punct: None,
                },
                CandidateInput {
                    label: "3".into(),
                    text: "今".into(),
                    comment: String::new(),
                    underline_start: 0,
                    underline_end: 0,
                    ghost_punct: None,
                },
                CandidateInput {
                    label: "4".into(),
                    text: "金".into(),
                    comment: String::new(),
                    underline_start: 0,
                    underline_end: 0,
                    ghost_punct: None,
                },
            ],
            cursor_index: Some(cursor_idx),
            page_index: Some(0),
            has_prev_page: false,
            has_next_page: true,
            visible: true,
        }
    }

    #[test]
    fn entrance_first_frame_visible_and_exit_fade_interruptible() {
        let mut ui = OtohaUiRenderer::new();
        ui.update_snapshot(sample_snapshot("今天天气真不错", "神经", 0), 1000);
        // 首帧 t=1000 必须立即有可见像素（alpha >= 0.35，不交白卷）
        let m0 = ui.measure(1000);
        assert_eq!(m0.visible, 1);
        let p0 = ui.render_rgba(1000).expect("first frame must render");
        assert!(p0.data().iter().skip(3).step_by(4).any(|&a| a >= 60));

        // 正常关闭进入 75ms 极短退场：中途可见但不可命中点击，结束后自动归零
        ui.update_snapshot(PanelSnapshot::default(), 1300);
        assert_eq!(ui.measure(1330).visible, 1);
        assert_eq!(ui.hit_test(40.0, 40.0), -1);
        assert_eq!(ui.measure(1385).visible, 0);

        // 退场中途 0ms 打断重开立即切回可见
        ui.update_snapshot(sample_snapshot("今天", "", 0), 2000);
        ui.update_snapshot(PanelSnapshot::default(), 2100);
        assert_eq!(ui.measure(2120).visible, 1);
        ui.update_snapshot(sample_snapshot("明天", "", 0), 2125);
        assert_eq!(ui.measure(2125).visible, 1);
        assert!(ui.motion.is_interactive());
    }

    #[test]
    fn resolved_fonts_locks_simplified_chinese_over_jp() {
        let ui = OtohaUiRenderer::new();
        let fonts = ui.resolved_fonts();
        if let Some(sc) = &fonts.cjk_sc {
            assert!(
                !sc.contains("JP") && !sc.contains("KR"),
                "cjk_sc 不应落入 JP/KR 字形: {sc}"
            );
        }
        assert!((RenderConfig::default().font_size_px - 17.5).abs() < 0.01);
    }

    #[test]
    fn diff_span_finds_exact_hanzi_range() {
        let span = compute_utf8_diff_span("今天天气真不错", "今天天汽真不错").unwrap();
        assert_eq!(&"今天天汽真不错"[span.0..span.1], "汽");

        let span2 = compute_utf8_diff_span("他们已经到达机场", "她们已经到达机场").unwrap();
        assert_eq!(&"她们已经到达机场"[span2.0..span2.1], "她");

        assert_eq!(compute_utf8_diff_span("相同句子", "相同句子"), None);
    }

    #[test]
    fn renders_dark_light_and_tab_diff_keyframes() {
        let mut r = OtohaUiRenderer::new();
        r.set_config(RenderConfig {
            theme: ThemeMode::Dark,
            reduced_motion: false,
            font_size_px: 17.5,
            scale_factor: 2.0,
            max_logical_w: DEFAULT_MAX_LOGICAL_W,
        });

        // 1. 首次呼出并在 t=200ms 收敛
        r.update_snapshot(sample_snapshot("今天天气真不错", "", 0), 0);
        let m0 = r.measure(0);
        assert_eq!(m0.visible, 1);
        assert_eq!(m0.needs_next_frame, 1);
        let m_settled = r.measure(200);
        assert_eq!(m_settled.needs_next_frame, 0);
        let pix_dark = r.render_rgba(200).expect("dark frame");
        assert!(pix_dark.data().iter().any(|&b| b > 0));
        save_pixmap_png(pix_dark, "candidate_dark_horizontal.png");

        // 验证命中测试能命中第一个候选和下一页按钮
        let first_rect = r.layout.candidates[0].rect;
        assert_eq!(
            r.hit_test(
                SHADOW_LEFT + first_rect.x + first_rect.w * 0.5,
                SHADOW_TOP + first_rect.y + first_rect.h * 0.5,
            ),
            0
        );
        let next_rect = r.layout.next_btn.expect("next pager");
        assert_eq!(
            r.hit_test(
                SHADOW_LEFT + next_rect.x + next_rect.w * 0.5,
                SHADOW_TOP + next_rect.y + next_rect.h * 0.5,
            ),
            -3
        );

        // 2. 模拟按 Tab 轮换整句（触发局部差异字微上浮 + 青蓝柔光）
        r.update_snapshot(sample_snapshot("今天天汽真不错", "2/3 · 气→汽", 0), 300);
        for dt in [0u64, 50, 120, 340] {
            let t = 300 + dt;
            let m = r.measure(t);
            if dt < 320 {
                assert_eq!(m.needs_next_frame, 1, "expected active animation at dt={dt}");
            } else {
                assert_eq!(m.needs_next_frame, 0, "expected settled animation at dt={dt}");
            }
            let pix = r.render_rgba(t).expect("tab frame");
            save_pixmap_png(pix, &format!("tab_diff_dark_{dt}ms.png"));
        }

        // 3. 浅色主题 + 减弱动态效果 + 高亮第 2 项
        r.set_config(RenderConfig {
            theme: ThemeMode::Light,
            reduced_motion: true,
            font_size_px: 17.5,
            scale_factor: 2.0,
            max_logical_w: DEFAULT_MAX_LOGICAL_W,
        });
        r.update_snapshot(sample_snapshot("今天天气真不错", "2/3 · 气→汽", 1), 800);
        let m_light = r.measure(800);
        assert_eq!(m_light.needs_next_frame, 0, "reduced_motion must settle immediately");
        let pix_light = r.render_rgba(800).expect("light frame");
        save_pixmap_png(pix_light, "candidate_light_horizontal.png");

        // 4. 朦胧微樱深色（夜樱）与浅色（雾樱）双主题渲染验证
        r.set_config(RenderConfig {
            theme: ThemeMode::SakuraDark,
            reduced_motion: false,
            font_size_px: 17.5,
            scale_factor: 2.0,
            max_logical_w: DEFAULT_MAX_LOGICAL_W,
        });
        r.update_snapshot(sample_snapshot("今天天气真不错", "", 0), 1000);
        let pix_sakura_dark = r.render_rgba(1250).expect("sakura dark frame");
        assert!(pix_sakura_dark.data().iter().any(|&b| b > 0));
        save_pixmap_png(pix_sakura_dark, "candidate_sakura_dark_horizontal.png");
        let sakura_dark_bytes = pix_sakura_dark.data().to_vec();

        // 夜樱主题下触发 Tab 差异字微樱柔光关键帧
        r.update_snapshot(sample_snapshot("今天天汽真不错", "2/3 · 气→汽", 0), 1300);
        let pix_sakura_tab = r.render_rgba(1350).expect("sakura tab frame");
        save_pixmap_png(pix_sakura_tab, "tab_diff_sakura_dark_50ms.png");

        r.set_config(RenderConfig {
            theme: ThemeMode::SakuraLight,
            reduced_motion: true,
            font_size_px: 17.5,
            scale_factor: 2.0,
            max_logical_w: DEFAULT_MAX_LOGICAL_W,
        });
        r.update_snapshot(sample_snapshot("今天天气真不错", "2/3 · 气→汽", 0), 1600);
        let pix_sakura_light = r.render_rgba(1600).expect("sakura light frame");
        assert!(pix_sakura_light.data().iter().any(|&b| b > 0));
        assert_ne!(
            sakura_dark_bytes,
            pix_sakura_light.data(),
            "SakuraDark and SakuraLight frames must differ"
        );
        save_pixmap_png(pix_sakura_light, "candidate_sakura_light_horizontal.png");
    }

    #[test]
    fn hover_dedupes_and_long_preedit_scrolls_within_max_width() {
        let mut r = OtohaUiRenderer::new();
        r.set_config(RenderConfig {
            max_logical_w: 360.0,
            ..RenderConfig::default()
        });
        let mut snap = sample_snapshot("测试超长预编辑防溢出自动滚动窗口宽度约束", "", 0);
        snap.preedit = "ce'shi'chao'chang'yu'bian'ji'fang'yi'chu'zi'dong'gun'dong'chuang'kou'kuan'du'yue'shu"
            .into();
        snap.preedit_cursor = Some(snap.preedit.len());
        r.update_snapshot(snap, 100);

        let pre = r.layout.preedit_row.as_ref().expect("preedit row");
        assert!(
            pre.preedit_scroll_x > 0.0,
            "ultra-long preedit should scroll to keep caret visible"
        );
        let caret_x = pre.caret_x.expect("caret_x");
        assert!(
            caret_x <= r.layout.panel_w + 2.0,
            "caret_x={caret_x} should remain inside panel_w={}",
            r.layout.panel_w
        );

        // Hover 状态去重：同项不重绘，切项或离开时返回 true
        assert!(r.set_hover(1));
        assert!(!r.set_hover(1));
        assert!(r.set_hover(-3)); // next page button
        assert!(r.set_hover(-2)); // prev page disabled -> normalized to -1 (changed from -3 -> -1)
        assert!(!r.set_hover(-1)); // already -1
    }

    #[test]
    fn page_turn_triggers_subtle_glide_and_settles_quickly() {
        let mut r = OtohaUiRenderer::new();
        let mut s0 = sample_snapshot("今天", "", 0);
        s0.page_index = Some(0);
        r.update_snapshot(s0, 0);
        assert_eq!(r.measure(200).needs_next_frame, 0);

        let mut s1 = sample_snapshot("昨天", "", 0);
        s1.page_index = Some(1);
        s1.has_prev_page = true;
        r.update_snapshot(s1, 300);
        assert_eq!(r.measure(310).needs_next_frame, 1);
        assert!(r.motion.page_slide_x.value(310) > 0.0);
        // 90ms 翻页滑入 + 面板宽度弹簧在合理时间内收敛
        assert!((r.motion.page_slide_x.value(400)).abs() < 1e-3);
    }

    fn sample_matrix_snapshot(
        focus_zone: MatrixZone,
        focus_col_idx: usize,
        focus_row_in_zone: usize,
        col3_scroll: usize,
        ghost_punct: Option<&str>,
    ) -> MatrixSnapshot {
        MatrixSnapshot {
            preedit: "wo'qu'zhao'wang'ming'kai'hui".into(),
            preedit_cursor: Some(28),
            aux_up: String::new(),
            ghost_punct: ghost_punct.map(str::to_string),
            chunks: vec![
                MatrixChunkInput {
                    col_start: 0,
                    col_end: 2,
                    current_text: "我去".into(),
                    min_margin: 1.8,
                    pinned: true,
                    explicit_pin: true,
                    alt_words: vec!["握拳".into(), "我取".into()],
                },
                MatrixChunkInput {
                    col_start: 2,
                    col_end: 3,
                    current_text: "找".into(),
                    min_margin: 0.9,
                    pinned: false,
                    explicit_pin: false,
                    alt_words: vec!["着".into()],
                },
                MatrixChunkInput {
                    col_start: 3,
                    col_end: 5,
                    current_text: "网名".into(),
                    min_margin: 0.12, // low margin -> subtle amber dashed underline
                    pinned: false,
                    explicit_pin: false,
                    alt_words: vec!["亡命".into(), "王明".into()],
                },
                MatrixChunkInput {
                    col_start: 5,
                    col_end: 7,
                    current_text: "开会".into(),
                    min_margin: 1.4,
                    pinned: false,
                    explicit_pin: false,
                    alt_words: vec!["开回".into(), "开汇".into()],
                },
            ],
            char_cols: vec![
                MatrixCharColInput {
                    col_idx: 0,
                    current_char: "我".into(),
                    margin: 1.8,
                    pinned: true,
                    scroll_offset: 0,
                    alt_chars: vec!["握".into(), "卧".into(), "沃".into(), "喔".into()],
                },
                MatrixCharColInput {
                    col_idx: 1,
                    current_char: "去".into(),
                    margin: 1.6,
                    pinned: true,
                    scroll_offset: 0,
                    alt_chars: vec!["取".into(), "区".into(), "趋".into(), "曲".into()],
                },
                MatrixCharColInput {
                    col_idx: 2,
                    current_char: "找".into(),
                    margin: 0.9,
                    pinned: false,
                    scroll_offset: 0,
                    alt_chars: vec!["照".into(), "招".into(), "赵".into(), "罩".into()],
                },
                MatrixCharColInput {
                    col_idx: 3,
                    current_char: "网".into(),
                    margin: 0.12,
                    pinned: false,
                    scroll_offset: col3_scroll,
                    alt_chars: vec![
                        "王".into(),
                        "往".into(),
                        "望".into(),
                        "汪".into(),
                        "亡".into(),
                        "忘".into(),
                    ],
                },
                MatrixCharColInput {
                    col_idx: 4,
                    current_char: "明".into(),
                    margin: 0.4,
                    pinned: false,
                    scroll_offset: 0,
                    alt_chars: vec!["名".into(), "鸣".into(), "铭".into(), "冥".into()],
                },
                MatrixCharColInput {
                    col_idx: 5,
                    current_char: "开".into(),
                    margin: 1.4,
                    pinned: false,
                    scroll_offset: 0,
                    alt_chars: vec!["揩".into(), "慨".into(), "铠".into(), "凯".into()],
                },
                MatrixCharColInput {
                    col_idx: 6,
                    current_char: "会".into(),
                    margin: 1.5,
                    pinned: false,
                    scroll_offset: 0,
                    alt_chars: vec!["回".into(), "汇".into(), "绘".into(), "慧".into()],
                },
            ],
            word_row_count: 2,
            visible_char_rows: 4,
            focus_zone,
            focus_col_idx,
            focus_row_in_zone,
            low_margin_threshold: 0.35,
            visible: true,
        }
    }

    #[test]
    fn matrix_column_alignment_and_zone_geometry() {
        let mut r = OtohaUiRenderer::new();
        r.update_matrix(sample_matrix_snapshot(MatrixZone::WordRows, 3, 0, 0, Some("。")), 100);
        let lay = r.matrix_layout();

        assert_eq!(lay.col_widths.len(), 7);
        assert_eq!(lay.vis_col_start, 0);
        assert_eq!(lay.vis_col_end, 7);
        assert!(!lay.has_left_overflow && !lay.has_right_overflow);

        // 验证词块跨度严格对齐下方对应单字列边界
        let wangming_header = lay.header_chunks.iter().find(|c| c.chunk_idx == 2).unwrap();
        let col3_left = lay.char_cols[3].cells[0].rect.x;
        let col4_right = lay.char_cols[4].cells[0].rect.x + lay.char_cols[4].cells[0].rect.w;
        assert!((wangming_header.rect.x - col3_left).abs() < 0.01);
        assert!((wangming_header.rect.x + wangming_header.rect.w - col4_right).abs() < 0.01);

        // Row 0 状态标志：第 0 块 pinned，第 2 块未锁且 low margin
        assert!(lay.header_chunks[0].pinned);
        assert!(!lay.header_chunks[0].is_low_margin);
        assert!(!lay.header_chunks[2].pinned);
        assert!(lay.header_chunks[2].is_low_margin);

        // 垂直层级顺序：Row 0 < WordRows < divider < CharRows well
        let word_cell = lay
            .word_cells
            .iter()
            .find(|c| c.chunk_idx == 2 && c.row_in_zone == 0)
            .unwrap();
        assert!(lay.header_card_rect.y + lay.header_card_rect.h <= word_cell.rect.y + 0.1);
        let div_y = lay.zone_divider_y.expect("zone divider");
        assert!(word_cell.rect.y + word_cell.rect.h <= div_y + 0.1);
        assert!(div_y <= lay.char_well_rect.y + 0.1);

        // 空槽（第 1 块「找」仅有 1 个 alt_word，row=1 应渲染静音 `—` 而非可点击词）
        let empty_slot = lay
            .word_cells
            .iter()
            .find(|c| c.chunk_idx == 1 && c.row_in_zone == 1)
            .unwrap();
        assert!(empty_slot.text.is_none());
        assert!(empty_slot.empty_dash.is_some());

        // 幽灵标点就绪
        assert!(lay.ghost_punct.is_some());
    }

    #[test]
    fn matrix_long_sentence_horizontal_viewport_clipping() {
        let mut r = OtohaUiRenderer::new();
        r.set_config(RenderConfig {
            max_logical_w: 460.0,
            ..RenderConfig::default()
        });
        let n = 22usize;
        let chunks: Vec<MatrixChunkInput> = (0..n / 2)
            .map(|i| MatrixChunkInput {
                col_start: i * 2,
                col_end: i * 2 + 2,
                current_text: "测试".into(),
                min_margin: 1.0,
                pinned: i < 2,
                explicit_pin: i < 2,
                alt_words: vec!["策士".into()],
            })
            .collect();
        let char_cols: Vec<MatrixCharColInput> = (0..n)
            .map(|i| MatrixCharColInput {
                col_idx: i,
                current_char: if i % 2 == 0 { "测" } else { "试" }.into(),
                margin: 1.0,
                pinned: i < 4,
                scroll_offset: 0,
                alt_chars: vec!["策".into(), "册".into(), "侧".into(), "厕".into()],
            })
            .collect();
        let snap = MatrixSnapshot {
            preedit: "ce'shi".repeat(11),
            preedit_cursor: Some(30),
            chunks,
            char_cols,
            word_row_count: 1,
            visible_char_rows: 4,
            focus_zone: MatrixZone::CharRows,
            focus_col_idx: 11,
            focus_row_in_zone: 0,
            low_margin_threshold: 0.35,
            visible: true,
            ..MatrixSnapshot::default()
        };
        r.update_matrix(snap, 100);
        let lay = r.matrix_layout();
        assert!(lay.vis_col_end - lay.vis_col_start < n);
        assert!(lay.has_left_overflow, "expected left ‹ overflow rail");
        assert!(lay.has_right_overflow, "expected right › overflow rail");
        assert!(lay.vis_col_start <= 11 && 11 < lay.vis_col_end);
        assert!(lay.panel_w <= 462.0, "panel_w={} exceeded max_logical_w", lay.panel_w);

        let lr = lay.left_rail_rect.expect("left rail");
        assert_eq!(
            r.matrix_hit_test(SHADOW_LEFT + lr.x + lr.w * 0.5, SHADOW_TOP + lr.y + lr.h * 0.5),
            MatrixHit::ViewportPrev
        );
        let rr = lay.right_rail_rect.expect("right rail");
        assert_eq!(
            r.matrix_hit_test(SHADOW_LEFT + rr.x + rr.w * 0.5, SHADOW_TOP + rr.y + rr.h * 0.5),
            MatrixHit::ViewportNext
        );
    }

    #[test]
    fn matrix_scroll_indicators_and_2d_hit_testing() {
        let mut r = OtohaUiRenderer::new();
        r.update_matrix(sample_matrix_snapshot(MatrixZone::CharRows, 3, 2, 1, None), 100);
        let lay = r.matrix_layout();

        // 只有第 3 列（scroll=1, len=6, visible=4）同时具备上下滚动提示
        for col in &lay.char_cols {
            if col.col_idx == 3 {
                assert!(col.can_scroll_up);
                assert!(col.can_scroll_down);
            } else {
                assert!(!col.can_scroll_up);
                assert!(!col.can_scroll_down);
            }
        }

        // HeaderRow0 命中（含多列词块内部具体 col_idx）
        let h0 = &lay.header_chunks[0];
        let col0_cx = lay.char_cols[0].x + lay.char_cols[0].w * 0.5;
        let col1_cx = lay.char_cols[1].x + lay.char_cols[1].w * 0.5;
        assert_eq!(
            r.matrix_hit_test(SHADOW_LEFT + col0_cx, SHADOW_TOP + h0.rect.y + h0.rect.h * 0.5),
            MatrixHit::HeaderRow0 {
                chunk_idx: 0,
                col_idx: 0,
            }
        );
        assert_eq!(
            r.matrix_hit_test(SHADOW_LEFT + col1_cx, SHADOW_TOP + h0.rect.y + h0.rect.h * 0.5),
            MatrixHit::HeaderRow0 {
                chunk_idx: 0,
                col_idx: 1,
            }
        );

        // WordCell 命中（有效格）与空槽忽略（返回 None）
        let w_valid = lay
            .word_cells
            .iter()
            .find(|c| c.chunk_idx == 2 && c.row_in_zone == 1)
            .unwrap();
        assert_eq!(
            r.matrix_hit_test(
                SHADOW_LEFT + w_valid.rect.x + w_valid.rect.w * 0.25,
                SHADOW_TOP + w_valid.rect.y + w_valid.rect.h * 0.5,
            ),
            MatrixHit::WordCell {
                chunk_idx: 2,
                col_idx: 3,
                row_in_zone: 1,
            }
        );
        let w_empty = lay
            .word_cells
            .iter()
            .find(|c| c.chunk_idx == 1 && c.row_in_zone == 1)
            .unwrap();
        assert_eq!(
            r.matrix_hit_test(
                SHADOW_LEFT + w_empty.rect.x + w_empty.rect.w * 0.5,
                SHADOW_TOP + w_empty.rect.y + w_empty.rect.h * 0.5,
            ),
            MatrixHit::None
        );

        // CharCell 命中
        let c_cell = &lay.char_cols[3].cells[2];
        assert_eq!(
            r.matrix_hit_test(
                SHADOW_LEFT + c_cell.rect.x + c_cell.rect.w * 0.5,
                SHADOW_TOP + c_cell.rect.y + c_cell.rect.h * 0.5,
            ),
            MatrixHit::CharCell {
                col_idx: 3,
                row_in_zone: 2,
            }
        );

        // 单列滚动热区命中
        let up_r = lay.char_cols[3].scroll_up_rect.expect("scroll up rect");
        assert_eq!(
            r.matrix_hit_test(
                SHADOW_LEFT + up_r.x + up_r.w * 0.5,
                SHADOW_TOP + up_r.y + up_r.h * 0.5,
            ),
            MatrixHit::ColScrollUp { col_idx: 3 }
        );
        let dn_r = lay.char_cols[3].scroll_down_rect.expect("scroll down rect");
        assert_eq!(
            r.matrix_hit_test(
                SHADOW_LEFT + dn_r.x + dn_r.w * 0.5,
                SHADOW_TOP + dn_r.y + dn_r.h * 0.5,
            ),
            MatrixHit::ColScrollDown { col_idx: 3 }
        );
    }

    #[test]
    fn matrix_spring_pill_interpolates_rect_and_respects_reduced_motion() {
        let mut r = OtohaUiRenderer::new();
        // 先聚焦在宽跨列词块 (chunk 2: cols 3..5)
        r.update_matrix(sample_matrix_snapshot(MatrixZone::WordRows, 3, 0, 0, None), 0);
        let wide_rect = r.matrix_layout().active_pill_rect.expect("wide pill");
        assert_eq!(r.measure(0).needs_next_frame, 1);
        assert_eq!(r.measure(250).needs_next_frame, 0);

        // 切换到窄单字格 (col 3, row 0)：(x, y, w, h) 必须平滑插值而非瞬切
        r.update_matrix(sample_matrix_snapshot(MatrixZone::CharRows, 3, 0, 0, None), 300);
        let narrow_rect = r.matrix_layout().active_pill_rect.expect("narrow pill");
        assert!(wide_rect.2 > narrow_rect.2 + 20.0);
        assert!(narrow_rect.1 > wide_rect.1 + 20.0);

        let mid = r.motion.matrix_pill_rect(340).expect("mid pill");
        assert!(mid.1 > wide_rect.1 && mid.1 < narrow_rect.1, "y must interpolate");
        assert!(mid.2 < wide_rect.2 && mid.2 > narrow_rect.2, "w must interpolate");
        assert_eq!(r.measure(340).needs_next_frame, 1);
        assert_eq!(r.measure(520).needs_next_frame, 0);

        // reduced_motion == true：瞬切且零后续帧
        r.set_config(RenderConfig {
            reduced_motion: true,
            ..RenderConfig::default()
        });
        r.update_matrix(sample_matrix_snapshot(MatrixZone::HeaderRow0, 0, 0, 0, None), 600);
        let hdr_rect = r.matrix_layout().active_pill_rect.expect("header pill");
        let snapped = r.motion.matrix_pill_rect(600).expect("snapped pill");
        assert!((snapped.0 - hdr_rect.0).abs() < 0.01);
        assert!((snapped.1 - hdr_rect.1).abs() < 0.01);
        assert!((snapped.2 - hdr_rect.2).abs() < 0.01);
        assert!((snapped.3 - hdr_rect.3).abs() < 0.01);
        assert_eq!(r.measure(600).needs_next_frame, 0);

        // 退出过渡：90ms Accelerate（ease-in）
        r.set_config(RenderConfig {
            reduced_motion: false,
            ..RenderConfig::default()
        });
        r.update_matrix(MatrixSnapshot::default(), 700);
        assert_eq!(r.measure(740).visible, 1);
        assert_eq!(r.measure(800).visible, 0);
    }

    #[test]
    fn matrix_renders_dark_and_light_themes_and_ghost_punct_safe() {
        let mut r = OtohaUiRenderer::new();
        r.set_config(RenderConfig {
            theme: ThemeMode::Dark,
            reduced_motion: true,
            font_size_px: 17.5,
            scale_factor: 2.0,
            max_logical_w: DEFAULT_MAX_LOGICAL_W,
        });
        r.update_matrix(sample_matrix_snapshot(MatrixZone::WordRows, 3, 1, 0, Some("。")), 0);
        let dark_pix = r.render_rgba(0).expect("dark matrix");
        assert!(dark_pix.data().iter().skip(3).step_by(4).any(|&a| a >= 200));
        let dark_bytes = dark_pix.data().to_vec();
        save_pixmap_png(dark_pix, "matrix_dark.png");

        r.set_config(RenderConfig {
            theme: ThemeMode::Light,
            reduced_motion: true,
            font_size_px: 17.5,
            scale_factor: 2.0,
            max_logical_w: DEFAULT_MAX_LOGICAL_W,
        });
        r.update_matrix(sample_matrix_snapshot(MatrixZone::WordRows, 3, 1, 0, Some("。")), 10);
        let light_pix = r.render_rgba(10).expect("light matrix");
        assert!(light_pix.data().iter().skip(3).step_by(4).any(|&a| a >= 200));
        assert_ne!(dark_bytes, light_pix.data(), "dark and light matrix frames must differ");
        save_pixmap_png(light_pix, "matrix_light.png");

        // C99 ABI ghost_punct NULL/空安全 + 单行渲染
        unsafe {
            let ui = otoha_ui_new();
            otoha_ui_set_ghost_punct(ui, std::ptr::null(), 0);
            let p = "，".as_bytes();
            otoha_ui_set_ghost_punct(ui, p.as_ptr(), p.len());
            let mut single = sample_snapshot("今天天气不错", "", 0);
            single.candidates[0].ghost_punct = Some("。".into());
            let renderer = &mut *ui;
            renderer.update_snapshot(single, 100);
            assert!(renderer.layout.candidates[0].ghost_punct.is_some());
            let spix = renderer.render_rgba(100).expect("single line with ghost punct");
            assert!(spix.data().iter().any(|&b| b > 0));
            otoha_ui_free(ui);
        }
    }

    #[test]
    fn matrix_c99_ffi_round_trip() {
        unsafe {
            let ui = otoha_ui_new();
            assert!(!ui.is_null());

            let alt0 = [
                OtohaUiUtf8Slice {
                    ptr: "亡命".as_ptr(),
                    len: "亡命".len(),
                },
                OtohaUiUtf8Slice {
                    ptr: "王明".as_ptr(),
                    len: "王明".len(),
                },
            ];
            let chunks = [OtohaUiMatrixChunk {
                col_start: 0,
                col_end: 2,
                current_text_ptr: "网名".as_ptr(),
                current_text_len: "网名".len(),
                min_margin: 0.1,
                pinned: 0,
                explicit_pin: 0,
                alt_words: alt0.as_ptr(),
                alt_word_count: alt0.len(),
            }];
            let c0_alts = [
                OtohaUiUtf8Slice {
                    ptr: "王".as_ptr(),
                    len: "王".len(),
                },
                OtohaUiUtf8Slice {
                    ptr: "往".as_ptr(),
                    len: "往".len(),
                },
                OtohaUiUtf8Slice {
                    ptr: "望".as_ptr(),
                    len: "望".len(),
                },
                OtohaUiUtf8Slice {
                    ptr: "汪".as_ptr(),
                    len: "汪".len(),
                },
                OtohaUiUtf8Slice {
                    ptr: "亡".as_ptr(),
                    len: "亡".len(),
                },
            ];
            let char_cols = [
                OtohaUiMatrixCharCol {
                    col_idx: 0,
                    current_char_ptr: "网".as_ptr(),
                    current_char_len: "网".len(),
                    margin: 0.1,
                    pinned: 0,
                    scroll_offset: 0,
                    alt_chars: c0_alts.as_ptr(),
                    alt_char_count: c0_alts.len(),
                },
                OtohaUiMatrixCharCol {
                    col_idx: 1,
                    current_char_ptr: "名".as_ptr(),
                    current_char_len: "名".len(),
                    margin: 0.5,
                    pinned: 0,
                    scroll_offset: 0,
                    alt_chars: std::ptr::null(),
                    alt_char_count: 0,
                },
            ];
            let state = OtohaUiMatrixState {
                preedit_ptr: "wang'ming".as_ptr(),
                preedit_len: "wang'ming".len(),
                preedit_cursor: 9,
                aux_up_ptr: std::ptr::null(),
                aux_up_len: 0,
                ghost_punct_ptr: "。".as_ptr(),
                ghost_punct_len: "。".len(),
                chunks: chunks.as_ptr(),
                chunk_count: chunks.len(),
                char_cols: char_cols.as_ptr(),
                char_col_count: char_cols.len(),
                word_row_count: 2,
                visible_char_rows: 4,
                focus_zone: 1,
                focus_col_idx: 0,
                focus_row_in_zone: 0,
                low_margin_threshold: 0.35,
                visible: 1,
            };

            let mut metrics = OtohaUiFrameMetrics::default();
            let _ = otoha_ui_render_matrix(
                ui,
                &state,
                100,
                std::ptr::null_mut(),
                0,
                0,
                0,
                &mut metrics,
            );
            assert_eq!(metrics.visible, 1);
            assert!(metrics.buffer_w > 0 && metrics.buffer_h > 0);

            let mut buf = vec![0u8; (metrics.buffer_w * metrics.buffer_h * 4) as usize];
            let _ = otoha_ui_render_matrix_bgra(
                ui,
                350,
                buf.as_mut_ptr(),
                metrics.buffer_w,
                metrics.buffer_h,
                metrics.buffer_w * 4,
            );
            assert!(buf.iter().any(|&b| b > 0));

            let hit = otoha_ui_matrix_hit_test(ui, 4.0, 4.0);
            assert_eq!(hit.kind, OTOHA_UI_MATRIX_HIT_NONE);
            assert!(!otoha_ui_matrix_set_hover(ui, &hit));

            let cell_hit = OtohaUiMatrixHit {
                kind: OTOHA_UI_MATRIX_HIT_CHAR_CELL,
                chunk_idx: 0,
                col_idx: 0,
                row_in_zone: 1,
            };
            assert!(otoha_ui_matrix_set_hover(ui, &cell_hit));
            assert!(!otoha_ui_matrix_set_hover(ui, &cell_hit));

            otoha_ui_free(ui);
        }
    }

    #[test]
    fn bgra_ffi_rejects_overflow_under_stride_and_isize_max() {
        assert_eq!(validate_bgra_buffer_len(0x4000_0000, 1, 0), None);
        assert_eq!(validate_bgra_buffer_len(0x4000_0000, 1, 16), None);
        assert_eq!(validate_bgra_buffer_len(10, 1, 39), None);
        assert_eq!(validate_bgra_buffer_len(10, 1, 40), Some(40));
        assert_eq!(validate_bgra_buffer_len(u32::MAX / 4, u32::MAX, u32::MAX - 3), None);
        assert_eq!(validate_bgra_buffer_len(0x8000_0000 / 4, u32::MAX, u32::MAX), None);

        unsafe {
            let ui = otoha_ui_new();
            let mut dummy = [0u8; 64];
            assert!(!otoha_ui_render_bgra(ui, 0, dummy.as_mut_ptr(), 0x4000_0000, 1, 0));
            assert!(!otoha_ui_render_bgra(ui, 0, dummy.as_mut_ptr(), 0x4000_0000, 1, 16));
            assert!(!otoha_ui_render_matrix_bgra(ui, 0, dummy.as_mut_ptr(), 0x4000_0000, 1, 0));
            assert!(!otoha_ui_render_matrix_bgra(ui, 0, dummy.as_mut_ptr(), 0x4000_0000, 1, 16));
            assert!(!otoha_ui_render_matrix_bgra(
                ui,
                0,
                dummy.as_mut_ptr(),
                1000,
                u32::MAX,
                u32::MAX
            ));

            let col = OtohaUiMatrixCharCol {
                col_idx: 0,
                current_char_ptr: "网".as_ptr(),
                current_char_len: "网".len(),
                margin: 0.5,
                pinned: 0,
                scroll_offset: u32::MAX,
                alt_chars: std::ptr::null(),
                alt_char_count: 0,
            };
            let state = OtohaUiMatrixState {
                preedit_ptr: "wang".as_ptr(),
                preedit_len: "wang".len(),
                preedit_cursor: 4,
                aux_up_ptr: std::ptr::null(),
                aux_up_len: 0,
                ghost_punct_ptr: std::ptr::null(),
                ghost_punct_len: 0,
                chunks: std::ptr::null(),
                chunk_count: 0,
                char_cols: &col,
                char_col_count: 1,
                word_row_count: 0,
                visible_char_rows: 4,
                focus_zone: 0,
                focus_col_idx: 0,
                focus_row_in_zone: 0,
                low_margin_threshold: 0.35,
                visible: 1,
            };
            let mut metrics = OtohaUiFrameMetrics::default();
            assert!(!otoha_ui_render_matrix(
                ui,
                &state,
                0,
                dummy.as_mut_ptr(),
                0x4000_0000,
                1,
                0,
                &mut metrics
            ));
            assert_eq!(metrics.visible, 1);
            assert!(!otoha_ui_render_matrix(
                ui,
                &state,
                0,
                dummy.as_mut_ptr(),
                1000,
                u32::MAX,
                u32::MAX,
                &mut metrics
            ));
            otoha_ui_free(ui);
        }
    }

    #[test]
    fn matrix_scrolled_right_ghost_punct_fits_inside_panel_w() {
        let mut r = OtohaUiRenderer::new();
        r.set_config(RenderConfig {
            theme: ThemeMode::Dark,
            reduced_motion: true,
            font_size_px: 20.0,
            scale_factor: 1.0,
            max_logical_w: 360.0,
        });
        let count = 12usize;
        let chunks = (0..count)
            .map(|i| MatrixChunkInput {
                col_start: i,
                col_end: i + 1,
                current_text: "汉".into(),
                min_margin: 0.8,
                pinned: false,
                explicit_pin: false,
                alt_words: vec![],
            })
            .collect();
        let char_cols = (0..count)
            .map(|i| MatrixCharColInput {
                col_idx: i,
                current_char: "汉".into(),
                margin: 0.8,
                pinned: false,
                scroll_offset: 0,
                alt_chars: vec!["韩".into(), "寒".into()],
            })
            .collect();
        let snap = MatrixSnapshot {
            preedit: "han".into(),
            preedit_cursor: Some(3),
            aux_up: String::new(),
            ghost_punct: Some("。！".into()),
            chunks,
            char_cols,
            word_row_count: 0,
            visible_char_rows: 2,
            focus_zone: MatrixZone::HeaderRow0,
            focus_col_idx: count - 1,
            focus_row_in_zone: 0,
            low_margin_threshold: 0.35,
            visible: true,
        };
        r.update_matrix(snap, 0);
        let lay = r.matrix_layout();
        assert!(lay.has_left_overflow, "expected left overflow when focused on last col");
        assert!(!lay.has_right_overflow, "expected no right overflow when focused on last col");
        assert!(lay.ghost_punct.is_some(), "expected ghost punct to be laid out");
        assert!(
            lay.header_card_rect.x + lay.header_card_rect.w <= lay.panel_w,
            "header_card_rect ({} + {}) must fit within panel_w ({})",
            lay.header_card_rect.x,
            lay.header_card_rect.w,
            lay.panel_w
        );
        assert!(
            lay.char_well_rect.x + lay.char_well_rect.w <= lay.panel_w,
            "char_well_rect ({} + {}) must fit within panel_w ({})",
            lay.char_well_rect.x,
            lay.char_well_rect.w,
            lay.panel_w
        );
    }

    #[test]
    fn matrix_scroll_offset_u32_max_clamps_without_overflow() {
        let mut r = OtohaUiRenderer::new();
        r.set_config(RenderConfig {
            reduced_motion: true,
            ..RenderConfig::default()
        });
        let mut snap = sample_matrix_snapshot(MatrixZone::CharRows, 3, 0, 0, None);
        snap.char_cols[3].scroll_offset = usize::MAX;
        r.update_matrix(snap, 0);
        let lay = r.matrix_layout();
        let col3 = lay.char_cols.iter().find(|c| c.col_idx == 3).expect("col 3");
        assert!(col3.can_scroll_up);
        assert!(!col3.can_scroll_down);
        assert!(col3.cells.iter().all(|c| c.text.is_none()));

        // C99 FFI path with u32::MAX
        unsafe {
            let ui = otoha_ui_new();
            let alts = [OtohaUiUtf8Slice {
                ptr: "网".as_ptr(),
                len: "网".len(),
            }];
            let col = OtohaUiMatrixCharCol {
                col_idx: 0,
                current_char_ptr: "网".as_ptr(),
                current_char_len: "网".len(),
                margin: 0.2,
                pinned: 0,
                scroll_offset: u32::MAX,
                alt_chars: alts.as_ptr(),
                alt_char_count: alts.len(),
            };
            let state = OtohaUiMatrixState {
                preedit_ptr: "wang".as_ptr(),
                preedit_len: "wang".len(),
                preedit_cursor: 4,
                aux_up_ptr: std::ptr::null(),
                aux_up_len: 0,
                ghost_punct_ptr: std::ptr::null(),
                ghost_punct_len: 0,
                chunks: std::ptr::null(),
                chunk_count: 0,
                char_cols: &col,
                char_col_count: 1,
                word_row_count: 0,
                visible_char_rows: 3,
                focus_zone: 2,
                focus_col_idx: 0,
                focus_row_in_zone: 0,
                low_margin_threshold: 0.35,
                visible: 1,
            };
            otoha_ui_update_matrix(ui, &state, 0);
            let renderer = &*ui;
            assert_eq!(renderer.matrix_snapshot.char_cols[0].scroll_offset, 1);
            assert!(!renderer.matrix_layout().char_cols[0].can_scroll_down);
            otoha_ui_free(ui);
        }
    }

    #[test]
    fn matrix_expand_transition_clips_interior_geometry_to_animated_bounds() {
        let mut r = OtohaUiRenderer::new();
        r.set_config(RenderConfig {
            theme: ThemeMode::Dark,
            reduced_motion: false,
            font_size_px: 17.5,
            scale_factor: 1.0,
            max_logical_w: DEFAULT_MAX_LOGICAL_W,
        });
        // Start with a short single-line panel so matrix expands taller.
        r.update_snapshot(sample_snapshot("今天天气不错", "", 0), 0);
        let single_h = r.motion.panel_h.value(0);
        r.update_matrix(
            sample_matrix_snapshot(MatrixZone::CharRows, 0, 0, 0, Some("。")),
            10,
        );
        let target_h = r.matrix_layout().panel_h;
        let (anim_w, anim_h) = r.motion.matrix_panel_size(10);
        assert!(anim_h < target_h - 20.0, "expected animated height ({anim_h}) < target ({target_h}), single_h={single_h}");

        let entrance_dy = r.motion.entrance_offset_y(10);
        let pix = r.render_rgba(10).expect("expanding matrix frame");
        let panel_bottom_y = (SHADOW_TOP + entrance_dy + anim_h).ceil() as usize;
        // Shadow fades softly below the panel; there must be no sharp opaque interior card pixels
        // (panel_bg / sunken_well / border) past panel_bottom_y + 1.
        let w = pix.width() as usize;
        let h = pix.height() as usize;
        let check_y_start = (panel_bottom_y + 2).min(h);
        let panel_x_start = SHADOW_LEFT.ceil() as usize;
        let panel_x_end = (SHADOW_LEFT + anim_w).floor().min(w as f32) as usize;
        let mut max_alpha_below = 0u8;
        let mut non_shadow_rgb_count = 0usize;
        for y in check_y_start..h {
            for x in panel_x_start..panel_x_end {
                let off = (y * w + x) * 4;
                let (pr, pg, pb, pa) = (
                    pix.data()[off],
                    pix.data()[off + 1],
                    pix.data()[off + 2],
                    pix.data()[off + 3],
                );
                max_alpha_below = max_alpha_below.max(pa);
                if pr > 0 || pg > 0 || pb > 0 {
                    non_shadow_rgb_count += 1;
                }
            }
        }
        assert_eq!(
            non_shadow_rgb_count, 0,
            "unexpected unclipped non-shadow pixels below animated panel bottom (y>={check_y_start}): count={non_shadow_rgb_count}, max_alpha={max_alpha_below}"
        );
        assert!(
            max_alpha_below < 140,
            "unexpected opaque unclipped geometry below animated panel bottom (y>={check_y_start}): max alpha={max_alpha_below}"
        );
    }

    #[test]
    fn update_matrix_resets_single_line_hovered_hit() {
        let mut r = OtohaUiRenderer::new();
        r.set_config(RenderConfig {
            reduced_motion: true,
            ..RenderConfig::default()
        });
        r.update_snapshot(sample_snapshot("今天天气不错", "", 0), 0);
        assert!(r.set_hover(2));
        assert_eq!(r.hovered_hit, 2);

        r.update_matrix(sample_matrix_snapshot(MatrixZone::HeaderRow0, 0, 0, 0, None), 10);
        assert_eq!(r.hovered_hit, -1);

        r.update_snapshot(sample_snapshot("今天天气不错", "", 0), 20);
        assert_eq!(r.hovered_hit, -1);
    }

    #[test]
    fn panel_asymmetric_spring_and_pill_underdamped_bounce() {
        let mut r = OtohaUiRenderer::new();
        r.update_snapshot(sample_snapshot("今天", "", 0), 0);
        let w_short = r.layout.panel_w;
        assert_eq!(r.measure(200).needs_next_frame, 0);

        // 变宽采用更高刚度（快速撑开）且严格零过冲
        let mut s_long = sample_snapshot("今天天气确实非常晴朗舒适", "", 0);
        s_long.preedit = "jin'tian'tian'qi'que'shi'fei'chang'qing'lang'shu'shi".into();
        s_long.preedit_cursor = Some(s_long.preedit.len());
        r.update_snapshot(s_long.clone(), 300);
        let w_long = r.layout.panel_w;
        assert!(w_long > w_short + 60.0);
        let expand_frac_30 = (r.motion.panel_w.value(330) - w_short) / (w_long - w_short);
        for dt in (10..=260).step_by(10) {
            assert!(
                r.motion.panel_w.value(300 + dt) <= w_long + 0.01,
                "panel width must never overshoot at dt={dt}"
            );
        }

        // 等收敛后缩回短句：变窄采用较柔和刚度且零过冲
        assert_eq!(r.measure(700).needs_next_frame, 0);
        r.update_snapshot(sample_snapshot("今天", "", 0), 800);
        let shrink_frac_30 = (w_long - r.motion.panel_w.value(830)) / (w_long - w_short);
        assert!(
            expand_frac_30 > shrink_frac_30 + 0.10,
            "expected faster expand ({expand_frac_30:.3}) than shrink ({shrink_frac_30:.3})"
        );
        for dt in (10..=260).step_by(10) {
            assert!(
                r.motion.panel_w.value(800 + dt) >= w_short - 0.01,
                "panel shrink must never undershoot at dt={dt}"
            );
        }

        // 候选宽度随系统字体变化，按实际位移验证胶囊的回弹幅度。
        assert_eq!(r.measure(1200).needs_next_frame, 0);
        let pill_start_x = r.motion.pill_x.value(1300);
        r.update_snapshot(sample_snapshot("今天", "", 2), 1300);
        let (pill_target_x, _, _, _) = r.layout.active_pill_rect().expect("selected candidate pill");
        let pill_travel = pill_target_x - pill_start_x;
        assert!(pill_travel > 40.0);

        let mut max_overshoot = 0.0_f32;
        let mut min_accent_scale = 1.0_f32;
        for dt in (5..=220).step_by(5) {
            let x = r.motion.pill_x.value(1300 + dt);
            max_overshoot = max_overshoot.max(x - pill_target_x);
            min_accent_scale = min_accent_scale.min(r.motion.pill_accent_height_scale(1300 + dt));
        }
        let overshoot_fraction = max_overshoot / pill_travel;
        assert!(
            (0.01..0.03).contains(&overshoot_fraction),
            "expected subtle overshoot on pill switch, got {:.2}% of travel",
            overshoot_fraction * 100.0
        );
        assert!(
            min_accent_scale < 0.96,
            "expected accent bar vertical compression during horizontal glide, got {min_accent_scale:.3}"
        );
        assert!((r.motion.pill_accent_height_scale(1600) - 1.0).abs() < 1e-3);
        assert_eq!(r.measure(1600).needs_next_frame, 0);
    }

    #[test]
    fn prefix_revision_triggers_subtle_diff_glow_without_matching_tail() {
        // 1) 字数增长与同字数音节补全命中前文改写；支持多段独立高亮且过滤整句错位
        let rev_near = compute_prefix_revision("我在公园", "我在公元前").unwrap();
        assert_eq!(rev_near.active_spans().len(), 1);
        let (s, e) = rev_near.active_spans()[0];
        assert_eq!(&"我在公元前"[s..e], "元");
        assert_eq!(rev_near.dist_from_end, 1);
        assert_eq!(compute_prefix_revision("我在公园", "我在公园里"), None);
        assert_eq!(compute_prefix_revision("我园", "你元前"), None);

        let mid_dist = compute_prefix_revision("我去找网名开护", "我去找王明开会").unwrap();
        let (ms, me) = mid_dist.active_spans()[0];
        assert_eq!(&"我去找王明开会"[ms..me], "王明");
        assert_eq!(mid_dist.dist_from_end, 2);

        // 两处不连续改写（中间隔着未变动的「其实」）拆为 2 个独立段，不误伤中间字符
        let multi =
            compute_prefix_revision("这个公式其实今天非常猛列", "这个攻势其实明天非常猛烈")
                .unwrap();
        assert_eq!(multi.active_spans().len(), 2);
        let (s0, e0) = multi.active_spans()[0];
        let (s1, e1) = multi.active_spans()[1];
        assert_eq!(&"这个攻势其实明天非常猛烈"[s0..e0], "攻势");
        assert_eq!(&"这个攻势其实明天非常猛烈"[s1..e1], "明");
        assert_eq!(multi.dist_from_end, 8);

        // 2) 0ms 即时同步触发 + 按距离梯度缩放 + 同位置 280ms 防反复重燃
        let mut r = OtohaUiRenderer::new();
        let push_typing = |r: &mut OtohaUiRenderer, pre: &str, top1: &str, t: u64| {
            let mut snap = sample_snapshot(top1, "", 0);
            snap.preedit = pre.into();
            snap.preedit_cursor = Some(snap.preedit.len());
            r.update_snapshot(snap, t);
        };

        // 紧贴光标（dist == 1）：0ms 即时极淡底纹，零垂直跳动
        push_typing(&mut r, "wo'zai'gong'yuan'qia", "我在公园洽", 0);
        push_typing(&mut r, "wo'zai'gong'yuan'qian", "我在公元前", 200);
        let near_diff = r.motion.diff_anim.expect("dist=1 should trigger immediately at 0ms");
        assert_eq!(near_diff.start_ms, 200);
        assert_eq!(near_diff.lift_px, 0.0);
        assert_eq!(near_diff.glyph_alpha(230), 1.0);
        assert!(near_diff.glow_peak_mul < 0.35);

        // 远端翻盘（dist >= 4）：0ms 立刻清晰亮起「权力」，随后 280ms 内同一位置来回拉锯不重燃闪烁
        push_typing(&mut r, "ve'ge'qr'li'ru'go'de", "这个圈里如果得", 600);
        push_typing(&mut r, "ve'ge'qr'li'ru'go'de'bu", "这个权力如果得不", 680);
        let far_diff = r.motion.diff_anim.expect("far revision must trigger immediately at 0ms");
        assert_eq!(far_diff.start_ms, 680);
        let (ds, de) = far_diff.active_spans()[0];
        assert_eq!(&"这个权力如果得不"[ds..de], "权力");
        assert!(far_diff.lift_px > 2.0);
        assert!(far_diff.glow_peak_mul > near_diff.glow_peak_mul * 3.0);

        // +80ms 后同一位置「权力 -> 权利 -> 权力」拉锯：沿用首次动效不重复闪烁重启
        push_typing(&mut r, "ve'ge'qr'li'ru'go'de'bu'dc", "这个权利如果得不到", 760);
        push_typing(&mut r, "ve'ge'qr'li'ru'go'de'bu'dc'yz", "这个权力如果得不到有", 840);
        assert_eq!(
            r.motion.diff_anim.unwrap().start_ms,
            680,
            "same-span oscillation within 280ms must not re-trigger flicker"
        );
        assert_eq!(r.measure(1020).needs_next_frame, 0);
    }

    #[test]
    fn matrix_spring_momentum_scroll_slide_and_scratch_reuse() {
        let mut r = OtohaUiRenderer::new();
        r.set_config(RenderConfig {
            theme: ThemeMode::Dark,
            reduced_motion: false,
            font_size_px: 17.5,
            scale_factor: 1.0,
            max_logical_w: DEFAULT_MAX_LOGICAL_W,
        });

        // 短单行切入较宽矩阵触发展开裁切，验证离屏 Pixmap/Mask 跨帧复用零重分配
        let mut short_single = sample_snapshot("我去", "", 0);
        short_single.preedit = "wo'qu".into();
        short_single.preedit_cursor = Some(short_single.preedit.len());
        short_single.candidates.truncate(2);
        r.update_snapshot(short_single, 0);
        r.update_matrix(sample_matrix_snapshot(MatrixZone::WordRows, 3, 0, 0, None), 20);
        let _ = r.render_rgba(25).expect("expanding frame 1");
        let layer_ptr1 = r.scratch_layer.as_ref().expect("scratch_layer").data().as_ptr();
        let mask_ptr1 = r.scratch_mask.as_ref().expect("scratch_mask").data().as_ptr();
        let _ = r.render_rgba(35).expect("expanding frame 2");
        let layer_ptr2 = r.scratch_layer.as_ref().expect("scratch_layer").data().as_ptr();
        let mask_ptr2 = r.scratch_mask.as_ref().expect("scratch_mask").data().as_ptr();
        assert_eq!(layer_ptr1, layer_ptr2, "scratch_layer must be reused across frames");
        assert_eq!(mask_ptr1, mask_ptr2, "scratch_mask must be reused across frames");

        // 连续方向键切格：在途变向继承速度，且单列滚动触发纵向微滑
        r.update_matrix(sample_matrix_snapshot(MatrixZone::CharRows, 3, 0, 0, None), 300);
        let mid_v = r.motion.matrix_pill.y.velocity(325);
        assert!(mid_v.abs() > 50.0, "expected non-zero velocity mid-flight");
        r.update_matrix(sample_matrix_snapshot(MatrixZone::CharRows, 3, 1, 1, None), 325);
        assert!(
            r.motion.matrix_pill.y.velocity(325).abs() > 50.0,
            "velocity must be preserved on mid-flight retarget"
        );
        assert!(
            r.motion.matrix_col_scroll_offset_y(3, 330).abs() > 1.0,
            "column scroll should trigger subtle vertical slide"
        );
        assert_eq!(r.measure(600).needs_next_frame, 0);

        // 矩阵切回单行：从矩阵高度平滑折回而非瞬切或重走 35% 淡入
        let matrix_h = r.matrix_layout().panel_h;
        r.update_snapshot(sample_snapshot("今天天气不错", "", 0), 650);
        let single_h = r.layout.panel_h;
        assert!(matrix_h > single_h + 40.0);
        assert!(
            r.motion.panel_h.value(655) > single_h + 20.0,
            "returning from matrix should smoothly animate height from matrix_h"
        );
        assert!(
            (r.motion.entrance_alpha(650) - 1.0).abs() < 0.01,
            "returning from matrix must stay opaque without fade flash"
        );
    }

    #[test]
    fn hover_crossfade_caret_pulse_and_exit_reason_semantics() {
        let mut r = OtohaUiRenderer::new();
        r.update_snapshot(sample_snapshot("今天天气不错", "", 0), 0);
        assert!(r.motion.caret_pulse_intensity(30) > 0.2);
        assert_eq!(r.motion.caret_pulse_intensity(160), 0.0);
        assert_eq!(r.measure(200).needs_next_frame, 0);

        // 悬停 85ms 交叉淡入淡出
        assert!(r.set_hover_at(1, 300));
        assert_eq!(r.measure(330).needs_next_frame, 1);
        assert!(r.set_hover_at(2, 330));
        let overlays = r.motion.hover_overlays(350);
        assert!(overlays[0].is_some() && overlays[1].is_some(), "expected fading + active hover overlays");
        assert_eq!(r.measure(450).needs_next_frame, 0);

        // Commit 退场：65ms 轻上浮（offset_y < 0），且单次生效后自动复位为 Cancel
        r.set_next_exit_reason(ExitReason::Commit);
        r.update_snapshot(PanelSnapshot::default(), 500);
        assert!(
            r.motion.entrance_offset_y(530) < -0.1,
            "commit exit should lift slightly upward"
        );
        assert_eq!(r.measure(575).visible, 0);

        // 下一次默认 Cancel 退场：75ms 轻沉（offset_y > 0）
        r.update_snapshot(sample_snapshot("今天天气不错", "", 0), 700);
        let _ = r.measure(900);
        r.update_snapshot(PanelSnapshot::default(), 950);
        assert!(
            r.motion.entrance_offset_y(985) > 0.3,
            "cancel exit should sink slightly downward"
        );
        assert_eq!(r.measure(1035).visible, 0);
    }

    #[test]
    fn motion_tier_lite_single_line_branches() {
        let mut r = OtohaUiRenderer::new();
        assert_eq!(r.effective_motion_tier(), MotionTier::Full);
        r.set_motion_tier(MotionTier::Lite);
        assert_eq!(r.effective_motion_tier(), MotionTier::Lite);

        // 1. 首次呼出入场：85ms Decelerate（alpha 0.65 -> 1.0，offset_y +2.5px -> 0），关闭 caret_pulse
        r.update_snapshot(sample_snapshot("今天", "", 0), 1000);
        assert!((r.motion.entrance_alpha(1000) - 0.65).abs() < 1e-3);
        assert!((r.motion.entrance_offset_y(1000) - 2.5).abs() < 1e-3);
        assert_eq!(r.motion.caret_pulse_intensity(1000), 0.0);
        assert_eq!(r.motion.caret_pulse_intensity(1020), 0.0);
        assert_eq!(r.measure(1040).needs_next_frame, 1);
        assert!(r.motion.entrance_alpha(1040) > 0.65 && r.motion.entrance_alpha(1040) < 1.0);
        assert!(r.motion.entrance_offset_y(1040) > 0.0 && r.motion.entrance_offset_y(1040) < 2.5);
        assert_eq!(r.measure(1085).needs_next_frame, 0);
        assert!((r.motion.entrance_alpha(1085) - 1.0).abs() < 1e-3);
        assert!(r.motion.entrance_offset_y(1085).abs() < 1e-3);

        // 2. 面板外框宽高：跳过微缩防抖，统一高速临界阻尼 ω=72.0 ζ=1.0（零过冲且比 Full 收缩更快）
        let w_short = r.layout.panel_w;
        let mut s_long = sample_snapshot("今天天气确实非常晴朗舒适", "", 0);
        s_long.preedit = "jin'tian'tian'qi'que'shi'fei'chang'qing'lang'shu'shi".into();
        s_long.preedit_cursor = Some(s_long.preedit.len());
        r.update_snapshot(s_long, 1200);
        let w_long = r.layout.panel_w;
        assert!(w_long > w_short + 60.0);
        for dt in (5..=160).step_by(5) {
            assert!(
                r.motion.panel_w.value(1200 + dt) <= w_long + 0.01,
                "Lite 面板变宽不应过冲 (dt={dt})"
            );
        }
        assert_eq!(r.measure(1380).needs_next_frame, 0);

        // 验证微缩场景下 Lite 跳过 140ms 微缩防抖，收敛速度明显高于 Full
        let mut m_full = MotionState::default();
        let mut m_lite = MotionState::default();
        m_full.on_layout_updated(200.0, 60.0, None, None, 0.0, Some(0), Some(0), "ab", Some("一"), 0, MotionTier::Full);
        m_lite.on_layout_updated(200.0, 60.0, None, None, 0.0, Some(0), Some(0), "ab", Some("一"), 0, MotionTier::Lite);
        m_full.on_layout_updated(240.0, 60.0, None, None, 0.0, Some(0), Some(0), "abc", Some("一二"), 200, MotionTier::Full);
        m_lite.on_layout_updated(240.0, 60.0, None, None, 0.0, Some(0), Some(0), "abc", Some("一二"), 200, MotionTier::Lite);
        // 扩张后 50ms 内微缩 4px（命中 Full 微缩防抖 ω=22.0，Lite 直接走 ω=72.0）
        m_full.on_layout_updated(236.0, 60.0, None, None, 0.0, Some(0), Some(0), "abcd", Some("一二"), 250, MotionTier::Full);
        m_lite.on_layout_updated(236.0, 60.0, None, None, 0.0, Some(0), Some(0), "abcd", Some("一二"), 250, MotionTier::Lite);
        assert!(
            (m_lite.panel_w.value(280) - 236.0).abs() < (m_full.panel_w.value(280) - 236.0).abs(),
            "Lite 微缩应跳过防抖并更快收敛"
        );

        // 3. 单行焦点胶囊：高速临界阻尼 ω=64.0 ζ=1.0（保留滑动但无过冲），pill_accent_height_scale 恒为 1.0
        r.update_snapshot(sample_snapshot("今天", "", 0), 1500);
        assert_eq!(r.measure(1700).needs_next_frame, 0);
        let pill_start_x = r.motion.pill_x.value(1800);
        r.update_snapshot(sample_snapshot("今天", "", 2), 1800);
        let (pill_target_x, _, _, _) = r.layout.active_pill_rect().expect("selected pill");
        assert!(pill_target_x > pill_start_x + 40.0);
        let mid_x = r.motion.pill_x.value(1820);
        assert!(mid_x > pill_start_x && mid_x < pill_target_x, "Lite 胶囊应保留平滑滑动");
        for dt in (5..=200).step_by(5) {
            let x = r.motion.pill_x.value(1800 + dt);
            assert!(x <= pill_target_x + 0.01, "Lite 胶囊不应产生欠阻尼过冲 (dt={dt})");
            assert_eq!(
                r.motion.pill_accent_height_scale(1800 + dt),
                1.0,
                "Lite 主色竖条高度比例应恒为 1.0"
            );
        }
        assert_eq!(r.measure(2000).needs_next_frame, 0);

        // 4. 预编辑光标瞬移、关闭 caret_pulse、预编辑横滚瞬切
        r.set_config(RenderConfig {
            max_logical_w: 360.0,
            ..RenderConfig::default()
        });
        let mut s_scroll = sample_snapshot("测试超长预编辑横向滚动瞬切", "", 0);
        s_scroll.preedit = "ce'shi'chao'chang'yu'bian'ji'heng'xiang'gun'dong'shun'qie'yi'chu".into();
        s_scroll.preedit_cursor = Some(s_scroll.preedit.len());
        r.update_snapshot(s_scroll.clone(), 2100);
        let pre = r.layout.preedit_row.as_ref().expect("preedit row");
        assert!(pre.preedit_scroll_x > 0.0);
        assert!(!r.motion.caret_x.is_active(2100));
        assert!((r.motion.caret_x.value(2100) - pre.caret_x.unwrap()).abs() < 0.01);
        assert_eq!(r.motion.caret_pulse_intensity(2100), 0.0);
        assert!(!r.motion.preedit_scroll_x.is_active(2100));
        assert!((r.motion.preedit_scroll_x.value(2100) - pre.preedit_scroll_x).abs() < 0.01);

        // 5. 翻页轻滑关闭（瞬切）
        r.set_config(RenderConfig::default());
        let mut p0 = sample_snapshot("今天", "", 0);
        p0.page_index = Some(0);
        r.update_snapshot(p0, 2300);
        let _ = r.measure(2500);
        let mut p1 = sample_snapshot("昨天", "", 0);
        p1.page_index = Some(1);
        p1.has_prev_page = true;
        r.update_snapshot(p1, 2600);
        assert_eq!(r.motion.page_slide_x.value(2600), 0.0);
        assert_eq!(r.motion.page_alpha.value(2600), 1.0);
        assert!(!r.motion.page_slide_x.is_active(2600));
        assert!(!r.motion.page_alpha.is_active(2600));

        // 6. 差异字柔光与上浮关闭（同长 Tab 替换与前文纠错均不触发）
        r.update_snapshot(sample_snapshot("今天天气真不错", "", 0), 2800);
        r.update_snapshot(sample_snapshot("今天天汽真不错", "2/3", 0), 2850);
        assert!(r.motion.diff_anim.is_none());
        let mut rev0 = sample_snapshot("我在公园洽", "", 0);
        rev0.preedit = "wo'zai'gong'yuan'qia".into();
        r.update_snapshot(rev0, 2900);
        let mut rev1 = sample_snapshot("我在公元前", "", 0);
        rev1.preedit = "wo'zai'gong'yuan'qian".into();
        r.update_snapshot(rev1, 2950);
        assert!(r.motion.diff_anim.is_none());

        // 7. 鼠标悬停底纹瞬切（关闭 85ms 交叉淡入淡出）
        let _ = r.measure(3200);
        assert!(r.set_hover_at(1, 3200));
        assert!(!r.motion.hover.is_active(3200));
        assert!(r.set_hover_at(2, 3210));
        assert!(!r.motion.hover.is_active(3210));
        let ov = r.motion.hover_overlays(3210);
        assert!(ov[0].is_none(), "Lite 悬停不应保留旧项淡出通道");
        let active_ov = ov[1].expect("Lite 悬停应立即点亮新项");
        assert!((active_ov.alpha - 1.0).abs() < 1e-3);

        // 8. 退场跳过淡出直接隐藏（含 Commit 与 Cancel，以及直接调用 begin_exit）
        r.set_next_exit_reason(ExitReason::Commit);
        r.update_snapshot(PanelSnapshot::default(), 3300);
        assert_eq!(r.motion.phase, VisibilityPhase::Hidden);
        assert_eq!(r.measure(3300).visible, 0);
        assert_eq!(r.measure(3300).needs_next_frame, 0);

        let mut direct_exit = MotionState::default();
        direct_exit.on_layout_updated(200.0, 60.0, None, None, 0.0, Some(0), Some(0), "a", Some("啊"), 0, MotionTier::Full);
        direct_exit.begin_exit(200, MotionTier::Lite, ExitReason::Cancel);
        assert_eq!(direct_exit.phase, VisibilityPhase::Hidden);
    }

    #[test]
    fn motion_tier_lite_matrix_branches() {
        let mut r = OtohaUiRenderer::new();
        r.set_motion_tier(MotionTier::Lite);

        // 1. 直接展开矩阵：缩短至 100ms（alpha 0.65 -> 1.0，offset_y +2.5px -> 0）
        r.update_matrix(sample_matrix_snapshot(MatrixZone::WordRows, 3, 0, 0, None), 0);
        assert!((r.motion.entrance_alpha(0) - 0.65).abs() < 1e-3);
        assert!((r.motion.entrance_offset_y(0) - 2.5).abs() < 1e-3);
        assert_eq!(r.measure(50).needs_next_frame, 1);
        assert_eq!(r.measure(100).needs_next_frame, 0);

        // 2. 2D 高亮胶囊统一高速临界阻尼 ω=68.0 ζ=1.0（平滑滑移但零过冲）
        let wide_rect = r.matrix_layout().active_pill_rect.expect("wide pill");
        r.update_matrix(sample_matrix_snapshot(MatrixZone::CharRows, 3, 0, 0, None), 200);
        let narrow_rect = r.matrix_layout().active_pill_rect.expect("narrow pill");
        let mid = r.motion.matrix_pill_rect(220).expect("mid pill");
        assert!(mid.1 > wide_rect.1 && mid.1 < narrow_rect.1);
        for dt in (5..=200).step_by(5) {
            let cur = r.motion.matrix_pill_rect(200 + dt).expect("pill");
            assert!(cur.1 <= narrow_rect.1 + 0.01, "Lite 2D 胶囊 y 不应过冲 (dt={dt})");
            assert!(cur.2 >= narrow_rect.2 - 0.01, "Lite 2D 胶囊 w 不应过冲 (dt={dt})");
        }
        assert_eq!(r.measure(400).needs_next_frame, 0);

        // 3. 单列纵向滚动轻滑关闭（瞬切）
        r.update_matrix(sample_matrix_snapshot(MatrixZone::CharRows, 3, 1, 1, None), 500);
        assert!(r.motion.matrix_col_scroll_slide.is_none());
        assert_eq!(r.motion.matrix_col_scroll_offset_y(3, 505), 0.0);

        // 4. 超长句视口横移轻滑关闭（瞬切）
        r.set_config(RenderConfig {
            max_logical_w: 420.0,
            ..RenderConfig::default()
        });
        let make_long_matrix = |focus_col: usize| -> MatrixSnapshot {
            let n = 20usize;
            MatrixSnapshot {
                preedit: "ce'shi".repeat(10),
                preedit_cursor: Some(60),
                chunks: (0..n / 2)
                    .map(|i| MatrixChunkInput {
                        col_start: i * 2,
                        col_end: i * 2 + 2,
                        current_text: "测试".into(),
                        min_margin: 1.0,
                        pinned: false,
                        explicit_pin: false,
                        alt_words: vec!["策士".into()],
                    })
                    .collect(),
                char_cols: (0..n)
                    .map(|i| MatrixCharColInput {
                        col_idx: i,
                        current_char: "测".into(),
                        margin: 1.0,
                        pinned: false,
                        scroll_offset: 0,
                        alt_chars: vec!["策".into()],
                    })
                    .collect(),
                word_row_count: 1,
                visible_char_rows: 4,
                focus_zone: MatrixZone::CharRows,
                focus_col_idx: focus_col,
                focus_row_in_zone: 0,
                low_margin_threshold: 0.35,
                visible: true,
                ..MatrixSnapshot::default()
            }
        };
        r.update_matrix(make_long_matrix(0), 700);
        let vis0 = r.matrix_layout().vis_col_start;
        r.update_matrix(make_long_matrix(18), 750);
        assert_ne!(r.matrix_layout().vis_col_start, vis0);
        assert_eq!(r.motion.matrix_viewport_slide_x.value(750), 0.0);
        assert!(!r.motion.matrix_viewport_slide_x.is_active(750));

        // 5. 矩阵悬停瞬切
        assert!(r.matrix_set_hover_at(
            MatrixHit::CharCell {
                col_idx: 18,
                row_in_zone: 0,
            },
            800
        ));
        assert!(!r.motion.hover.is_active(800));

        // 6. 矩阵退场直接隐藏（跳过 90ms 淡出）
        r.update_matrix(MatrixSnapshot::default(), 900);
        assert_eq!(r.motion.phase, VisibilityPhase::Hidden);
        assert_eq!(r.measure(900).visible, 0);
        assert_eq!(r.measure(900).needs_next_frame, 0);

        let mut direct_exit = MotionState::default();
        direct_exit.on_matrix_updated(300.0, 220.0, None, None, 0.0, 0, &[], 0, MotionTier::Full);
        direct_exit.begin_matrix_exit(250, MotionTier::Lite, ExitReason::Cancel);
        assert_eq!(direct_exit.phase, VisibilityPhase::Hidden);
    }

    #[test]
    fn motion_tier_reduced_cleanup_config_priority_and_c99_ffi() {
        // 验证 re-export 与 repr(u8) 数值
        assert_eq!(MotionTier::default(), MotionTier::Full);
        assert_eq!(MotionTier::Full as u8, 0);
        assert_eq!(MotionTier::Lite as u8, 1);
        assert_eq!(MotionTier::Reduced as u8, 2);

        let mut r = OtohaUiRenderer::new();

        // 1. Reduced 档位：单行与矩阵全部直接落位且无后续补间帧
        r.set_motion_tier(MotionTier::Reduced);
        r.update_snapshot(sample_snapshot("今天天气真不错", "", 0), 0);
        assert_eq!(r.measure(0).visible, 1);
        assert_eq!(r.measure(0).needs_next_frame, 0);
        assert!((r.motion.entrance_alpha(0) - 1.0).abs() < 1e-3);
        assert_eq!(r.motion.entrance_offset_y(0), 0.0);
        assert_eq!(r.motion.caret_pulse_intensity(0), 0.0);
        assert_eq!(r.motion.pill_accent_height_scale(0), 1.0);

        r.update_snapshot(sample_snapshot("今天天汽真不错", "2/3", 2), 50);
        assert_eq!(r.measure(50).needs_next_frame, 0);
        assert!(r.motion.diff_anim.is_none());

        r.update_matrix(sample_matrix_snapshot(MatrixZone::WordRows, 3, 0, 0, None), 100);
        assert_eq!(r.measure(100).needs_next_frame, 0);
        r.update_matrix(sample_matrix_snapshot(MatrixZone::CharRows, 3, 1, 1, None), 120);
        assert_eq!(r.measure(120).needs_next_frame, 0);
        r.update_matrix(MatrixSnapshot::default(), 150);
        assert_eq!(r.measure(150).visible, 0);

        // 2. 运行时从 Full 切到 Reduced：立即清理悬停交叉淡入淡出与单行/矩阵退出态
        r.set_motion_tier(MotionTier::Full);
        r.update_snapshot(sample_snapshot("今天天气真不错", "", 0), 200);
        assert!(r.set_hover_at(1, 220));
        assert!(r.set_hover_at(2, 230));
        assert!(r.motion.hover.is_active(235));
        r.set_motion_tier(MotionTier::Reduced);
        assert_eq!(r.hovered_hit, -1);
        assert!(!r.motion.hover.is_active(235));
        assert!(r.motion.hover_overlays(235).iter().all(Option::is_none));
        assert_eq!(r.measure(235).needs_next_frame, 0);

        // 单行退场途中切到 Reduced：立即收敛为隐藏
        r.set_motion_tier(MotionTier::Full);
        r.update_snapshot(sample_snapshot("今天", "", 0), 300);
        let _ = r.measure(500);
        r.update_snapshot(PanelSnapshot::default(), 520);
        assert_eq!(r.motion.phase, VisibilityPhase::Exiting);
        assert_eq!(r.measure(540).visible, 1);
        r.set_motion_tier(MotionTier::Reduced);
        assert_eq!(r.motion.phase, VisibilityPhase::Hidden);
        assert_eq!(r.measure(540).visible, 0);

        // 矩阵退场途中切到 Reduced：立即收敛为隐藏并复位模式
        r.set_motion_tier(MotionTier::Full);
        r.update_matrix(sample_matrix_snapshot(MatrixZone::HeaderRow0, 0, 0, 0, None), 600);
        let _ = r.measure(850);
        r.update_matrix(MatrixSnapshot::default(), 900);
        assert_eq!(r.motion.phase, VisibilityPhase::Exiting);
        r.set_motion_tier(MotionTier::Reduced);
        assert_eq!(r.motion.phase, VisibilityPhase::Hidden);
        assert_eq!(r.mode, ActiveMode::SingleLine);
        assert_eq!(r.measure(920).visible, 0);

        // 3. config.reduced_motion == true 优先级高于 motion_tier（Full / Lite 均降为 Reduced），
        //    且生效档位始终维持 Reduced 时，外部电源变化切换 motion_tier 不应误清空悬停或无故标脏
        r.set_motion_tier(MotionTier::Full);
        r.set_config(RenderConfig {
            reduced_motion: true,
            ..RenderConfig::default()
        });
        assert_eq!(r.effective_motion_tier(), MotionTier::Reduced);
        r.update_snapshot(sample_snapshot("优先级测试", "", 0), 1000);
        assert_eq!(r.measure(1000).needs_next_frame, 0);
        assert!(!r.layout_dirty);
        assert!(r.set_hover_at(1, 1010));
        assert_eq!(r.hovered_hit, 1);
        assert!(r.motion.hover_overlays(1010)[1].is_some());
        r.set_motion_tier(MotionTier::Lite);
        assert_eq!(r.effective_motion_tier(), MotionTier::Reduced);
        assert_eq!(r.hovered_hit, 1, "生效档位维持 Reduced 时不应清空当前悬停");
        assert!(r.motion.hover_overlays(1010)[1].is_some());
        assert!(!r.layout_dirty, "生效档位未变化时不应无故标脏重排");
        r.set_motion_tier(MotionTier::Full);
        assert_eq!(r.hovered_hit, 1);
        assert!(!r.layout_dirty);
        r.set_motion_tier(MotionTier::Lite);
        assert_eq!(r.measure(1020).needs_next_frame, 0);
        // 关闭 config.reduced_motion 后恢复先前设置的 Lite 档位
        r.set_config(RenderConfig {
            reduced_motion: false,
            ..RenderConfig::default()
        });
        assert_eq!(r.effective_motion_tier(), MotionTier::Lite);

        // 3.5 HoverTransition 在 Full 档位移出淡出途中，以 Lite/Reduced 传入 None 时应清理残留淡出通道
        let mut hover = crate::motion::HoverTransition::default();
        let rect = LogicalRect {
            x: 10.0,
            y: 10.0,
            w: 60.0,
            h: 28.0,
        };
        hover.set_target(Some(rect), 0, MotionTier::Full);
        hover.set_target(None, 50, MotionTier::Full);
        assert!(hover.is_active(60));
        assert!(hover.overlays(60)[0].is_some());
        hover.set_target(None, 60, MotionTier::Lite);
        assert!(!hover.is_active(60));
        assert!(hover.overlays(60).iter().all(Option::is_none));

        hover.set_target(Some(rect), 100, MotionTier::Full);
        hover.set_target(None, 150, MotionTier::Full);
        assert!(hover.is_active(160));
        hover.set_target(None, 160, MotionTier::Reduced);
        assert!(!hover.is_active(160));
        assert!(hover.overlays(160).iter().all(Option::is_none));

        // 4. C99 ABI otoha_ui_set_motion_tier 映射与 NULL 安全
        unsafe {
            otoha_ui_set_motion_tier(std::ptr::null_mut(), 1);
            let ui = otoha_ui_new();
            assert_eq!((&*ui).effective_motion_tier(), MotionTier::Full);
            otoha_ui_set_motion_tier(ui, 1);
            assert_eq!((&*ui).effective_motion_tier(), MotionTier::Lite);
            otoha_ui_set_motion_tier(ui, 2);
            assert_eq!((&*ui).effective_motion_tier(), MotionTier::Reduced);
            otoha_ui_set_motion_tier(ui, 0);
            assert_eq!((&*ui).effective_motion_tier(), MotionTier::Full);
            otoha_ui_set_motion_tier(ui, 99);
            assert_eq!((&*ui).effective_motion_tier(), MotionTier::Full);
            otoha_ui_free(ui);
        }
    }
}
