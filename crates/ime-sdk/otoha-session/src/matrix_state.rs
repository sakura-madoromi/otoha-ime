//! 二维多粒度词组修订矩阵状态、游标几何导航与「锁左刷右」钉选逻辑（纯 `std`、零 IO、零外部依赖）。
//!
//! 许可证：GPL-3.0-or-later

use crate::session_fsm::zeroize_string;

/// 下半区单字分裂区固定可视行数。
pub const VISIBLE_CHAR_ROWS: usize = 4;

/// 二维矩阵纵向分区（与 C 头文件 `OtohaMatrixZone` 严格一致）。
#[repr(u8)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum MatrixZone {
    #[default]
    HeaderRow0 = 0,
    WordRows = 1,
    CharRows = 2,
}

impl MatrixZone {
    pub fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::HeaderRow0),
            1 => Some(Self::WordRows),
            2 => Some(Self::CharRows),
            _ => None,
        }
    }
}

/// 展开二维修订矩阵的触发快捷键（与 C 头文件 `OtohaMatrixTriggerKey` 严格一致）。
///
/// 说明：
/// - `Tab` / `ShiftTab` 被用户显式选作矩阵触发键时，优先于 `FsmCycleKey::Tab` 整句轮换。
/// - `Down` 在横排候选条（`horizontal_nav == true`）下展开矩阵；在竖排候选条（`horizontal_nav == false`）
///   下让位于候选上下导航，避免静默遮蔽竖排翻选。
#[repr(u8)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum MatrixTriggerKey {
    #[default]
    CtrlDown = 0,
    Tab = 1,
    Down = 2,
    ShiftTab = 3,
    Off = 255,
}

impl MatrixTriggerKey {
    pub fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::CtrlDown,
            1 => Self::Tab,
            2 => Self::Down,
            3 => Self::ShiftTab,
            _ => Self::Off,
        }
    }
}

/// 二维矩阵确认单元格后的重预测模式（与 C 头文件 `OtohaMatrixRepredictMode` 严格一致）。
#[repr(u8)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum MatrixRepredictMode {
    #[default]
    LockLeftAuto = 0,
    Explicit = 1,
}

impl MatrixRepredictMode {
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Explicit,
            _ => Self::LockLeftAuto,
        }
    }
}

/// 预留：自动断句加标点上屏触发热键（与 C 头文件 `OtohaAutoPunctCommitKey` 严格一致）。
#[repr(u8)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum AutoPunctCommitKey {
    #[default]
    CtrlEnter = 0,
    ShiftSpace = 1,
    Off = 255,
}

impl AutoPunctCommitKey {
    pub fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::CtrlEnter,
            1 => Self::ShiftSpace,
            _ => Self::Off,
        }
    }
}

/// 二维矩阵与自动标点热键配置（与 C 头文件 `OtohaMatrixConfig` 保持 POD 布局一致）。
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MatrixConfig {
    pub chunk_grid_enabled: bool,
    pub chunk_grid_trigger_key: MatrixTriggerKey,
    pub chunk_repredict_mode: MatrixRepredictMode,
    pub auto_punct_enabled: bool,
    pub auto_punct_commit_key: AutoPunctCommitKey,
}

impl Default for MatrixConfig {
    fn default() -> Self {
        Self {
            chunk_grid_enabled: true,
            chunk_grid_trigger_key: MatrixTriggerKey::CtrlDown,
            chunk_repredict_mode: MatrixRepredictMode::LockLeftAuto,
            auto_punct_enabled: false,
            auto_punct_commit_key: AutoPunctCommitKey::CtrlEnter,
        }
    }
}

/// 用户锁定的词或单字约束（按 `raw` 相对 `seg_start` 的字节区间对齐）。
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct PinnedChunkSpan {
    pub rel_start: usize,
    pub rel_end: usize,
    pub text: String,
    pub explicit_pin: bool,
}

impl PinnedChunkSpan {
    pub(crate) fn wipe(&mut self) {
        zeroize_string(&mut self.text);
        self.rel_start = 0;
        self.rel_end = 0;
        self.explicit_pin = false;
    }
}

/// 二维矩阵上半区词块列簇。
#[derive(Debug, Default, Clone, PartialEq)]
pub struct MatrixWordChunk {
    pub col_start: usize,
    pub col_end: usize,
    pub rel_start: usize,
    pub rel_end: usize,
    pub current_text: String,
    pub min_margin: f32,
    pub pinned: bool,
    pub explicit_pin: bool,
    pub alt_words: Vec<String>,
}

impl MatrixWordChunk {
    pub(crate) fn wipe(&mut self) {
        zeroize_string(&mut self.current_text);
        for w in &mut self.alt_words {
            zeroize_string(w);
        }
        self.alt_words.clear();
        self.col_start = 0;
        self.col_end = 0;
        self.rel_start = 0;
        self.rel_end = 0;
        self.min_margin = 0.0;
        self.pinned = false;
        self.explicit_pin = false;
    }
}

/// 二维矩阵下半区单个音节窄列。
#[derive(Debug, Default, Clone, PartialEq)]
pub struct MatrixCharColumn {
    pub col_idx: usize,
    pub rel_start: usize,
    pub rel_end: usize,
    pub current_char: String,
    pub margin: f32,
    pub pinned: bool,
    pub alt_chars: Vec<String>,
}

impl MatrixCharColumn {
    pub(crate) fn wipe(&mut self) {
        zeroize_string(&mut self.current_char);
        for ch in &mut self.alt_chars {
            zeroize_string(ch);
        }
        self.alt_chars.clear();
        self.col_idx = 0;
        self.rel_start = 0;
        self.rel_end = 0;
        self.margin = 0.0;
        self.pinned = false;
    }
}

/// 完整二维多粒度候选矩阵载荷。
#[derive(Debug, Default, Clone, PartialEq)]
pub struct ComposeMatrixPayload {
    pub word_row_count: usize,
    pub word_chunks: Vec<MatrixWordChunk>,
    pub char_columns: Vec<MatrixCharColumn>,
    /// `(zone: 0=HeaderRow0, 1=WordRows, 2=CharRows, col_idx, row_in_zone)`
    pub initial_focus: (u8, usize, usize),
}

impl ComposeMatrixPayload {
    pub(crate) fn wipe(&mut self) {
        for c in &mut self.word_chunks {
            c.wipe();
        }
        self.word_chunks.clear();
        for c in &mut self.char_columns {
            c.wipe();
        }
        self.char_columns.clear();
        self.word_row_count = 0;
        self.initial_focus = (0, 0, 0);
    }

    pub fn row0_text(&self) -> String {
        if !self.word_chunks.is_empty() {
            let mut out = String::new();
            for chunk in &self.word_chunks {
                out.push_str(&chunk.current_text);
            }
            return out;
        }
        let mut out = String::new();
        for col in &self.char_columns {
            out.push_str(&col.current_char);
        }
        out
    }
}

/// 确认矩阵单元格后的动作结果。
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct MatrixConfirmResult {
    pub changed: bool,
    pub need_compose: bool,
    pub text_changed: bool,
}

/// 会话级二维矩阵交互状态。
#[derive(Debug, Default, Clone)]
pub struct MatrixUiState {
    pub active: bool,
    pub zone: MatrixZone,
    /// 当前锚定的音节列 `0..M`（跨分区垂直切换时精确记忆）。
    pub col_idx: usize,
    pub row_in_zone: usize,
    /// 每列独立的单字区滚动偏移（`len == M`）。
    pub char_col_scroll: Vec<usize>,
    pub pinned_spans: Vec<PinnedChunkSpan>,
    pub matrix: Option<ComposeMatrixPayload>,
    pub used_in_session: bool,
    pub want_matrix: bool,
    pub stale: bool,
    /// 用户是否执行了未触发后端重预测的本地静态替换（`Shift+Enter` 或 `Explicit` 模式）。
    pub dirty_static_edit: bool,
    /// 用户是否在 `LockLeftAuto` 模式下发起了本地修改且尚未收到后端新矩阵载荷。
    pub want_matrix_repredict: bool,
}

impl MatrixUiState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.active = false;
        self.zone = MatrixZone::HeaderRow0;
        self.col_idx = 0;
        self.row_in_zone = 0;
        self.char_col_scroll.clear();
        for p in &mut self.pinned_spans {
            p.wipe();
        }
        self.pinned_spans.clear();
        if let Some(ref mut m) = self.matrix {
            m.wipe();
        }
        self.matrix = None;
        self.used_in_session = false;
        self.want_matrix = false;
        self.stale = false;
        self.dirty_static_edit = false;
        self.want_matrix_repredict = false;
    }

    pub fn chunk_count(&self) -> usize {
        self.matrix.as_ref().map_or(0, |m| m.word_chunks.len())
    }

    pub fn col_count(&self) -> usize {
        self.matrix.as_ref().map_or(0, |m| m.char_columns.len())
    }

    pub fn word_row_count(&self) -> usize {
        self.matrix.as_ref().map_or(0, |m| m.word_row_count)
    }

    pub fn col_scroll(&self, col_idx: usize) -> usize {
        self.char_col_scroll.get(col_idx).copied().unwrap_or(0)
    }

    /// 接收新的二维矩阵载荷，重置全部列滚动偏移并将游标落到 `initial_focus`。
    pub fn apply_payload(&mut self, payload: ComposeMatrixPayload) {
        let m = payload.char_columns.len();
        self.char_col_scroll = vec![0; m];
        let focus = payload.initial_focus;
        if let Some(ref mut old) = self.matrix {
            old.wipe();
        }
        self.matrix = Some(payload);
        self.want_matrix = false;
        self.stale = false;
        self.dirty_static_edit = false;
        self.want_matrix_repredict = false;
        self.snap_focus(focus);
        self.sync_pin_flags_from_spans();
    }

    /// 展开矩阵；返回 `true` 表示当前无有效矩阵或已过期，需要向后端发起 `want_matrix = true` 请求。
    pub fn enter(&mut self) -> bool {
        self.active = true;
        self.used_in_session = true;
        let need_fetch = self.matrix.is_none() || self.stale;
        if need_fetch {
            self.want_matrix = true;
            true
        } else {
            self.want_matrix = false;
            if let Some(ref payload) = self.matrix {
                let m = payload.char_columns.len();
                let focus = payload.initial_focus;
                self.char_col_scroll = vec![0; m];
                self.snap_focus(focus);
            }
            false
        }
    }

    /// 仅收起矩阵视图回到单行候选条，不丢失 `raw` 与 `pinned_spans`。
    pub fn collapse(&mut self) {
        self.active = false;
        self.want_matrix = false;
    }

    /// 按 `seg_start` 相对字节位置裁剪受编辑影响的 `pinned_spans`（保留编辑点左侧未受波及的锁）。
    pub fn prune_pins_from_rel_byte(&mut self, rel_edit_start: usize) {
        let mut i = 0;
        while i < self.pinned_spans.len() {
            if self.pinned_spans[i].rel_end > rel_edit_start {
                let mut removed = self.pinned_spans.remove(i);
                removed.wipe();
            } else {
                i += 1;
            }
        }
        self.stale = true;
        self.want_matrix = false;
    }

    /// `seg_start` 前移 `delta` 字节后，丢弃重叠或更靠前的锁，并将幸存锁区间整体左移 `delta`；同时将当前矩阵载荷标记为过期。
    pub fn rebase_pins_by_delta(&mut self, delta: usize) {
        if delta > 0 {
            let mut next = Vec::with_capacity(self.pinned_spans.len());
            for mut p in self.pinned_spans.drain(..) {
                if p.rel_start >= delta && p.rel_end > p.rel_start {
                    p.rel_start -= delta;
                    p.rel_end -= delta;
                    next.push(p);
                } else {
                    p.wipe();
                }
            }
            self.pinned_spans = next;
        }
        self.stale = true;
        self.want_matrix = false;
        self.dirty_static_edit = false;
        self.want_matrix_repredict = false;
    }

    /// 清空全部 `pinned_spans`（例如退格跨越 `seg_start` 弹出已确认前置段时）。
    pub fn clear_pins(&mut self) {
        for p in &mut self.pinned_spans {
            p.wipe();
        }
        self.pinned_spans.clear();
        self.stale = true;
        self.want_matrix = false;
    }

    /// 将游标吸附到指定 `(zone, col_idx, row_in_zone)` 并做合法越界夹紧。
    pub fn snap_focus(&mut self, focus: (u8, usize, usize)) {
        let Some(ref payload) = self.matrix else {
            self.zone = MatrixZone::HeaderRow0;
            self.col_idx = 0;
            self.row_in_zone = 0;
            return;
        };
        let col_count = payload.char_columns.len();
        if col_count == 0 {
            self.zone = MatrixZone::HeaderRow0;
            self.col_idx = 0;
            self.row_in_zone = 0;
            return;
        }
        let col = focus.1.min(col_count - 1);
        self.col_idx = col;
        let requested_zone = MatrixZone::from_u8(focus.0).unwrap_or(MatrixZone::HeaderRow0);
        match requested_zone {
            MatrixZone::HeaderRow0 => {
                self.zone = MatrixZone::HeaderRow0;
                self.row_in_zone = 0;
            }
            MatrixZone::WordRows => {
                if let Some(ci) = chunk_idx_for_col(&payload.word_chunks, col)
                    && !payload.word_chunks[ci].alt_words.is_empty()
                {
                    let len = payload.word_chunks[ci].alt_words.len();
                    self.zone = MatrixZone::WordRows;
                    self.row_in_zone = focus.2.min(len - 1);
                } else {
                    self.zone = MatrixZone::CharRows;
                    let vis = visible_char_len(&payload.char_columns[col], self.col_scroll(col));
                    self.row_in_zone = if vis == 0 { 0 } else { focus.2.min(vis - 1) };
                }
            }
            MatrixZone::CharRows => {
                self.zone = MatrixZone::CharRows;
                let vis = visible_char_len(&payload.char_columns[col], self.col_scroll(col));
                self.row_in_zone = if vis == 0 { 0 } else { focus.2.min(vis - 1) };
            }
        }
    }

    pub fn move_left(&mut self) -> bool {
        let Some(ref payload) = self.matrix else {
            return false;
        };
        let col_count = payload.char_columns.len();
        if col_count == 0 {
            return false;
        }
        let prev = (self.zone, self.col_idx, self.row_in_zone);
        match self.zone {
            MatrixZone::HeaderRow0 => {
                if let Some(ci) = chunk_idx_for_col(&payload.word_chunks, self.col_idx)
                    && ci > 0
                {
                    self.col_idx = payload.word_chunks[ci - 1].col_start.min(col_count - 1);
                    self.row_in_zone = 0;
                }
            }
            MatrixZone::WordRows => {
                if let Some(ci) = chunk_idx_for_col(&payload.word_chunks, self.col_idx)
                    && ci > 0
                {
                    let target = &payload.word_chunks[ci - 1];
                    self.col_idx = target.col_start.min(col_count - 1);
                    if target.alt_words.is_empty() {
                        self.zone = MatrixZone::CharRows;
                        self.row_in_zone = 0;
                    } else {
                        self.row_in_zone = self.row_in_zone.min(target.alt_words.len() - 1);
                    }
                }
            }
            MatrixZone::CharRows => {
                let target_col = self.col_idx.saturating_sub(1);
                self.col_idx = target_col;
                let vis =
                    visible_char_len(&payload.char_columns[target_col], self.col_scroll(target_col));
                self.row_in_zone = if vis == 0 {
                    0
                } else {
                    self.row_in_zone.min(vis - 1)
                };
            }
        }
        prev != (self.zone, self.col_idx, self.row_in_zone)
    }

    pub fn move_right(&mut self) -> bool {
        let Some(ref payload) = self.matrix else {
            return false;
        };
        let col_count = payload.char_columns.len();
        if col_count == 0 {
            return false;
        }
        let prev = (self.zone, self.col_idx, self.row_in_zone);
        match self.zone {
            MatrixZone::HeaderRow0 => {
                if let Some(ci) = chunk_idx_for_col(&payload.word_chunks, self.col_idx)
                    && ci + 1 < payload.word_chunks.len()
                {
                    self.col_idx = payload.word_chunks[ci + 1].col_start.min(col_count - 1);
                    self.row_in_zone = 0;
                }
            }
            MatrixZone::WordRows => {
                if let Some(ci) = chunk_idx_for_col(&payload.word_chunks, self.col_idx)
                    && ci + 1 < payload.word_chunks.len()
                {
                    let target = &payload.word_chunks[ci + 1];
                    self.col_idx = target.col_start.min(col_count - 1);
                    if target.alt_words.is_empty() {
                        self.zone = MatrixZone::CharRows;
                        self.row_in_zone = 0;
                    } else {
                        self.row_in_zone = self.row_in_zone.min(target.alt_words.len() - 1);
                    }
                }
            }
            MatrixZone::CharRows => {
                let target_col = (self.col_idx + 1).min(col_count - 1);
                self.col_idx = target_col;
                let vis =
                    visible_char_len(&payload.char_columns[target_col], self.col_scroll(target_col));
                self.row_in_zone = if vis == 0 {
                    0
                } else {
                    self.row_in_zone.min(vis - 1)
                };
            }
        }
        prev != (self.zone, self.col_idx, self.row_in_zone)
    }

    pub fn move_up(&mut self) -> bool {
        let Some(ref payload) = self.matrix else {
            return false;
        };
        let col_count = payload.char_columns.len();
        if col_count == 0 {
            return false;
        }
        let col = self.col_idx.min(col_count - 1);
        self.col_idx = col;
        let prev = (self.zone, self.col_idx, self.row_in_zone, self.col_scroll(col));
        match self.zone {
            MatrixZone::HeaderRow0 => {}
            MatrixZone::WordRows => {
                if self.row_in_zone > 0 {
                    self.row_in_zone -= 1;
                } else {
                    self.zone = MatrixZone::HeaderRow0;
                    self.row_in_zone = 0;
                }
            }
            MatrixZone::CharRows => {
                if self.row_in_zone > 0 {
                    self.row_in_zone -= 1;
                } else if self.col_scroll(col) > 0 {
                    if col < self.char_col_scroll.len() {
                        self.char_col_scroll[col] -= 1;
                    }
                } else if let Some(ci) = chunk_idx_for_col(&payload.word_chunks, col)
                    && !payload.word_chunks[ci].alt_words.is_empty()
                {
                    self.zone = MatrixZone::WordRows;
                    self.row_in_zone = payload.word_chunks[ci].alt_words.len() - 1;
                } else {
                    self.zone = MatrixZone::HeaderRow0;
                    self.row_in_zone = 0;
                }
            }
        }
        prev != (self.zone, self.col_idx, self.row_in_zone, self.col_scroll(col))
    }

    pub fn move_down(&mut self) -> bool {
        let Some(ref payload) = self.matrix else {
            return false;
        };
        let col_count = payload.char_columns.len();
        if col_count == 0 {
            return false;
        }
        let col = self.col_idx.min(col_count - 1);
        self.col_idx = col;
        let prev = (self.zone, self.col_idx, self.row_in_zone, self.col_scroll(col));
        match self.zone {
            MatrixZone::HeaderRow0 => {
                if let Some(ci) = chunk_idx_for_col(&payload.word_chunks, col)
                    && !payload.word_chunks[ci].alt_words.is_empty()
                {
                    self.zone = MatrixZone::WordRows;
                    self.row_in_zone = 0;
                } else {
                    self.zone = MatrixZone::CharRows;
                    self.row_in_zone = 0;
                }
            }
            MatrixZone::WordRows => {
                if let Some(ci) = chunk_idx_for_col(&payload.word_chunks, col)
                    && self.row_in_zone + 1 < payload.word_chunks[ci].alt_words.len()
                {
                    self.row_in_zone += 1;
                } else {
                    self.zone = MatrixZone::CharRows;
                    self.row_in_zone = 0;
                }
            }
            MatrixZone::CharRows => {
                let char_col = &payload.char_columns[col];
                let scroll = self.col_scroll(col);
                let vis = visible_char_len(char_col, scroll);
                if self.row_in_zone + 1 < vis {
                    self.row_in_zone += 1;
                } else if scroll + VISIBLE_CHAR_ROWS < char_col.alt_chars.len() {
                    if self.char_col_scroll.len() < col_count {
                        self.char_col_scroll.resize(col_count, 0);
                    }
                    self.char_col_scroll[col] = scroll + 1;
                    self.row_in_zone = VISIBLE_CHAR_ROWS - 1;
                }
            }
        }
        prev != (self.zone, self.col_idx, self.row_in_zone, self.col_scroll(col))
    }

    pub fn move_home(&mut self) -> bool {
        let Some(ref payload) = self.matrix else {
            return false;
        };
        if payload.char_columns.is_empty() {
            return false;
        }
        let prev = (self.zone, self.col_idx, self.row_in_zone);
        self.col_idx = 0;
        match self.zone {
            MatrixZone::HeaderRow0 => self.row_in_zone = 0,
            MatrixZone::WordRows => {
                if let Some(ci) = chunk_idx_for_col(&payload.word_chunks, 0)
                    && !payload.word_chunks[ci].alt_words.is_empty()
                {
                    self.row_in_zone = self.row_in_zone.min(payload.word_chunks[ci].alt_words.len() - 1);
                } else {
                    self.zone = MatrixZone::CharRows;
                    self.row_in_zone = 0;
                }
            }
            MatrixZone::CharRows => {
                let vis = visible_char_len(&payload.char_columns[0], self.col_scroll(0));
                self.row_in_zone = if vis == 0 {
                    0
                } else {
                    self.row_in_zone.min(vis - 1)
                };
            }
        }
        prev != (self.zone, self.col_idx, self.row_in_zone)
    }

    pub fn move_end(&mut self) -> bool {
        let Some(ref payload) = self.matrix else {
            return false;
        };
        let col_count = payload.char_columns.len();
        if col_count == 0 {
            return false;
        }
        let prev = (self.zone, self.col_idx, self.row_in_zone);
        match self.zone {
            MatrixZone::HeaderRow0 => {
                self.col_idx = payload
                    .word_chunks
                    .last()
                    .map_or(col_count - 1, |c| c.col_start.min(col_count - 1));
                self.row_in_zone = 0;
            }
            MatrixZone::WordRows => {
                if let Some(last) = payload.word_chunks.last() {
                    self.col_idx = last.col_start.min(col_count - 1);
                    if last.alt_words.is_empty() {
                        self.zone = MatrixZone::CharRows;
                        self.row_in_zone = 0;
                    } else {
                        self.row_in_zone = self.row_in_zone.min(last.alt_words.len() - 1);
                    }
                }
            }
            MatrixZone::CharRows => {
                let last_col = col_count - 1;
                self.col_idx = last_col;
                let vis =
                    visible_char_len(&payload.char_columns[last_col], self.col_scroll(last_col));
                self.row_in_zone = if vis == 0 {
                    0
                } else {
                    self.row_in_zone.min(vis - 1)
                };
            }
        }
        prev != (self.zone, self.col_idx, self.row_in_zone)
    }

    /// 独立滚动指定单字列（不影响其他任何列）。
    pub fn scroll_col(&mut self, col_idx: usize, delta: i32) -> bool {
        let Some(ref payload) = self.matrix else {
            return false;
        };
        let col_count = payload.char_columns.len();
        if col_idx >= col_count || delta == 0 {
            return false;
        }
        if self.char_col_scroll.len() < col_count {
            self.char_col_scroll.resize(col_count, 0);
        }
        let alt_len = payload.char_columns[col_idx].alt_chars.len();
        let max_scroll = alt_len.saturating_sub(VISIBLE_CHAR_ROWS);
        let old = self.char_col_scroll[col_idx];
        let next = if delta > 0 {
            old.saturating_add(delta as usize).min(max_scroll)
        } else {
            old.saturating_sub(delta.unsigned_abs() as usize)
        };
        if next == old {
            return false;
        }
        self.char_col_scroll[col_idx] = next;
        if self.zone == MatrixZone::CharRows && self.col_idx == col_idx {
            let vis = visible_char_len(&payload.char_columns[col_idx], next);
            self.row_in_zone = if vis == 0 {
                0
            } else {
                self.row_in_zone.min(vis - 1)
            };
        }
        true
    }

    /// 确认当前游标所在单元格（`Enter` / `Shift+Enter` / 鼠标点击）。
    pub(crate) fn confirm_current(
        &mut self,
        mode: MatrixRepredictMode,
        shift_held: bool,
    ) -> MatrixConfirmResult {
        let use_lock_left_auto = mode == MatrixRepredictMode::LockLeftAuto && !shift_held;
        let Some(ref payload) = self.matrix else {
            return MatrixConfirmResult::default();
        };
        if payload.char_columns.is_empty() {
            return MatrixConfirmResult::default();
        }
        let col_idx = self.col_idx.min(payload.char_columns.len() - 1);
        match self.zone {
            MatrixZone::HeaderRow0 => self.toggle_pin_at_col(col_idx, use_lock_left_auto),
            MatrixZone::WordRows => self.confirm_word_at(col_idx, self.row_in_zone, use_lock_left_auto),
            MatrixZone::CharRows => self.confirm_char_at(col_idx, self.row_in_zone, use_lock_left_auto),
        }
    }

    /// 鼠标点击指定单元格：先移动游标至合法槽位，再执行确认逻辑。
    pub(crate) fn click_cell(
        &mut self,
        zone: MatrixZone,
        col_idx: usize,
        row_in_zone: usize,
        mode: MatrixRepredictMode,
        shift_held: bool,
    ) -> MatrixConfirmResult {
        let Some(ref payload) = self.matrix else {
            return MatrixConfirmResult::default();
        };
        if col_idx >= payload.char_columns.len() {
            return MatrixConfirmResult::default();
        }
        match zone {
            MatrixZone::HeaderRow0 => {
                if chunk_idx_for_col(&payload.word_chunks, col_idx).is_none() {
                    return MatrixConfirmResult::default();
                }
            }
            MatrixZone::WordRows => {
                let Some(ci) = chunk_idx_for_col(&payload.word_chunks, col_idx) else {
                    return MatrixConfirmResult::default();
                };
                if row_in_zone >= payload.word_chunks[ci].alt_words.len() {
                    return MatrixConfirmResult::default();
                }
            }
            MatrixZone::CharRows => {
                let alt_idx = self.col_scroll(col_idx).saturating_add(row_in_zone);
                if row_in_zone >= VISIBLE_CHAR_ROWS
                    || alt_idx >= payload.char_columns[col_idx].alt_chars.len()
                {
                    return MatrixConfirmResult::default();
                }
            }
        }
        self.zone = zone;
        self.col_idx = col_idx;
        self.row_in_zone = row_in_zone;
        self.confirm_current(mode, shift_held)
    }

    fn toggle_pin_at_col(
        &mut self,
        col_idx: usize,
        use_lock_left_auto: bool,
    ) -> MatrixConfirmResult {
        let Some(ref mut payload) = self.matrix else {
            return MatrixConfirmResult::default();
        };
        let Some(ci) = chunk_idx_for_col(&payload.word_chunks, col_idx) else {
            return MatrixConfirmResult::default();
        };
        let rel_start = payload.word_chunks[ci].rel_start;
        let rel_end = payload.word_chunks[ci].rel_end;
        let col_start = payload.word_chunks[ci].col_start;
        let col_end = payload.word_chunks[ci].col_end;
        let was_pinned = payload.word_chunks[ci].pinned;

        if was_pinned {
            payload.word_chunks[ci].pinned = false;
            payload.word_chunks[ci].explicit_pin = false;
            for col in &mut payload.char_columns {
                if col.col_idx >= col_start && col.col_idx < col_end {
                    col.pinned = false;
                }
            }
            let mut i = 0;
            while i < self.pinned_spans.len() {
                let p = &self.pinned_spans[i];
                if p.rel_start < rel_end && p.rel_end > rel_start {
                    let mut rem = self.pinned_spans.remove(i);
                    rem.wipe();
                } else {
                    i += 1;
                }
            }
            if use_lock_left_auto {
                self.want_matrix = true;
                self.want_matrix_repredict = true;
                MatrixConfirmResult {
                    changed: true,
                    need_compose: true,
                    text_changed: false,
                }
            } else {
                MatrixConfirmResult {
                    changed: true,
                    need_compose: false,
                    text_changed: false,
                }
            }
        } else {
            let text = payload.word_chunks[ci].current_text.clone();
            let char_cols_snapshot = payload.char_columns.clone();
            payload.word_chunks[ci].pinned = true;
            payload.word_chunks[ci].explicit_pin = true;
            for col in &mut payload.char_columns {
                if col.col_idx >= col_start && col.col_idx < col_end {
                    col.pinned = true;
                }
            }
            replace_or_split_pin(
                &mut self.pinned_spans,
                rel_start,
                rel_end,
                text,
                true,
                &char_cols_snapshot,
            );
            MatrixConfirmResult {
                changed: true,
                need_compose: false,
                text_changed: false,
            }
        }
    }

    fn confirm_word_at(
        &mut self,
        col_idx: usize,
        row_in_zone: usize,
        use_lock_left_auto: bool,
    ) -> MatrixConfirmResult {
        let Some(ref mut payload) = self.matrix else {
            return MatrixConfirmResult::default();
        };
        let Some(ci) = chunk_idx_for_col(&payload.word_chunks, col_idx) else {
            return MatrixConfirmResult::default();
        };
        if row_in_zone >= payload.word_chunks[ci].alt_words.len() {
            return MatrixConfirmResult::default();
        }
        let target_rel_start = payload.word_chunks[ci].rel_start;
        let target_rel_end = payload.word_chunks[ci].rel_end;
        let col_start = payload.word_chunks[ci].col_start;
        let col_end = payload.word_chunks[ci].col_end;
        let selected_word = payload.word_chunks[ci].alt_words[row_in_zone].clone();

        if use_lock_left_auto {
            // 先按原有 pinned_spans 切分（确保右侧被拆分出来的 explicit_pin 仍保留）。
            let old_pins = self.pinned_spans.clone();
            let mut split_pins = old_pins;
            replace_or_split_pin(
                &mut split_pins,
                target_rel_start,
                target_rel_end,
                selected_word.clone(),
                true,
                &payload.char_columns,
            );
            self.pinned_spans = build_lock_left_pins(
                payload,
                &split_pins,
                target_rel_start,
                target_rel_end,
                selected_word,
            );
            // 本地先更新 Row 0 词块与对应单字列，确保 IPC 往返前界面即时一致。
            let chunk = &mut payload.word_chunks[ci];
            let prev_word = chunk.current_text.clone();
            std::mem::swap(&mut chunk.current_text, &mut chunk.alt_words[row_in_zone]);
            sync_word_chars_to_columns(
                &mut payload.char_columns,
                col_start,
                col_end,
                &chunk.current_text,
                &prev_word,
            );
            self.sync_pin_flags_from_spans();
            self.zone = MatrixZone::HeaderRow0;
            self.row_in_zone = 0;
            self.want_matrix = true;
            self.want_matrix_repredict = true;
            self.dirty_static_edit = false;
            MatrixConfirmResult {
                changed: true,
                need_compose: true,
                text_changed: true,
            }
        } else {
            let chunk = &mut payload.word_chunks[ci];
            let prev_word = chunk.current_text.clone();
            std::mem::swap(&mut chunk.current_text, &mut chunk.alt_words[row_in_zone]);
            let new_word = chunk.current_text.clone();
            chunk.pinned = true;
            chunk.explicit_pin = true;
            let char_cols_snapshot = payload.char_columns.clone();
            sync_word_chars_to_columns(
                &mut payload.char_columns,
                col_start,
                col_end,
                &new_word,
                &prev_word,
            );
            for col in &mut payload.char_columns {
                if col.col_idx >= col_start && col.col_idx < col_end {
                    col.pinned = true;
                }
            }
            replace_or_split_pin(
                &mut self.pinned_spans,
                target_rel_start,
                target_rel_end,
                new_word,
                true,
                &char_cols_snapshot,
            );
            self.zone = MatrixZone::HeaderRow0;
            self.row_in_zone = 0;
            self.want_matrix = false;
            self.want_matrix_repredict = false;
            self.dirty_static_edit = true;
            MatrixConfirmResult {
                changed: true,
                need_compose: false,
                text_changed: true,
            }
        }
    }

    fn confirm_char_at(
        &mut self,
        col_idx: usize,
        row_in_zone: usize,
        use_lock_left_auto: bool,
    ) -> MatrixConfirmResult {
        let scroll = self.col_scroll(col_idx);
        let Some(ref mut payload) = self.matrix else {
            return MatrixConfirmResult::default();
        };
        if col_idx >= payload.char_columns.len() {
            return MatrixConfirmResult::default();
        }
        let alt_idx = scroll.saturating_add(row_in_zone);
        if alt_idx >= payload.char_columns[col_idx].alt_chars.len() {
            return MatrixConfirmResult::default();
        }
        let target_rel_start = payload.char_columns[col_idx].rel_start;
        let target_rel_end = payload.char_columns[col_idx].rel_end;
        let selected_char = payload.char_columns[col_idx].alt_chars[alt_idx].clone();
        let char_cols_snapshot = payload.char_columns.clone();

        // 若既有 pinned_spans 中有多字锁覆盖此单字，先干净裂解为左余段 + 本字 + 右余段。
        let mut split_pins = self.pinned_spans.clone();
        replace_or_split_pin(
            &mut split_pins,
            target_rel_start,
            target_rel_end,
            selected_char.clone(),
            true,
            &char_cols_snapshot,
        );

        // 局部交换单字与备选槽，并同步更新所属词块 current_text。
        {
            let col = &mut payload.char_columns[col_idx];
            std::mem::swap(&mut col.current_char, &mut col.alt_chars[alt_idx]);
            col.pinned = true;
        }
        if let Some(ci) = chunk_idx_for_col(&payload.word_chunks, col_idx) {
            let cs = payload.word_chunks[ci].col_start;
            let ce = payload.word_chunks[ci].col_end.min(payload.char_columns.len());
            let mut rebuilt = String::new();
            for col in &payload.char_columns[cs..ce] {
                rebuilt.push_str(&col.current_char);
            }
            payload.word_chunks[ci].current_text = rebuilt;
        }

        if use_lock_left_auto {
            self.pinned_spans = build_lock_left_pins(
                payload,
                &split_pins,
                target_rel_start,
                target_rel_end,
                selected_char,
            );
            self.sync_pin_flags_from_spans();
            self.zone = MatrixZone::HeaderRow0;
            self.row_in_zone = 0;
            self.want_matrix = true;
            self.want_matrix_repredict = true;
            self.dirty_static_edit = false;
            MatrixConfirmResult {
                changed: true,
                need_compose: true,
                text_changed: true,
            }
        } else {
            self.pinned_spans = split_pins;
            self.sync_pin_flags_from_spans();
            self.zone = MatrixZone::HeaderRow0;
            self.row_in_zone = 0;
            self.want_matrix = false;
            self.want_matrix_repredict = false;
            self.dirty_static_edit = true;
            MatrixConfirmResult {
                changed: true,
                need_compose: false,
                text_changed: true,
            }
        }
    }

    fn sync_pin_flags_from_spans(&mut self) {
        let Some(ref mut payload) = self.matrix else {
            return;
        };
        for col in &mut payload.char_columns {
            col.pinned = self
                .pinned_spans
                .iter()
                .any(|p| p.rel_start <= col.rel_start && col.rel_end <= p.rel_end);
        }
        for chunk in &mut payload.word_chunks {
            let exact = self
                .pinned_spans
                .iter()
                .find(|p| p.rel_start == chunk.rel_start && p.rel_end == chunk.rel_end);
            if let Some(p) = exact {
                chunk.pinned = true;
                chunk.explicit_pin = p.explicit_pin;
            } else {
                let mut has_col = false;
                let mut all_pinned = true;
                for col in &payload.char_columns {
                    if col.col_idx >= chunk.col_start && col.col_idx < chunk.col_end {
                        has_col = true;
                        if !col.pinned {
                            all_pinned = false;
                            break;
                        }
                    }
                }
                let covered = has_col && all_pinned;
                chunk.pinned = covered;
                chunk.explicit_pin = covered
                    && self
                        .pinned_spans
                        .iter()
                        .filter(|p| p.rel_start < chunk.rel_end && p.rel_end > chunk.rel_start)
                        .all(|p| p.explicit_pin);
            }
        }
    }
}

fn visible_char_len(col: &MatrixCharColumn, scroll: usize) -> usize {
    col.alt_chars.len().saturating_sub(scroll).min(VISIBLE_CHAR_ROWS)
}

pub(crate) fn chunk_idx_for_col(chunks: &[MatrixWordChunk], col_idx: usize) -> Option<usize> {
    if chunks.is_empty() {
        return None;
    }
    chunks
        .iter()
        .position(|c| c.col_start <= col_idx && col_idx < c.col_end)
}

/// 替换/插入指定 `[rel_start, rel_end)` 的钉选；若与既有跨度重叠，干净拆分为左余段 + 本段 + 右余段。
fn replace_or_split_pin(
    pins: &mut Vec<PinnedChunkSpan>,
    rel_start: usize,
    rel_end: usize,
    new_text: String,
    explicit_pin: bool,
    char_columns: &[MatrixCharColumn],
) {
    let mut next = Vec::with_capacity(pins.len() + 3);
    for pin in pins.drain(..) {
        if pin.rel_end <= rel_start || pin.rel_start >= rel_end {
            next.push(pin);
            continue;
        }
        // 左余段
        if pin.rel_start < rel_start
            && let Some((span_start, span_end, left_text)) =
                extract_span_text(pin.rel_start, rel_start, &pin, char_columns)
        {
            next.push(PinnedChunkSpan {
                rel_start: span_start,
                rel_end: span_end,
                text: left_text,
                explicit_pin: pin.explicit_pin,
            });
        }
        // 右余段
        if pin.rel_end > rel_end
            && let Some((span_start, span_end, right_text)) =
                extract_span_text(rel_end, pin.rel_end, &pin, char_columns)
        {
            next.push(PinnedChunkSpan {
                rel_start: span_start,
                rel_end: span_end,
                text: right_text,
                explicit_pin: pin.explicit_pin,
            });
        }
    }
    next.push(PinnedChunkSpan {
        rel_start,
        rel_end,
        text: new_text,
        explicit_pin,
    });
    next.sort_by_key(|p| (p.rel_start, p.rel_end));
    *pins = next;
}

/// 提取子区间 `[sub_start, sub_end)` 对应的紧致字节区间与文本：
/// 严格匹配落在 `[sub_start, sub_end)` 内的 `char_columns`（自动跳过音节间撇号等分隔字节），
/// 返回 `(first_col.rel_start, last_col.rel_end, text)`；优先从 `pin.text` 精准切片以防单字表滞后。
fn extract_span_text(
    sub_start: usize,
    sub_end: usize,
    pin: &PinnedChunkSpan,
    char_columns: &[MatrixCharColumn],
) -> Option<(usize, usize, String)> {
    let matched_cols: Vec<&MatrixCharColumn> = char_columns
        .iter()
        .filter(|c| c.rel_start >= sub_start && c.rel_end <= sub_end && c.rel_end > c.rel_start)
        .collect();
    if matched_cols.is_empty() {
        return None;
    }
    let span_start = matched_cols[0].rel_start;
    let span_end = matched_cols.last()?.rel_end;
    if span_start >= span_end {
        return None;
    }
    // 如果 pin.text 字符数与覆盖全部列数一致，从 pin.text 精准切片以防单字表滞后。
    let all_cols: Vec<&MatrixCharColumn> = char_columns
        .iter()
        .filter(|c| {
            c.rel_start >= pin.rel_start && c.rel_end <= pin.rel_end && c.rel_end > c.rel_start
        })
        .collect();
    let pin_chars: Vec<char> = pin.text.chars().collect();
    let out = if !all_cols.is_empty() && all_cols.len() == pin_chars.len() {
        let mut s = String::new();
        for (col, ch) in all_cols.iter().zip(pin_chars.iter()) {
            if col.rel_start >= sub_start && col.rel_end <= sub_end && col.rel_end > col.rel_start {
                s.push(*ch);
            }
        }
        s
    } else {
        let mut s = String::new();
        for col in matched_cols {
            s.push_str(&col.current_char);
        }
        s
    };
    (!out.is_empty()).then_some((span_start, span_end, out))
}

/// 「锁左刷右」构造新 `pinned_spans`：
/// 1. 锁定 `0..=target_rel_end` 范围内全部左侧词/字（已有 `explicit_pin` 保留标志，其余置 `explicit_pin = false`）；
/// 2. 目标格 `[target_rel_start, target_rel_end)` 置 `explicit_pin = true`；
/// 3. 保留右侧 `rel_start >= target_rel_end && explicit_pin == true` 的全部已显式锁块（含多字锁分裂后的右余段）。
fn build_lock_left_pins(
    payload: &ComposeMatrixPayload,
    split_existing_pins: &[PinnedChunkSpan],
    target_rel_start: usize,
    target_rel_end: usize,
    selected_text: String,
) -> Vec<PinnedChunkSpan> {
    let mut out = Vec::new();

    // 1. 左侧 [0, target_rel_start)：优先按已有显式锁精确保留；未覆盖区间按 word_chunks 或 char_columns 补全隐式左锁。
    let mut left_cursor = 0usize;
    let mut left_explicit: Vec<&PinnedChunkSpan> = split_existing_pins
        .iter()
        .filter(|p| p.rel_end <= target_rel_start)
        .collect();
    left_explicit.sort_by_key(|p| (p.rel_start, p.rel_end));

    // 先收集左侧词块；若某词块完整落在 [left_cursor, next_limit) 内，整块加入；若跨边界则逐音节列补齐。
    let fill_left_gap = |out: &mut Vec<PinnedChunkSpan>, start: usize, end: usize| {
        if start >= end {
            return;
        }
        let mut pos = start;
        while pos < end {
            if let Some(chunk) = payload
                .word_chunks
                .iter()
                .find(|c| c.rel_start >= pos && c.rel_end <= end && c.rel_end > c.rel_start)
                && payload
                    .char_columns
                    .iter()
                    .find(|col| col.rel_start >= pos && col.rel_end <= end && col.rel_end > col.rel_start)
                    .is_some_and(|first_col| first_col.rel_start == chunk.rel_start)
            {
                out.push(PinnedChunkSpan {
                    rel_start: chunk.rel_start,
                    rel_end: chunk.rel_end,
                    text: chunk.current_text.clone(),
                    explicit_pin: false,
                });
                pos = chunk.rel_end;
                continue;
            }
            if let Some(col) = payload
                .char_columns
                .iter()
                .find(|c| c.rel_start >= pos && c.rel_end <= end && c.rel_end > c.rel_start)
            {
                out.push(PinnedChunkSpan {
                    rel_start: col.rel_start,
                    rel_end: col.rel_end,
                    text: col.current_char.clone(),
                    explicit_pin: false,
                });
                pos = col.rel_end;
                continue;
            }
            break;
        }
    };

    for p in left_explicit {
        if p.rel_start > left_cursor {
            fill_left_gap(&mut out, left_cursor, p.rel_start);
        }
        if p.rel_start >= left_cursor && p.rel_end > p.rel_start {
            out.push(p.clone());
            left_cursor = p.rel_end;
        }
    }
    if left_cursor < target_rel_start {
        fill_left_gap(&mut out, left_cursor, target_rel_start);
    }

    // 2. 当前确认的目标格始终标记 explicit_pin = true。
    out.push(PinnedChunkSpan {
        rel_start: target_rel_start,
        rel_end: target_rel_end,
        text: selected_text,
        explicit_pin: true,
    });

    // 3. 保留右侧已显式锁定的区间（含多字锁分裂后的右余段）。
    for p in split_existing_pins {
        if p.explicit_pin && p.rel_start >= target_rel_end {
            out.push(p.clone());
        }
    }

    out.sort_by_key(|p| (p.rel_start, p.rel_end));
    out
}

fn sync_word_chars_to_columns(
    char_columns: &mut [MatrixCharColumn],
    col_start: usize,
    col_end: usize,
    new_word: &str,
    prev_word: &str,
) {
    let span_len = col_end.saturating_sub(col_start);
    if col_end > char_columns.len() || span_len == 0 {
        return;
    }
    let new_chars: Vec<char> = new_word.chars().collect();
    let prev_chars: Vec<char> = prev_word.chars().collect();
    if new_chars.len() != span_len {
        return;
    }
    for i in 0..span_len {
        let col = &mut char_columns[col_start + i];
        let new_s = new_chars[i].to_string();
        let old_s = prev_chars
            .get(i)
            .map(ToString::to_string)
            .unwrap_or_else(|| col.current_char.clone());
        if col.current_char != new_s {
            col.alt_chars.retain(|c| c != &new_s);
            if !old_s.is_empty() && old_s != new_s && !col.alt_chars.iter().any(|c| c == &old_s) {
                col.alt_chars.insert(0, old_s);
            }
            col.current_char = new_s;
        }
    }
}
