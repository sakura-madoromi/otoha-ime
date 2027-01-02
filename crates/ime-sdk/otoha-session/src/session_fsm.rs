//! 跨平台输入法核心交互状态机（纯 `std`、零 IO、零第三方依赖）。
//!
//! 统一托管编解码缓冲、分段锁定与回撤、预编辑光标移动（含按音节边界跳转）、
//! 候选分页与导航、选词上屏、`[`/`]` 以词定字、Tab/反引号整句轮换、
//! 自学习候选原地遗忘、标点顶屏、空输入标点、英文态回合与非预编辑直通前文按键分类。
//!
//! 许可证：GPL-3.0-or-later

use crate::{
    clock::volatile_zero_bytes,
    en_turn::{OtohaEnTurnKeyKind, OtohaEnTurnState, flush_en_turn, on_en_turn_key},
    matrix_state::{
        AutoPunctCommitKey, ComposeMatrixPayload, MatrixConfig, MatrixRepredictMode,
        MatrixTriggerKey, MatrixUiState, MatrixZone, PinnedChunkSpan, VISIBLE_CHAR_ROWS,
    },
    punct::{
        OtohaBracePunctMode, OtohaQuoteState, is_auto_commit_punct_key, is_protocol_colon_prefix,
        map_cn_punctuation_with_brace_mode, record_recent_ascii_tail,
    },
    text::{
        has_any_hanzi, is_calc_char, is_eq_symbol_panel, is_hex_char, is_neural_source, utf8_count,
        utf8_first_char, utf8_last_char,
    },
};

/// 修饰键位掩码（与 C 头文件 `OTOHA_FSM_MOD_*` 严格一致）。
pub const FSM_MOD_SHIFT: u8 = 1 << 0;
pub const FSM_MOD_CTRL: u8 = 1 << 1;
pub const FSM_MOD_ALT: u8 = 1 << 2;
pub const FSM_MOD_SUPER: u8 = 1 << 3;
pub const FSM_MOD_CAPSLOCK: u8 = 1 << 4;

/// 可配置一键顶屏标点按位掩码顺序：`, . ; : ! ? \ ^`。
pub const AUTO_COMMIT_PUNCT_ORDER: [u8; 8] = *b",.;:!?\\^";

/// 计算单个 ASCII 标点字符在 `punct_auto_commit_mask` 中的位掩码；不在集合内返回 0。
pub fn auto_commit_punct_bit(ascii_ch: u8) -> u8 {
    for (idx, &k) in AUTO_COMMIT_PUNCT_ORDER.iter().enumerate() {
        if k == ascii_ch {
            return 1u8 << idx;
        }
    }
    0
}

/// 整句轮换键模式（与 C 头文件 `OtohaFsmCycleKey` 一致）。
#[repr(u8)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum FsmCycleKey {
    Off = 0,
    #[default]
    Tab = 1,
    Grave = 2,
}

/// 平台无关按键类型（与 C 头文件 `OtohaFsmKeyCode` 一致）。
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FsmKeyCode {
    Ascii = 0,
    BackSpace = 1,
    Delete = 2,
    Return = 3,
    Escape = 4,
    Space = 5,
    Tab = 6,
    IsoLeftTab = 7,
    Left = 8,
    Right = 9,
    Up = 10,
    Down = 11,
    Home = 12,
    End = 13,
    PageUp = 14,
    PageDown = 15,
    CapsLock = 16,
    KeypadDigit = 17,
    KeypadAdd = 18,
    KeypadSub = 19,
    KeypadMul = 20,
    KeypadDiv = 21,
    KeypadDec = 22,
    Other = 255,
}

/// 平台无关按键事件（与 C 头文件 `OtohaFsmKeyEvent` 保持 POD 布局一致）。
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FsmKeyEvent {
    pub key: FsmKeyCode,
    pub ascii_ch: u8,
    pub mods: u8,
    pub now_us: u64,
}

impl FsmKeyEvent {
    pub const fn new(key: FsmKeyCode, ascii_ch: u8, mods: u8, now_us: u64) -> Self {
        Self {
            key,
            ascii_ch,
            mods,
            now_us,
        }
    }

    pub const fn ascii(ch: u8, mods: u8) -> Self {
        Self::new(FsmKeyCode::Ascii, ch, mods, 0)
    }

    const fn has_shift(self) -> bool {
        (self.mods & FSM_MOD_SHIFT) != 0
    }

    const fn has_ctrl(self) -> bool {
        (self.mods & FSM_MOD_CTRL) != 0
    }

    const fn has_alt_super(self) -> bool {
        (self.mods & (FSM_MOD_ALT | FSM_MOD_SUPER)) != 0
    }

    const fn has_cas(self) -> bool {
        (self.mods & (FSM_MOD_CTRL | FSM_MOD_ALT | FSM_MOD_SUPER)) != 0
    }

    const fn is_ctrl_only(self) -> bool {
        self.has_ctrl() && !self.has_alt_super() && !self.has_shift()
    }

    const fn has_capslock(self) -> bool {
        (self.mods & FSM_MOD_CAPSLOCK) != 0
    }
}

/// 状态机交互配置快照（与 C 头文件 `OtohaFsmConfig` 保持 POD 布局一致）。
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FsmConfig {
    pub page_size: u8,
    pub horizontal_nav: bool,
    pub comma_period_paging: bool,
    pub select_char_brackets: bool,
    pub punct_auto_commit: bool,
    pub punct_auto_commit_mask: u8,
    pub smart_number_punct: bool,
    pub tools_calculator: bool,
    pub tools_unicode: bool,
    pub scheme_uses_semicolon: bool,
    pub cycle_key: FsmCycleKey,
    pub hint_delay_ms: i32,
    /// 中文标点态下 `{`/`}` 的映射样式（`0=corner`「」、`1=double_corner`『』、`2=halfwidth`{}）。
    pub brace_punct_mode: u8,
}

impl Default for FsmConfig {
    fn default() -> Self {
        Self {
            page_size: 5,
            horizontal_nav: true,
            comma_period_paging: false,
            select_char_brackets: true,
            punct_auto_commit: true,
            punct_auto_commit_mask: 0xFF,
            smart_number_punct: true,
            tools_calculator: true,
            tools_unicode: true,
            scheme_uses_semicolon: false,
            cycle_key: FsmCycleKey::Tab,
            hint_delay_ms: 400,
            brace_punct_mode: OtohaBracePunctMode::Corner as u8,
        }
    }
}

impl FsmConfig {
    fn clamped_page_size(self) -> usize {
        usize::from(self.page_size.clamp(3, 9))
    }
}

/// 非预编辑直通态对应的前文池更新动作（与 C 头文件 `OtohaFsmDirectCtxAction` 一致）。
#[repr(u8)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum FsmDirectCtxAction {
    #[default]
    None = 0,
    Enter = 1,
    BareBackspace = 2,
    CursorBreak = 3,
    CursorBreakClearedAll = 4,
    CommitAscii = 5,
}

/// 上屏类型（与 C 头文件 `OtohaFsmCommitKind` 一致）。
#[repr(u8)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum FsmCommitKind {
    #[default]
    None = 0,
    Candidate = 1,
    PunctAutoCommit = 2,
    RawAscii = 3,
    SelectChar = 4,
    Punct = 5,
    CapsLockRaw = 6,
}

/// 单次按键或选词后的纯计算输出（与 C 头文件 `OtohaFsmOutcome` 保持 POD 布局一致）。
#[repr(C)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct FsmOutcome {
    /// 前端是否应吞掉该按键事件（`filterAndAccept`）。
    pub consumed: bool,
    /// 编码缓冲变化，需要发起新一轮 `compose` 请求。
    pub need_compose: bool,
    /// 本次 `compose` 请求是否属于整句轮换或停手提示刷新（不重置 `cycle_index`）。
    pub is_cycle_or_hint: bool,
    /// 仅预编辑光标或候选页/高亮索引变化，仅需本地重绘面板无需发 IPC。
    pub panel_changed: bool,
    /// 需要清空前端候选面板与预编辑显示。
    pub need_clear_panel: bool,
    /// 需要向后端发送 `session_clear`（仅在之前确实存在未结算编码时为 true）。
    pub need_notify_session_clear: bool,
    /// 用户按 `Ctrl+.` 切换了全/半角标点模式。
    pub punct_mode_toggled: bool,
    /// 本次操作产出了待上屏文本（详见 `SessionFsm::last_commit()`）。
    pub commit_kind: FsmCommitKind,
    /// 用户按 `Escape` 中止了当前组句（前端可据此上报中止遥测）。
    pub aborted: bool,
    /// 用户触发了自学习词条原地遗忘，目标候选索引见 `forget_candidate_idx`。
    pub has_forget: bool,
    pub forget_candidate_idx: usize,
    /// 非预编辑直通态应施加到共享前文池的动作。
    pub direct_ctx_action: FsmDirectCtxAction,
    /// 当 `direct_ctx_action == CommitAscii` 时的 ASCII 字节。
    pub direct_ctx_ascii: u8,
    /// 英文态本次按键结算出的非空白字符数（`> 0` 时由前端按门限上报 `app_mode_event`）。
    pub en_turn_report_chars: u32,
}

/// 候选列表单条镜像。
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct FsmCandidate {
    pub text: String,
    pub canonical_text: String,
    pub comment: String,
    pub preedit: String,
    pub source: String,
    pub start: usize,
    pub end: usize,
    pub underline_bytes: usize,
    pub learned_pinyin_key: String,
    pub learned_word: String,
    /// 预留（`TODO(auto-punct-v1)`）：自动断句加标点后的候选预览文本。
    pub punctuated_text: String,
}

impl FsmCandidate {
    fn wipe(&mut self) {
        zeroize_string(&mut self.text);
        zeroize_string(&mut self.canonical_text);
        zeroize_string(&mut self.comment);
        zeroize_string(&mut self.preedit);
        zeroize_string(&mut self.source);
        zeroize_string(&mut self.learned_pinyin_key);
        zeroize_string(&mut self.learned_word);
        zeroize_string(&mut self.punctuated_text);
        self.start = 0;
        self.end = 0;
        self.underline_bytes = 0;
    }

    pub fn is_learned(&self) -> bool {
        !self.learned_pinyin_key.is_empty() && !self.learned_word.is_empty()
    }
}

/// 已锁定的前置分段词条（支持分段续拼、退格回撤与上屏后学习/诊断上报）。
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct FsmConfirmedPiece {
    pub text: String,
    pub canonical_text: String,
    pub preedit: String,
    pub code_start: usize,
    pub code_end: usize,
    pub source: String,
    pub candidate_index: usize,
}

impl FsmConfirmedPiece {
    fn wipe(&mut self) {
        zeroize_string(&mut self.text);
        zeroize_string(&mut self.canonical_text);
        zeroize_string(&mut self.preedit);
        zeroize_string(&mut self.source);
        self.code_start = 0;
        self.code_end = 0;
        self.candidate_index = 0;
    }
}

/// 最近一次上屏的完整快照（前端读取并发送学习/遥测/前文后即随下次交互自动擦除）。
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct FsmCommitRecord {
    pub kind: FsmCommitKind,
    /// 不含 `trailing_punct` 的主体上屏文本（用于统计汉字数与主来源归类）。
    pub body_text: String,
    /// 最终应调用宿主 `commitString` 的完整文本（`body_text + trailing_punct`）。
    pub commit_text: String,
    /// 用于前文池与诊断采集的简体标准文本（含 `trailing_punct`）。
    pub canonical_text: String,
    /// 顶屏附带标点或 ASCII 尾字（非顶屏时为空）。
    pub trailing_punct: String,
    /// 归类后的主来源（`otoha_user` / `otoha_tool` / `otoha_word` / `otoha_alt` / `otoha` / `otoha_lex`）。
    pub primary_source: String,
    /// 选中的全局候选索引（非候选选词时为 `None`）。
    pub candidate_index: Option<usize>,
    pub was_top1: bool,
    pub punct_auto_commit: bool,
    pub pure_raw_ascii: bool,
    pub keystrokes: u64,
    pub backspaces: u64,
    pub tab_cycles: u64,
    pub saw_hint_shown: bool,
    pub chunk_grid_used: bool,
    pub auto_punct_commit: bool,
    pub pieces: Vec<FsmConfirmedPiece>,
    pub picked: Option<FsmCandidate>,
}

impl FsmCommitRecord {
    fn wipe(&mut self) {
        zeroize_string(&mut self.body_text);
        zeroize_string(&mut self.commit_text);
        zeroize_string(&mut self.canonical_text);
        zeroize_string(&mut self.trailing_punct);
        zeroize_string(&mut self.primary_source);
        for p in &mut self.pieces {
            p.wipe();
        }
        self.pieces.clear();
        if let Some(ref mut c) = self.picked {
            c.wipe();
        }
        self.picked = None;
        self.kind = FsmCommitKind::None;
        self.candidate_index = None;
        self.was_top1 = false;
        self.punct_auto_commit = false;
        self.pure_raw_ascii = false;
        self.keystrokes = 0;
        self.backspaces = 0;
        self.tab_cycles = 0;
        self.saw_hint_shown = false;
        self.chunk_grid_used = false;
        self.auto_punct_commit = false;
    }
}

pub(crate) fn zeroize_string(s: &mut String) {
    // SAFETY: 擦除前先将字节清零再清空长度，确保释放后仍为合法空 UTF-8 字符串。
    unsafe {
        let v = s.as_mut_vec();
        volatile_zero_bytes(v);
        v.clear();
    }
}

fn zeroize_vec_u8(v: &mut Vec<u8>) {
    volatile_zero_bytes(v);
    v.clear();
}

/// 跨平台候选主来源归类（与后端遥测口径严格一致）。
pub fn classify_primary_source(
    confirmed_pieces: &[FsmConfirmedPiece],
    picked_source: &str,
) -> &'static str {
    let mut saw_user = picked_source == "otoha_user";
    let mut saw_tool = picked_source == "otoha_tool" || picked_source == "otoha_emoji";
    let mut saw_word = picked_source == "otoha_word";
    let mut saw_alt = picked_source == "otoha_alt";
    let mut saw_neural = is_neural_source(picked_source);

    for p in confirmed_pieces {
        if p.source == "otoha_user" {
            saw_user = true;
        }
        if p.source == "otoha_tool" || p.source == "otoha_emoji" {
            saw_tool = true;
        }
        if p.source == "otoha_word" {
            saw_word = true;
        }
        if p.source == "otoha_alt" {
            saw_alt = true;
        }
        if is_neural_source(&p.source) {
            saw_neural = true;
        }
    }

    if saw_user {
        "otoha_user"
    } else if saw_tool {
        "otoha_tool"
    } else if saw_word {
        "otoha_word"
    } else if saw_alt {
        "otoha_alt"
    } else if saw_neural {
        "otoha"
    } else {
        "otoha_lex"
    }
}

/// 计算尾段编码内部的音节切分偏移（基于后端分节撇号对齐或 `prev_syllable_cut`）。
fn compute_tail_syllable_cuts(
    tail: &[u8],
    display_preedit: &[u8],
    prev_syllable_cut: Option<usize>,
) -> Vec<usize> {
    let mut cuts = Vec::new();
    if !tail.is_empty() && !display_preedit.is_empty() {
        let mut i = 0usize;
        let mut j = 0usize;
        let mut aligned = true;
        while i < tail.len() || j < display_preedit.len() {
            if j < display_preedit.len()
                && display_preedit[j] == b'\''
                && (i >= tail.len() || tail[i] != b'\'')
            {
                if i > 0 && i < tail.len() && cuts.last().copied() != Some(i) {
                    cuts.push(i);
                }
                j += 1;
                continue;
            }
            if i >= tail.len() || j >= display_preedit.len() || tail[i] != display_preedit[j] {
                aligned = false;
                break;
            }
            if tail[i] == b'\'' && i + 1 < tail.len() && cuts.last().copied() != Some(i + 1) {
                cuts.push(i + 1);
            }
            i += 1;
            j += 1;
        }
        if aligned && !cuts.is_empty() {
            return cuts;
        }
        cuts.clear();
    }
    if let Some(cut) = prev_syllable_cut
        && cut > 0
        && cut < tail.len()
    {
        cuts.push(cut);
    }
    cuts
}

/// 每个输入上下文独立的跨平台核心交互状态机。
pub struct SessionFsm {
    // 模式与标点状态
    pub ascii_mode: bool,
    pub ascii_punct: bool,
    pub quotes: OtohaQuoteState,
    pub last_key_was_digit: bool,
    recent_ascii_tail: Vec<u8>,
    pub en_turn: OtohaEnTurnState,
    pub saw_ctrl_a: bool,

    // 组句与分段状态
    raw: String,
    seg_start: usize,
    cursor: usize,
    confirmed: String,
    display_preedit: String,
    prev_syllable_cut: Option<usize>,
    confirmed_pieces: Vec<FsmConfirmedPiece>,
    candidates: Vec<FsmCandidate>,
    readonly_notice: bool,

    // 候选分页与选中游标
    page_size: usize,
    selected_idx: usize,
    adaptive_candidate_count: bool,

    // 整句轮换、Tab 深搜扩展与停手提示
    sentence_count: usize,
    cycle_index: usize,
    tab_deep_search_enabled: bool,
    tab_expanded: bool,
    pending_expand_beam: bool,
    hint_eligible: bool,
    hint_revealed: bool,
    hint_delay_ms: i32,

    // 零明文数字遥测
    keystrokes: u64,
    backspaces: u64,
    tab_cycles: u64,
    saw_hint_shown: bool,

    // 最近一次中止的遥测快照
    last_abort_keystrokes: u64,
    last_abort_backspaces: u64,

    // 二维多粒度词组修订矩阵配置与交互状态
    matrix_cfg: MatrixConfig,
    matrix: MatrixUiState,

    // 最近一次上屏快照
    last_commit: FsmCommitRecord,
}

impl Default for SessionFsm {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for SessionFsm {
    fn drop(&mut self) {
        self.clear_composition();
        self.last_commit.wipe();
        zeroize_vec_u8(&mut self.recent_ascii_tail);
        self.quotes.reset();
    }
}

impl SessionFsm {
    pub fn new() -> Self {
        Self {
            ascii_mode: false,
            ascii_punct: false,
            quotes: OtohaQuoteState::default(),
            last_key_was_digit: false,
            recent_ascii_tail: Vec::new(),
            en_turn: OtohaEnTurnState::default(),
            saw_ctrl_a: false,
            raw: String::new(),
            seg_start: 0,
            cursor: 0,
            confirmed: String::new(),
            display_preedit: String::new(),
            prev_syllable_cut: None,
            confirmed_pieces: Vec::new(),
            candidates: Vec::new(),
            readonly_notice: false,
            page_size: 5,
            selected_idx: 0,
            adaptive_candidate_count: false,
            sentence_count: 0,
            cycle_index: 0,
            tab_deep_search_enabled: false,
            tab_expanded: false,
            pending_expand_beam: false,
            hint_eligible: false,
            hint_revealed: false,
            hint_delay_ms: 400,
            keystrokes: 0,
            backspaces: 0,
            tab_cycles: 0,
            saw_hint_shown: false,
            last_abort_keystrokes: 0,
            last_abort_backspaces: 0,
            matrix_cfg: MatrixConfig::default(),
            matrix: MatrixUiState::new(),
            last_commit: FsmCommitRecord::default(),
        }
    }

    // --- 只读状态访问器 ---

    pub fn is_composing(&self) -> bool {
        !self.raw.is_empty()
    }

    pub fn raw(&self) -> &str {
        &self.raw
    }

    pub fn tail(&self) -> &str {
        let start = self.seg_start.min(self.raw.len());
        &self.raw[start..]
    }

    pub fn seg_start(&self) -> usize {
        self.seg_start
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn confirmed(&self) -> &str {
        &self.confirmed
    }

    pub fn display_preedit(&self) -> &str {
        &self.display_preedit
    }

    pub fn confirmed_pieces(&self) -> &[FsmConfirmedPiece] {
        &self.confirmed_pieces
    }

    pub fn candidates(&self) -> &[FsmCandidate] {
        &self.candidates
    }

    pub fn readonly_notice(&self) -> bool {
        self.readonly_notice
    }

    pub fn page_size(&self) -> usize {
        self.page_size
    }

    pub fn selected_idx(&self) -> usize {
        self.selected_idx
    }

    pub fn current_page(&self) -> usize {
        self.selected_idx / self.page_size.max(1)
    }

    pub fn page_offset(&self) -> usize {
        self.selected_idx % self.page_size.max(1)
    }

    pub fn sentence_count(&self) -> usize {
        self.sentence_count
    }

    pub fn cycle_index(&self) -> usize {
        self.cycle_index
    }

    /// 返回是否启用按首选整句长度逐步精简同页候选数量。
    pub fn adaptive_candidate_count(&self) -> bool {
        self.adaptive_candidate_count
    }

    /// 配置是否启用按首选整句长度逐步精简同页候选数量。
    pub fn set_adaptive_candidate_count(&mut self, enabled: bool) {
        self.adaptive_candidate_count = enabled;
    }

    /// 返回是否允许首次 Tab / 反引号轮换时请求后端宽束深搜。
    pub fn tab_deep_search_enabled(&self) -> bool {
        self.tab_deep_search_enabled
    }

    /// 配置是否允许首次 Tab / 反引号轮换时请求后端宽束深搜。
    pub fn set_tab_deep_search_enabled(&mut self, enabled: bool) {
        self.tab_deep_search_enabled = enabled;
        if !enabled {
            self.pending_expand_beam = false;
        }
    }

    /// 查询最近一次 `prepare_compose_request` 是否要求后端执行 Tab 宽束深搜扩展。
    pub fn want_expand_beam(&self) -> bool {
        self.pending_expand_beam
    }

    pub fn hint_eligible(&self) -> bool {
        self.hint_eligible
    }

    pub fn hint_revealed(&self) -> bool {
        self.hint_revealed
    }

    pub fn hint_delay_ms(&self) -> i32 {
        self.hint_delay_ms
    }

    pub fn keystrokes(&self) -> u64 {
        self.keystrokes
    }

    pub fn backspaces(&self) -> u64 {
        self.backspaces
    }

    pub fn tab_cycles(&self) -> u64 {
        self.tab_cycles
    }

    pub fn saw_hint_shown(&self) -> bool {
        self.saw_hint_shown
    }

    pub fn last_abort_keystrokes(&self) -> u64 {
        self.last_abort_keystrokes
    }

    pub fn last_abort_backspaces(&self) -> u64 {
        self.last_abort_backspaces
    }

    pub fn last_commit(&self) -> &FsmCommitRecord {
        &self.last_commit
    }

    pub fn recent_ascii_tail(&self) -> &[u8] {
        &self.recent_ascii_tail
    }

    pub fn matrix_config(&self) -> MatrixConfig {
        self.matrix_cfg
    }

    pub fn set_matrix_config(&mut self, cfg: MatrixConfig) {
        self.matrix_cfg = cfg;
    }

    pub fn matrix_state(&self) -> &MatrixUiState {
        &self.matrix
    }

    pub fn is_matrix_active(&self) -> bool {
        self.matrix.active
    }

    pub fn want_matrix(&self) -> bool {
        self.matrix.want_matrix
    }

    pub fn pinned_spans(&self) -> &[PinnedChunkSpan] {
        &self.matrix.pinned_spans
    }

    /// 灌入后端返回的二维矩阵载荷，重置各列滚动偏移并吸附游标至 `initial_focus`。
    pub fn apply_matrix_payload(&mut self, payload: ComposeMatrixPayload) {
        self.matrix.apply_payload(payload);
    }

    /// 收起二维矩阵视图回到单行候选条，不丢失 `raw` 与 `pinned_spans`。
    pub fn matrix_collapse(&mut self) {
        self.matrix.collapse();
    }

    /// 预留（`TODO(auto-punct-v1)`）：为指定候选写入自动标点预览文本。
    pub fn set_candidate_punctuated_text(&mut self, idx: usize, text: String) -> bool {
        let Some(c) = self.candidates.get_mut(idx) else {
            return false;
        };
        zeroize_string(&mut c.punctuated_text);
        c.punctuated_text = text;
        true
    }

    /// 鼠标点击二维矩阵单元格（`zone`/`col_idx`/`row_in_zone`）。
    pub fn matrix_click_cell(
        &mut self,
        zone: MatrixZone,
        col_idx: usize,
        row_in_zone: usize,
        shift_held: bool,
    ) -> FsmOutcome {
        self.last_commit.wipe();
        if !self.matrix.active || self.readonly_notice {
            return FsmOutcome::default();
        }
        let res = self.matrix.click_cell(
            zone,
            col_idx,
            row_in_zone,
            self.matrix_cfg.chunk_repredict_mode,
            shift_held,
        );
        if res.text_changed
            && let Some(c0) = self.candidates.first_mut()
        {
            zeroize_string(&mut c0.punctuated_text);
        }
        FsmOutcome {
            consumed: true,
            panel_changed: res.changed,
            need_compose: res.need_compose,
            ..FsmOutcome::default()
        }
    }

    /// 独立滚动二维矩阵单字列（仅影响 `col_idx`）。
    pub fn matrix_scroll_col(&mut self, col_idx: usize, delta: i32) -> bool {
        if !self.matrix.active {
            return false;
        }
        self.matrix.scroll_col(col_idx, delta)
    }

    // --- 生命周期与模式控制 ---

    /// 清空并物理擦除当前组句与候选缓冲（不改变中英文态与引号配对态）。
    pub fn clear_composition(&mut self) {
        zeroize_string(&mut self.raw);
        zeroize_string(&mut self.confirmed);
        zeroize_string(&mut self.display_preedit);
        for p in &mut self.confirmed_pieces {
            p.wipe();
        }
        self.confirmed_pieces.clear();
        for c in &mut self.candidates {
            c.wipe();
        }
        self.candidates.clear();
        self.seg_start = 0;
        self.cursor = 0;
        self.prev_syllable_cut = None;
        self.readonly_notice = false;
        self.selected_idx = 0;
        self.sentence_count = 0;
        self.cycle_index = 0;
        self.tab_expanded = false;
        self.pending_expand_beam = false;
        self.hint_eligible = false;
        self.hint_revealed = false;
        self.keystrokes = 0;
        self.backspaces = 0;
        self.tab_cycles = 0;
        self.saw_hint_shown = false;
        self.matrix.clear();
    }

    /// 清除编码与最近 ASCII 尾部及数字标志（与前端 `clearSession` 对齐）。
    pub fn clear_session(&mut self) -> bool {
        let had_raw = !self.raw.is_empty();
        self.clear_composition();
        self.last_key_was_digit = false;
        zeroize_vec_u8(&mut self.recent_ascii_tail);
        had_raw
    }

    /// 密码框 / 排除应用 / 失焦场景下的隐私重置（含引号、英文回合与 `saw_ctrl_a`）。
    pub fn clear_privacy_and_quotes(&mut self) -> bool {
        self.quotes.reset();
        self.en_turn = OtohaEnTurnState::default();
        self.saw_ctrl_a = false;
        self.last_commit.wipe();
        self.clear_session()
    }

    fn build_confirmed_canonical_prefix(&self) -> String {
        let mut out = String::with_capacity(self.confirmed.len());
        if self.confirmed_pieces.is_empty() {
            out.push_str(&self.confirmed);
            return out;
        }
        for piece in &self.confirmed_pieces {
            if piece.canonical_text.is_empty() {
                out.push_str(&piece.text);
            } else {
                out.push_str(&piece.canonical_text);
            }
        }
        out
    }

    /// 切换中英文模式（保留同窗口内成对引号状态，按需返回待提交的当前编码）。
    pub fn switch_ascii_mode(&mut self, new_ascii_mode: bool, commit_raw: bool) -> FsmOutcome {
        self.last_commit.wipe();
        let mut out = FsmOutcome::default();
        let flushed = self.en_turn.chars;
        if flush_en_turn(&mut self.en_turn) {
            out.en_turn_report_chars = flushed;
        }
        if commit_raw && !self.raw.is_empty() {
            let pure_raw_ascii = self.confirmed.is_empty();
            let tail = self.tail().to_string();
            let commit_text = if pure_raw_ascii {
                self.raw.clone()
            } else {
                format!("{}{}", self.confirmed, tail)
            };
            let canonical_text = if pure_raw_ascii {
                commit_text.clone()
            } else {
                format!("{}{}", self.build_confirmed_canonical_prefix(), tail)
            };
            self.last_commit = FsmCommitRecord {
                kind: FsmCommitKind::RawAscii,
                body_text: commit_text.clone(),
                commit_text,
                canonical_text,
                trailing_punct: String::new(),
                primary_source: "otoha_lex".to_string(),
                candidate_index: None,
                was_top1: false,
                punct_auto_commit: false,
                pure_raw_ascii,
                keystrokes: self.keystrokes,
                backspaces: self.backspaces,
                tab_cycles: self.tab_cycles,
                saw_hint_shown: self.saw_hint_shown,
                chunk_grid_used: self.matrix.used_in_session,
                auto_punct_commit: false,
                pieces: std::mem::take(&mut self.confirmed_pieces),
                picked: None,
            };
            self.clear_session();
            out.commit_kind = FsmCommitKind::RawAscii;
            out.need_clear_panel = true;
            out.need_notify_session_clear = true;
        }
        self.ascii_mode = new_ascii_mode;
        self.last_key_was_digit = false;
        zeroize_vec_u8(&mut self.recent_ascii_tail);
        out
    }

    /// 切换全/半角标点模式（复位成对引号与数字状态）。
    pub fn toggle_ascii_punct(&mut self) {
        self.ascii_punct = !self.ascii_punct;
        self.last_key_was_digit = false;
        self.quotes.reset();
        zeroize_vec_u8(&mut self.recent_ascii_tail);
    }

    /// 主动结算英文回合（切窗/重置时调用），返回已输入字符数。
    pub fn flush_en_turn_chars(&mut self) -> u32 {
        let c = self.en_turn.chars;
        if flush_en_turn(&mut self.en_turn) {
            c
        } else {
            0
        }
    }

    /// 同步高亮候选索引（如鼠标悬停/外部候选面板主动调整高亮时调用）。
    pub fn set_selected_idx(&mut self, idx: usize) {
        if self.candidates.is_empty() {
            self.selected_idx = 0;
        } else {
            self.selected_idx = idx.min(self.candidates.len() - 1);
        }
    }

    // --- 后端 compose 响应与定时器接入 ---

    /// 发起 `compose` 前调用：非轮换/非提示刷新时复位 `cycle_index` 与 `hint_revealed`，
    /// 返回 `(cycle_index, allow_hint)` 供前端填入 IPC 请求。
    pub fn prepare_compose_request(&mut self, is_cycle_or_hint: bool, cfg: &FsmConfig) -> (usize, bool) {
        if !is_cycle_or_hint {
            self.cycle_index = 0;
            self.tab_expanded = false;
            self.pending_expand_beam = false;
            self.hint_revealed = false;
        }
        if !self.matrix.active {
            self.matrix.want_matrix = false;
        }
        let allow_hint = self.hint_revealed || cfg.hint_delay_ms == 0;
        (self.cycle_index, allow_hint)
    }

    /// 应用后端 `compose` 成功响应；返回是否应启动停手提示定时器。
    #[allow(clippy::too_many_arguments)]
    pub fn apply_compose_response(
        &mut self,
        display_preedit: Option<String>,
        prev_syllable_cut: Option<usize>,
        candidates: Vec<FsmCandidate>,
        sentence_count: usize,
        hint_eligible: bool,
        hint_delay_ms: i32,
        is_cycle_or_hint: bool,
        cfg: &FsmConfig,
    ) -> bool {
        self.readonly_notice = false;
        zeroize_string(&mut self.display_preedit);
        self.display_preedit = display_preedit.unwrap_or_else(|| self.tail().to_string());
        self.prev_syllable_cut = prev_syllable_cut;
        for c in &mut self.candidates {
            c.wipe();
        }
        self.candidates = candidates;
        self.page_size = compute_effective_page_size(
            cfg.clamped_page_size(),
            self.adaptive_candidate_count,
            &self.candidates,
        );
        self.selected_idx = 0;
        self.sentence_count = sentence_count;
        if is_cycle_or_hint && self.pending_expand_beam {
            self.tab_expanded = true;
            self.pending_expand_beam = false;
            if self.sentence_count == 0 || self.cycle_index >= self.sentence_count {
                self.cycle_index = 0;
            }
        } else if !is_cycle_or_hint {
            self.tab_expanded = false;
            self.pending_expand_beam = false;
        } else if self.sentence_count > 0 && self.cycle_index >= self.sentence_count {
            self.cycle_index = 0;
        }
        self.hint_eligible = hint_eligible;
        self.hint_delay_ms = hint_delay_ms.clamp(0, 2000);
        if self.sentence_count >= 2 && !is_cycle_or_hint {
            self.hint_revealed = self.hint_eligible && self.hint_delay_ms == 0;
            if self.hint_revealed {
                self.saw_hint_shown = true;
            }
        } else if self.sentence_count < 2 {
            self.hint_eligible = false;
            self.hint_revealed = false;
        }
        if !self.matrix.active {
            self.matrix.stale = true;
        }
        self.should_schedule_hint_timer()
    }

    pub fn should_schedule_hint_timer(&self) -> bool {
        self.hint_eligible
            && !self.hint_revealed
            && self.hint_delay_ms > 0
            && self.cycle_index == 0
            && !self.raw.is_empty()
    }

    /// 停手提示定时器到期回调；返回 `true` 时前端应发起一次 `is_cycle_or_hint = true` 的 `compose`。
    pub fn on_hint_timer_fired(&mut self) -> bool {
        if self.raw.is_empty() || !self.hint_eligible || self.hint_revealed || self.cycle_index != 0
        {
            return false;
        }
        self.hint_revealed = true;
        self.saw_hint_shown = true;
        true
    }

    /// 进入离线 / 繁忙 / 无模型只读提示态。
    pub fn apply_readonly_notice(&mut self, label: String, comment: String) {
        for c in &mut self.candidates {
            c.wipe();
        }
        self.candidates.clear();
        self.sentence_count = 0;
        self.cycle_index = 0;
        self.tab_expanded = false;
        self.pending_expand_beam = false;
        self.hint_eligible = false;
        self.hint_revealed = false;
        self.readonly_notice = true;
        self.matrix.collapse();
        self.selected_idx = 0;
        let tail = self.tail().to_string();
        zeroize_string(&mut self.display_preedit);
        self.display_preedit = tail.clone();
        self.prev_syllable_cut = None;
        self.candidates.push(FsmCandidate {
            text: label,
            canonical_text: String::new(),
            comment,
            preedit: tail,
            source: "otoha_notice".to_string(),
            start: self.seg_start,
            end: self.raw.len(),
            underline_bytes: 0,
            learned_pinyin_key: String::new(),
            learned_word: String::new(),
            punctuated_text: String::new(),
        });
    }

    /// 原地遗忘自学习词条成功后调用，复位轮换序号。
    pub fn on_forget_succeeded(&mut self) {
        self.cycle_index = 0;
    }

    // --- 核心交互逻辑 ---

    /// 分类非预编辑直通态按键对共享前文池的影响，并维护 `saw_ctrl_a` 状态。
    pub fn classify_direct_context_key(&mut self, ev: FsmKeyEvent) -> (FsmDirectCtxAction, u8) {
        let has_alt_super = ev.has_alt_super();
        let has_ctrl = ev.has_ctrl();
        let is_ctrl_only = ev.is_ctrl_only();

        if is_ctrl_only
            && ev.key == FsmKeyCode::Ascii
            && matches!(ev.ascii_ch, b'a' | b'A')
        {
            self.saw_ctrl_a = true;
            return (FsmDirectCtxAction::None, 0);
        }
        let was_ctrl_a = self.saw_ctrl_a;
        self.saw_ctrl_a = false;

        if !has_alt_super && ev.key == FsmKeyCode::Return {
            return (FsmDirectCtxAction::Enter, 0);
        }

        if !has_alt_super && ev.key == FsmKeyCode::BackSpace {
            if has_ctrl || was_ctrl_a {
                return (
                    if was_ctrl_a {
                        FsmDirectCtxAction::CursorBreakClearedAll
                    } else {
                        FsmDirectCtxAction::CursorBreak
                    },
                    0,
                );
            }
            return (FsmDirectCtxAction::BareBackspace, 0);
        }

        if !has_alt_super && ev.key == FsmKeyCode::Delete {
            return (
                if was_ctrl_a {
                    FsmDirectCtxAction::CursorBreakClearedAll
                } else {
                    FsmDirectCtxAction::CursorBreak
                },
                0,
            );
        }

        if !has_alt_super
            && matches!(
                ev.key,
                FsmKeyCode::Left
                    | FsmKeyCode::Right
                    | FsmKeyCode::Up
                    | FsmKeyCode::Down
                    | FsmKeyCode::Home
                    | FsmKeyCode::End
                    | FsmKeyCode::PageUp
                    | FsmKeyCode::PageDown
            )
        {
            return (FsmDirectCtxAction::CursorBreak, 0);
        }

        let is_ctrl_redo = has_ctrl
            && !has_alt_super
            && ev.has_shift()
            && ev.key == FsmKeyCode::Ascii
            && matches!(ev.ascii_ch, b'z' | b'Z');
        if (is_ctrl_only
            && ev.key == FsmKeyCode::Ascii
            && matches!(ev.ascii_ch, b'v' | b'V' | b'z' | b'Z' | b'x' | b'X' | b'y' | b'Y'))
            || is_ctrl_redo
        {
            return (FsmDirectCtxAction::CursorBreak, 0);
        }

        if !has_ctrl
            && !has_alt_super
            && let Some(ch) = direct_printable_ascii(ev)
        {
            return (FsmDirectCtxAction::CommitAscii, ch);
        }
        (FsmDirectCtxAction::None, 0)
    }

    /// 选中指定全局索引的候选（支持鼠标点击、空格、数字键与标点顶屏）。
    pub fn select_candidate(
        &mut self,
        global_index: usize,
        trailing_punct: &str,
        punct_auto_commit: bool,
    ) -> FsmOutcome {
        self.last_commit.wipe();
        let mut out = FsmOutcome::default();
        if self.readonly_notice || global_index >= self.candidates.len() {
            return out;
        }
        let picked = self.candidates[global_index].clone();

        // 选中前缀词组且后方仍有未确认编码，先锁定前半段再续解尾段（严格要求 picked.end > seg_start 保证单调收敛）。
        if picked.end > self.seg_start
            && picked.end < self.raw.len()
            && self.raw.is_char_boundary(picked.end)
            && trailing_punct.is_empty()
        {
            let delta = picked.end.saturating_sub(self.seg_start);
            self.confirmed_pieces.push(FsmConfirmedPiece {
                text: picked.text.clone(),
                canonical_text: picked.canonical_text.clone(),
                preedit: picked.preedit.clone(),
                code_start: picked.start,
                code_end: picked.end,
                source: picked.source.clone(),
                candidate_index: global_index,
            });
            self.confirmed.push_str(&picked.text);
            self.seg_start = picked.end;
            self.cursor = self.raw.len();
            self.cycle_index = 0;
            self.sentence_count = 0;
            self.tab_expanded = false;
            self.pending_expand_beam = false;
            self.matrix.collapse();
            self.matrix.rebase_pins_by_delta(delta);
            out.consumed = true;
            out.need_compose = true;
            return out;
        }

        // 合并历史锁定段、当前选中项与未确认尾码，构建最终上屏与简体标准文本。
        let unconfirmed_tail = if picked.end > self.seg_start
            && picked.end < self.raw.len()
            && self.raw.is_char_boundary(picked.end)
        {
            &self.raw[picked.end..]
        } else {
            ""
        };
        let mut body_text = String::with_capacity(
            self.confirmed.len() + picked.text.len() + unconfirmed_tail.len(),
        );
        body_text.push_str(&self.confirmed);
        body_text.push_str(&picked.text);
        body_text.push_str(unconfirmed_tail);

        let mut commit_text = String::with_capacity(body_text.len() + trailing_punct.len());
        commit_text.push_str(&body_text);
        commit_text.push_str(trailing_punct);

        let mut canonical_all = String::with_capacity(commit_text.len());
        for piece in &self.confirmed_pieces {
            if piece.canonical_text.is_empty() {
                canonical_all.push_str(&piece.text);
            } else {
                canonical_all.push_str(&piece.canonical_text);
            }
        }
        if picked.canonical_text.is_empty() {
            canonical_all.push_str(&picked.text);
        } else {
            canonical_all.push_str(&picked.canonical_text);
        }
        canonical_all.push_str(unconfirmed_tail);
        canonical_all.push_str(trailing_punct);

        let primary_source =
            classify_primary_source(&self.confirmed_pieces, &picked.source).to_string();
        let was_top1 = self.confirmed_pieces.is_empty() && global_index == 0 && self.tab_cycles == 0;
        let kind = if punct_auto_commit {
            FsmCommitKind::PunctAutoCommit
        } else {
            FsmCommitKind::Candidate
        };

        let pieces = std::mem::take(&mut self.confirmed_pieces);
        let keystrokes = self.keystrokes;
        let backspaces = self.backspaces;
        let tab_cycles = self.tab_cycles;
        let saw_hint_shown = self.saw_hint_shown;
        let chunk_grid_used = self.matrix.used_in_session;

        self.clear_session();
        self.last_commit = FsmCommitRecord {
            kind,
            body_text,
            commit_text,
            canonical_text: canonical_all,
            trailing_punct: trailing_punct.to_string(),
            primary_source,
            candidate_index: Some(global_index),
            was_top1,
            punct_auto_commit,
            pure_raw_ascii: false,
            keystrokes,
            backspaces,
            tab_cycles,
            saw_hint_shown,
            chunk_grid_used,
            auto_punct_commit: false,
            pieces,
            picked: Some(picked),
        };

        out.consumed = true;
        out.commit_kind = kind;
        out.need_clear_panel = true;
        out.need_notify_session_clear = true;
        out
    }

    /// 处理单次非释放实体按键事件（隐私/排除应用与裸 Shift 切模式由宿主薄壳前置处理）。
    pub fn on_key(&mut self, ev: FsmKeyEvent, cfg: &FsmConfig) -> FsmOutcome {
        self.last_commit.wipe();
        self.page_size = compute_effective_page_size(
            cfg.clamped_page_size(),
            self.adaptive_candidate_count,
            &self.candidates,
        );
        let mut out = FsmOutcome::default();

        // 1. 组句中途按下 CapsLock：提交当前已键入编码并清理会话，放行 CapsLock 供系统切换大写锁定。
        if ev.key == FsmKeyCode::CapsLock {
            if !self.raw.is_empty() {
                let pure_raw_ascii = self.confirmed.is_empty();
                let tail = self.tail().to_string();
                let commit_text = if pure_raw_ascii {
                    self.raw.clone()
                } else {
                    format!("{}{}", self.confirmed, tail)
                };
                let canonical_text = if pure_raw_ascii {
                    commit_text.clone()
                } else {
                    format!("{}{}", self.build_confirmed_canonical_prefix(), tail)
                };
                self.last_commit = FsmCommitRecord {
                    kind: FsmCommitKind::CapsLockRaw,
                    body_text: commit_text.clone(),
                    commit_text,
                    canonical_text,
                    trailing_punct: String::new(),
                    primary_source: "otoha_lex".to_string(),
                    candidate_index: None,
                    was_top1: false,
                    punct_auto_commit: false,
                    pure_raw_ascii,
                    keystrokes: self.keystrokes,
                    backspaces: self.backspaces,
                    tab_cycles: self.tab_cycles,
                    saw_hint_shown: self.saw_hint_shown,
                    chunk_grid_used: self.matrix.used_in_session,
                    auto_punct_commit: false,
                    pieces: std::mem::take(&mut self.confirmed_pieces),
                    picked: None,
                };
                self.clear_session();
                out.commit_kind = FsmCommitKind::CapsLockRaw;
                out.need_clear_panel = true;
                out.need_notify_session_clear = true;
            }
            return out;
        }

        // 2. 英文模式：直通并维护前文动作与英文回合计数。
        if self.ascii_mode {
            self.last_key_was_digit = false;
            let (act, ch) = self.classify_direct_context_key(ev);
            out.direct_ctx_action = act;
            out.direct_ctx_ascii = ch;
            if !ev.has_cas() {
                match ev.key {
                    FsmKeyCode::Return => {
                        out.en_turn_report_chars = self.flush_en_turn_chars();
                        zeroize_vec_u8(&mut self.recent_ascii_tail);
                    }
                    FsmKeyCode::Escape => {
                        on_en_turn_key(&mut self.en_turn, OtohaEnTurnKeyKind::Escape, ev.now_us);
                        zeroize_vec_u8(&mut self.recent_ascii_tail);
                    }
                    FsmKeyCode::Space => {
                        on_en_turn_key(&mut self.en_turn, OtohaEnTurnKeyKind::Space, ev.now_us);
                        zeroize_vec_u8(&mut self.recent_ascii_tail);
                    }
                    FsmKeyCode::BackSpace => {
                        on_en_turn_key(
                            &mut self.en_turn,
                            OtohaEnTurnKeyKind::BackSpace,
                            ev.now_us,
                        );
                        zeroize_vec_u8(&mut self.recent_ascii_tail);
                    }
                    _ => {
                        if let Some(ch) = direct_printable_ascii(ev)
                            && (0x21..0x7f).contains(&ch)
                        {
                            let prev_chars = self.en_turn.chars;
                            if on_en_turn_key(
                                &mut self.en_turn,
                                OtohaEnTurnKeyKind::Printable,
                                ev.now_us,
                            ) {
                                out.en_turn_report_chars = if self.en_turn.chars == 0 {
                                    prev_chars.saturating_add(1)
                                } else {
                                    prev_chars
                                };
                            }
                        }
                    }
                }
            }
            return out;
        }

        // 3. Ctrl+. 快速切换全/半角标点。
        if ev.is_ctrl_only() && ev.key == FsmKeyCode::Ascii && ev.ascii_ch == b'.' {
            self.toggle_ascii_punct();
            out.consumed = true;
            out.punct_mode_toggled = true;
            return out;
        }

        // 4. 修饰组合键分流（组句态允许 Ctrl+BackSpace、Ctrl+Delete、Ctrl+Left/Right/Home/End、矩阵热键与已启用的 Ctrl+Enter）。
        let ctrl_only = ev.is_ctrl_only();
        let ctrl_only_bs =
            !self.raw.is_empty() && ev.key == FsmKeyCode::BackSpace && ev.has_ctrl() && !ev.has_alt_super();
        let ctrl_only_del =
            !self.raw.is_empty() && ev.key == FsmKeyCode::Delete && ev.has_ctrl() && !ev.has_alt_super();
        let ctrl_only_cursor = !self.raw.is_empty()
            && ctrl_only
            && matches!(
                ev.key,
                FsmKeyCode::Left | FsmKeyCode::Right | FsmKeyCode::Home | FsmKeyCode::End
            );
        let ctrl_only_matrix = !self.raw.is_empty()
            && ctrl_only
            && ((ev.key == FsmKeyCode::Down
                && self.matrix_cfg.chunk_grid_enabled
                && self.matrix_cfg.chunk_grid_trigger_key == MatrixTriggerKey::CtrlDown)
                || (ev.key == FsmKeyCode::Up && self.matrix.active));
        let ctrl_only_auto_punct = !self.raw.is_empty()
            && !self.readonly_notice
            && ctrl_only
            && self.matrix_cfg.auto_punct_enabled
            && self.matrix_cfg.auto_punct_commit_key == AutoPunctCommitKey::CtrlEnter
            && ev.key == FsmKeyCode::Return;
        if ev.has_cas()
            && !ctrl_only_bs
            && !ctrl_only_del
            && !ctrl_only_cursor
            && !ctrl_only_matrix
            && !ctrl_only_auto_punct
        {
            if self.raw.is_empty() {
                let (act, ch) = self.classify_direct_context_key(ev);
                out.direct_ctx_action = act;
                out.direct_ctx_ascii = ch;
            }
            self.last_key_was_digit = false;
            zeroize_vec_u8(&mut self.recent_ascii_tail);
            return out;
        }

        // 5. 空输入态。
        if self.raw.is_empty() {
            return self.on_key_empty(ev, cfg);
        }

        // 5.5 预留：自动断句加标点上屏热键（单行态与二维矩阵态均适用；关闭时原样放行给宿主应用）。
        if !self.readonly_notice && self.matches_auto_punct_key(ev) {
            if !self.matrix_cfg.auto_punct_enabled {
                return out;
            }
            return self.handle_auto_punct_commit();
        }

        // 5.6 二维矩阵激活态：优先交由矩阵游标状态机接管。
        if self.matrix.active {
            return self.on_key_matrix(ev, ctrl_only, ctrl_only_bs);
        }

        // 5.7 展开二维修订矩阵热键（组句态、非只读提示、非工具模式、且已收到候选响应）。
        if !self.readonly_notice
            && !self.in_tool_mode(cfg)
            && !self.candidates.is_empty()
            && self.matches_matrix_trigger(ev, cfg)
        {
            let need_fetch = self.matrix.enter();
            out.consumed = true;
            out.panel_changed = true;
            out.need_compose = need_fetch;
            return out;
        }

        // 6. 组句中：Escape / BackSpace / Delete / Return。
        if ev.key == FsmKeyCode::Escape {
            self.last_abort_keystrokes = self.keystrokes;
            self.last_abort_backspaces = self.backspaces;
            self.clear_session();
            out.consumed = true;
            out.aborted = true;
            out.need_clear_panel = true;
            out.need_notify_session_clear = true;
            return out;
        }

        if ev.key == FsmKeyCode::BackSpace {
            // Shift+BackSpace：仅当高亮候选为自学习词条时触发原地遗忘，否则平滑退化为普通退格。
            if ev.has_shift()
                && !ev.has_cas()
                && !self.readonly_notice
                && let Some(c) = self.candidates.get(self.selected_idx)
                && c.is_learned()
            {
                out.consumed = true;
                out.has_forget = true;
                out.forget_candidate_idx = self.selected_idx;
                return out;
            }
            self.prune_pins_for_backspace(ctrl_only_bs);
            return self.handle_backspace(ctrl_only_bs);
        }

        if ev.key == FsmKeyCode::Delete {
            let forget_mod = (ev.has_ctrl() || ev.has_shift()) && !ev.has_alt_super();
            if forget_mod {
                out.consumed = true;
                if !self.readonly_notice
                    && let Some(c) = self.candidates.get(self.selected_idx)
                    && c.is_learned()
                {
                    out.has_forget = true;
                    out.forget_candidate_idx = self.selected_idx;
                }
                return out;
            }
            self.prune_pins_for_delete();
            return self.handle_forward_delete();
        }

        if ev.key == FsmKeyCode::Return {
            return self.handle_return();
        }

        // 7. 预编辑光标移动（竖排模式支持 Left/Right/Home/End；横排模式支持 Home/End 与 Ctrl+Left/Right）。
        if let Some(cursor_out) = self.try_handle_cursor_move(ev, cfg, ctrl_only) {
            return cursor_out;
        }

        // 8. 计算器与 Unicode `u+` 编码续写。
        if let Some(tool_out) = self.try_handle_tool_input(ev, cfg) {
            return tool_out;
        }

        // 9. 双拼分号韵母键（仅当前音节处于偶数韵母位时作为编码插入；奇数声母位交由后续标点顶屏处理）与常规编码字母 / 撇号。
        let in_tool_mode = self.in_tool_mode(cfg);
        if !in_tool_mode
            && ev.key == FsmKeyCode::Ascii
            && ev.ascii_ch == b';'
            && !ev.has_shift()
            && cfg.scheme_uses_semicolon
        {
            let before_cursor = &self.raw[self.seg_start..self.cursor];
            let since_quote = before_cursor
                .rsplit_once('\'')
                .map_or(before_cursor, |(_, tail)| tail);
            // 前导未分隔字符数为奇数时，本次 `;` 落在双拼第二键（韵母位），如 `k;` -> `king`/`ting`；
            // 为偶数时（如 `jb` 或 `k;` 之后），`;` 落在下一音节声母位，放行给标点一键顶屏（输出 `；`）。
            if since_quote.len() % 2 == 1 {
                self.prune_pins_for_insert_at_cursor();
                self.insert_at_cursor(';');
                self.keystrokes = self.keystrokes.saturating_add(1);
                out.consumed = true;
                out.need_compose = true;
                return out;
            }
        }
        if ev.key == FsmKeyCode::Ascii
            && !ev.has_shift()
            && (ev.ascii_ch.is_ascii_lowercase() || (!in_tool_mode && ev.ascii_ch == b'\''))
        {
            self.prune_pins_for_insert_at_cursor();
            self.insert_at_cursor(ev.ascii_ch as char);
            self.keystrokes = self.keystrokes.saturating_add(1);
            out.consumed = true;
            out.need_compose = true;
            return out;
        }

        // 10. 离线或无模型只读提示态下拦截空格与选词数字键，防止提示文案误上屏。
        if self.readonly_notice
            && (ev.key == FsmKeyCode::Space || match_candidate_digit_index(ev).is_some())
        {
            out.consumed = true;
            return out;
        }

        // 11. 候选列表存在时的选词、翻页、导航、以词定字、整句轮换与标点顶屏。
        if !self.candidates.is_empty()
            && !self.readonly_notice
            && let Some(cand_out) = self.try_handle_candidate_key(ev, cfg)
        {
            return cand_out;
        }

        // 12. 组句期间吞掉未映射的其它字符，防止中途漏字打断编码。
        out.consumed = true;
        out
    }

    fn on_key_empty(&mut self, ev: FsmKeyEvent, cfg: &FsmConfig) -> FsmOutcome {
        let mut out = FsmOutcome::default();

        // 大写锁定激活时，字母与标点统一直通。
        if ev.has_capslock() {
            let (act, ch) = self.classify_direct_context_key(ev);
            out.direct_ctx_action = act;
            out.direct_ctx_ascii = ch;
            self.last_key_was_digit = false;
            zeroize_vec_u8(&mut self.recent_ascii_tail);
            return out;
        }

        // 数字键直通并记录数字态与最近 ASCII 尾部（支撑 `3.14` / `12:30` 智能半角标点）。
        if !ev.has_shift() {
            let digit_ch = match ev.key {
                FsmKeyCode::Ascii if ev.ascii_ch.is_ascii_digit() => Some(ev.ascii_ch),
                FsmKeyCode::KeypadDigit if ev.ascii_ch.is_ascii_digit() => Some(ev.ascii_ch),
                _ => None,
            };
            if let Some(d) = digit_ch {
                self.last_key_was_digit = true;
                record_recent_ascii_tail(&mut self.recent_ascii_tail, &[d]);
                out.direct_ctx_action = FsmDirectCtxAction::CommitAscii;
                out.direct_ctx_ascii = d;
                return out;
            }
        }

        // 数字后 `.` / `:` 与 URL/主机协议前缀后 `:` 保持半角标点。
        if !self.ascii_punct
            && cfg.smart_number_punct
            && ev.key == FsmKeyCode::Ascii
            && ((self.last_key_was_digit && matches!(ev.ascii_ch, b'.' | b':'))
                || (ev.ascii_ch == b':' && is_protocol_colon_prefix(&self.recent_ascii_tail)))
        {
            self.last_key_was_digit = false;
            zeroize_vec_u8(&mut self.recent_ascii_tail);
            let p = if ev.ascii_ch == b'.' { "." } else { ":" };
            self.set_punct_commit(p);
            out.consumed = true;
            out.commit_kind = FsmCommitKind::Punct;
            return out;
        }

        self.last_key_was_digit = false;

        // `=` 启动计算器。
        if ev.key == FsmKeyCode::Ascii
            && ev.ascii_ch == b'='
            && !ev.has_shift()
            && cfg.tools_calculator
        {
            zeroize_vec_u8(&mut self.recent_ascii_tail);
            self.raw.push('=');
            self.cursor = self.raw.len();
            out.consumed = true;
            out.need_compose = true;
            return out;
        }

        // 小写字母启动拼写。
        if ev.key == FsmKeyCode::Ascii && ev.ascii_ch.is_ascii_lowercase() && !ev.has_shift() {
            zeroize_vec_u8(&mut self.recent_ascii_tail);
            self.raw.push(ev.ascii_ch as char);
            self.cursor = self.raw.len();
            self.keystrokes = self.keystrokes.saturating_add(1);
            out.consumed = true;
            out.need_compose = true;
            return out;
        }

        // 全角中文标点直出。
        if !self.ascii_punct
            && ev.key == FsmKeyCode::Ascii
            && (0x20..0x7f).contains(&ev.ascii_ch)
            && let Some(punct) = map_cn_punctuation_with_brace_mode(
                ev.ascii_ch,
                Some(&mut self.quotes),
                OtohaBracePunctMode::from_u8(cfg.brace_punct_mode),
            )
        {
            zeroize_vec_u8(&mut self.recent_ascii_tail);
            self.set_punct_commit(punct);
            out.consumed = true;
            out.commit_kind = FsmCommitKind::Punct;
            return out;
        }

        // 其余按键直通：维护直通前文动作与最近 ASCII 尾部。
        let (act, ch) = self.classify_direct_context_key(ev);
        out.direct_ctx_action = act;
        out.direct_ctx_ascii = ch;
        if let Some(p) = direct_printable_ascii(ev) {
            record_recent_ascii_tail(&mut self.recent_ascii_tail, &[p]);
        } else {
            zeroize_vec_u8(&mut self.recent_ascii_tail);
        }
        out
    }

    fn set_punct_commit(&mut self, punct: &str) {
        self.last_commit = FsmCommitRecord {
            kind: FsmCommitKind::Punct,
            body_text: punct.to_string(),
            commit_text: punct.to_string(),
            canonical_text: punct.to_string(),
            trailing_punct: String::new(),
            primary_source: "otoha_lex".to_string(),
            candidate_index: None,
            was_top1: true,
            punct_auto_commit: false,
            pure_raw_ascii: false,
            keystrokes: 0,
            backspaces: 0,
            tab_cycles: 0,
            saw_hint_shown: false,
            chunk_grid_used: false,
            auto_punct_commit: false,
            pieces: Vec::new(),
            picked: None,
        };
    }

    /// 判断按键是否匹配矩阵展开热键。
    ///
    /// - `Tab` / `ShiftTab` 被显式设为触发键时优先于 `FsmCycleKey::Tab` 整句轮换。
    /// - `Down` 仅在横排候选条（`cfg.horizontal_nav == true`）下展开矩阵，避免在竖排模式下静默破坏上下导航。
    fn matches_matrix_trigger(&self, ev: FsmKeyEvent, cfg: &FsmConfig) -> bool {
        if !self.matrix_cfg.chunk_grid_enabled {
            return false;
        }
        match self.matrix_cfg.chunk_grid_trigger_key {
            MatrixTriggerKey::CtrlDown => ev.key == FsmKeyCode::Down && ev.is_ctrl_only(),
            MatrixTriggerKey::Tab => {
                ev.key == FsmKeyCode::Tab && !ev.has_cas() && !ev.has_shift()
            }
            MatrixTriggerKey::Down => {
                cfg.horizontal_nav && ev.key == FsmKeyCode::Down && !ev.has_cas() && !ev.has_shift()
            }
            MatrixTriggerKey::ShiftTab => {
                !ev.has_cas()
                    && (ev.key == FsmKeyCode::IsoLeftTab
                        || (ev.key == FsmKeyCode::Tab && ev.has_shift()))
            }
            MatrixTriggerKey::Off => false,
        }
    }

    fn matches_auto_punct_key(&self, ev: FsmKeyEvent) -> bool {
        match self.matrix_cfg.auto_punct_commit_key {
            AutoPunctCommitKey::CtrlEnter => ev.key == FsmKeyCode::Return && ev.is_ctrl_only(),
            AutoPunctCommitKey::ShiftSpace => {
                ev.key == FsmKeyCode::Space && !ev.has_cas() && ev.has_shift()
            }
            AutoPunctCommitKey::Off => false,
        }
    }

    fn prune_pins_for_insert_at_cursor(&mut self) {
        let seg_start = self.seg_start.min(self.raw.len());
        let cur = self.cursor.clamp(seg_start, self.raw.len());
        let rel = cur - seg_start;
        self.matrix.prune_pins_from_rel_byte(rel);
    }

    fn prune_pins_for_backspace(&mut self, ctrl_only_bs: bool) {
        let seg_start = self.seg_start.min(self.raw.len());
        let cur = self.cursor.clamp(seg_start, self.raw.len());
        if cur > seg_start {
            let rel_del_start = if ctrl_only_bs && cur == self.raw.len() {
                let tail_len = self.raw.len() - seg_start;
                match self.prev_syllable_cut {
                    Some(cut) if cut < tail_len => cut,
                    _ => tail_len.saturating_sub(1),
                }
            } else {
                cur - 1 - seg_start
            };
            self.matrix.prune_pins_from_rel_byte(rel_del_start);
        } else if !self.confirmed_pieces.is_empty() {
            self.matrix.clear_pins();
        }
    }

    fn prune_pins_for_delete(&mut self) {
        let seg_start = self.seg_start.min(self.raw.len());
        let cur = self.cursor.clamp(seg_start, self.raw.len());
        if cur < self.raw.len() {
            self.matrix.prune_pins_from_rel_byte(cur - seg_start);
        }
    }

    fn commit_matrix_row0(&mut self, auto_punct_applied: bool, punct_override: Option<String>) -> FsmOutcome {
        let row0 = self
            .matrix
            .matrix
            .as_ref()
            .map(ComposeMatrixPayload::row0_text)
            .filter(|s| !s.is_empty())
            .or_else(|| self.candidates.first().map(|c| c.text.clone()))
            .unwrap_or_default();
        let body = punct_override.unwrap_or(row0);
        let mut commit_text = String::with_capacity(self.confirmed.len() + body.len());
        commit_text.push_str(&self.confirmed);
        commit_text.push_str(&body);
        let mut canonical_text = self.build_confirmed_canonical_prefix();
        canonical_text.push_str(&body);
        let primary_source =
            classify_primary_source(&self.confirmed_pieces, "otoha").to_string();
        let pieces = std::mem::take(&mut self.confirmed_pieces);
        let keystrokes = self.keystrokes;
        let backspaces = self.backspaces;
        let tab_cycles = self.tab_cycles;
        let saw_hint_shown = self.saw_hint_shown;

        self.clear_session();
        self.last_commit = FsmCommitRecord {
            kind: FsmCommitKind::Candidate,
            body_text: commit_text.clone(),
            commit_text,
            canonical_text,
            trailing_punct: String::new(),
            primary_source,
            candidate_index: Some(0),
            was_top1: false,
            punct_auto_commit: false,
            pure_raw_ascii: false,
            keystrokes,
            backspaces,
            tab_cycles,
            saw_hint_shown,
            chunk_grid_used: true,
            auto_punct_commit: auto_punct_applied,
            pieces,
            picked: None,
        };
        FsmOutcome {
            consumed: true,
            commit_kind: FsmCommitKind::Candidate,
            need_clear_panel: true,
            need_notify_session_clear: true,
            ..FsmOutcome::default()
        }
    }

    fn handle_auto_punct_commit(&mut self) -> FsmOutcome {
        // TODO(auto-punct-v1): when the loaded OMP v2.0 model carries `auto_punct_v1`
        // weights (`punct.safetensors`), apply model-predicted punctuation from `punctuated_text`.
        if self.matrix.active {
            if matches!(self.matrix.zone, MatrixZone::WordRows | MatrixZone::CharRows) {
                let res = self
                    .matrix
                    .confirm_current(MatrixRepredictMode::Explicit, true);
                if res.text_changed
                    && let Some(c0) = self.candidates.first_mut()
                {
                    zeroize_string(&mut c0.punctuated_text);
                }
            }
            let row0 = self
                .matrix
                .matrix
                .as_ref()
                .map(ComposeMatrixPayload::row0_text)
                .filter(|s| !s.is_empty());
            let punct_text = self.candidates.first().and_then(|c| {
                if c.punctuated_text.is_empty() {
                    return None;
                }
                let row0_matches = match row0.as_deref() {
                    Some(r) => r == c.text,
                    None => true,
                };
                (row0_matches && !self.matrix.want_matrix_repredict)
                    .then(|| c.punctuated_text.clone())
            });
            let applied = punct_text.is_some();
            return self.commit_matrix_row0(applied, punct_text);
        }
        if self.candidates.is_empty() {
            return FsmOutcome {
                consumed: true,
                ..FsmOutcome::default()
            };
        }
        let cur_global = self.selected_idx.min(self.candidates.len() - 1);
        let punct_text = {
            let c = &self.candidates[cur_global];
            (!c.punctuated_text.is_empty()).then(|| c.punctuated_text.clone())
        };
        if let Some(pt) = punct_text {
            let mut picked = self.candidates[cur_global].clone();
            picked.text = pt.clone();
            let mut commit_text = String::with_capacity(self.confirmed.len() + pt.len());
            commit_text.push_str(&self.confirmed);
            commit_text.push_str(&pt);
            let mut canonical_text = self.build_confirmed_canonical_prefix();
            if picked.canonical_text.is_empty() {
                canonical_text.push_str(&pt);
            } else {
                canonical_text.push_str(&picked.canonical_text);
            }
            let primary_source =
                classify_primary_source(&self.confirmed_pieces, &picked.source).to_string();
            let pieces = std::mem::take(&mut self.confirmed_pieces);
            let keystrokes = self.keystrokes;
            let backspaces = self.backspaces;
            let tab_cycles = self.tab_cycles;
            let saw_hint_shown = self.saw_hint_shown;
            let chunk_grid_used = self.matrix.used_in_session;

            self.clear_session();
            self.last_commit = FsmCommitRecord {
                kind: FsmCommitKind::Candidate,
                body_text: commit_text.clone(),
                commit_text,
                canonical_text,
                trailing_punct: String::new(),
                primary_source,
                candidate_index: Some(cur_global),
                was_top1: false,
                punct_auto_commit: false,
                pure_raw_ascii: false,
                keystrokes,
                backspaces,
                tab_cycles,
                saw_hint_shown,
                chunk_grid_used,
                auto_punct_commit: true,
                pieces,
                picked: Some(picked),
            };
            return FsmOutcome {
                consumed: true,
                commit_kind: FsmCommitKind::Candidate,
                need_clear_panel: true,
                need_notify_session_clear: true,
                ..FsmOutcome::default()
            };
        }
        self.select_candidate(cur_global, "", false)
    }

    fn on_key_matrix(
        &mut self,
        ev: FsmKeyEvent,
        ctrl_only: bool,
        ctrl_only_bs: bool,
    ) -> FsmOutcome {
        let mut out = FsmOutcome {
            consumed: true,
            ..FsmOutcome::default()
        };

        // Esc 或 Ctrl+Up：收起矩阵退回单行条，不丢失 raw 与 pinned_spans；若存在静态本地编辑则同步 candidates[0] 并请求重算。
        if ev.key == FsmKeyCode::Escape || (ctrl_only && ev.key == FsmKeyCode::Up) {
            let was_dirty = self.matrix.dirty_static_edit;
            let row0 = was_dirty
                .then(|| {
                    self.matrix
                        .matrix
                        .as_ref()
                        .map(ComposeMatrixPayload::row0_text)
                        .filter(|s| !s.is_empty())
                })
                .flatten();
            self.matrix.collapse();
            if was_dirty {
                self.matrix.dirty_static_edit = false;
                if let (Some(text), Some(c0)) = (row0, self.candidates.first_mut()) {
                    zeroize_string(&mut c0.text);
                    c0.text = text;
                    zeroize_string(&mut c0.canonical_text);
                    zeroize_string(&mut c0.punctuated_text);
                }
                out.need_compose = true;
            }
            out.panel_changed = true;
            return out;
        }

        // Space：若焦点位于词组备选区或单字分裂区，先选定当前高亮词/字写入第 0 行，再立即整句上屏（记录 chunk_grid_used = true）。
        if ev.key == FsmKeyCode::Space {
            if matches!(self.matrix.zone, MatrixZone::WordRows | MatrixZone::CharRows) {
                let res = self
                    .matrix
                    .confirm_current(MatrixRepredictMode::Explicit, true);
                if res.text_changed
                    && let Some(c0) = self.candidates.first_mut()
                {
                    zeroize_string(&mut c0.punctuated_text);
                }
            }
            return self.commit_matrix_row0(false, None);
        }

        // Enter / Shift+Enter：确认当前单元格（HeaderRow0 切锁、WordRows/CharRows 选词/选字）。
        if ev.key == FsmKeyCode::Return && !ev.has_cas() {
            let res = self
                .matrix
                .confirm_current(self.matrix_cfg.chunk_repredict_mode, ev.has_shift());
            if res.text_changed
                && let Some(c0) = self.candidates.first_mut()
            {
                zeroize_string(&mut c0.punctuated_text);
            }
            out.panel_changed = res.changed;
            out.need_compose = res.need_compose;
            return out;
        }

        // 二维游标导航与单列独立滚动。
        if !ev.has_cas() {
            match ev.key {
                FsmKeyCode::Left => {
                    out.panel_changed = self.matrix.move_left();
                    return out;
                }
                FsmKeyCode::Right => {
                    out.panel_changed = self.matrix.move_right();
                    return out;
                }
                FsmKeyCode::Up => {
                    out.panel_changed = self.matrix.move_up();
                    return out;
                }
                FsmKeyCode::Down => {
                    out.panel_changed = self.matrix.move_down();
                    return out;
                }
                FsmKeyCode::Home => {
                    out.panel_changed = self.matrix.move_home();
                    return out;
                }
                FsmKeyCode::End => {
                    out.panel_changed = self.matrix.move_end();
                    return out;
                }
                FsmKeyCode::PageDown => {
                    if self.matrix.zone == MatrixZone::CharRows {
                        out.panel_changed = self
                            .matrix
                            .scroll_col(self.matrix.col_idx, VISIBLE_CHAR_ROWS as i32);
                    }
                    return out;
                }
                FsmKeyCode::PageUp => {
                    if self.matrix.zone == MatrixZone::CharRows {
                        out.panel_changed = self
                            .matrix
                            .scroll_col(self.matrix.col_idx, -(VISIBLE_CHAR_ROWS as i32));
                    }
                    return out;
                }
                FsmKeyCode::Ascii if !ev.has_shift() && ev.ascii_ch == b'=' => {
                    if self.matrix.zone == MatrixZone::CharRows {
                        out.panel_changed = self
                            .matrix
                            .scroll_col(self.matrix.col_idx, VISIBLE_CHAR_ROWS as i32);
                    }
                    return out;
                }
                FsmKeyCode::Ascii if !ev.has_shift() && ev.ascii_ch == b'-' => {
                    if self.matrix.zone == MatrixZone::CharRows {
                        out.panel_changed = self
                            .matrix
                            .scroll_col(self.matrix.col_idx, -(VISIBLE_CHAR_ROWS as i32));
                    }
                    return out;
                }
                _ => {}
            }
        }

        // BackSpace / Delete：收起矩阵、仅裁剪受波及 pinned_spans，并正常继续编辑拼音。
        if ev.key == FsmKeyCode::BackSpace {
            self.matrix.collapse();
            self.prune_pins_for_backspace(ctrl_only_bs);
            return self.handle_backspace(ctrl_only_bs);
        }
        if ev.key == FsmKeyCode::Delete {
            self.matrix.collapse();
            self.prune_pins_for_delete();
            return self.handle_forward_delete();
        }

        // 矩阵激活态下忽略字母、撇号与双拼韵母位分号等编码输入，避免误改原编码或意外退出矩阵。
        out
    }

    fn pop_last_confirmed_piece(&mut self, cursor_to_piece_end: bool) {
        let Some(mut last) = self.confirmed_pieces.pop() else {
            return;
        };
        if self.confirmed.len() >= last.text.len() {
            let new_len = self.confirmed.len() - last.text.len();
            if self.confirmed.is_char_boundary(new_len) {
                self.confirmed.truncate(new_len);
            } else {
                zeroize_string(&mut self.confirmed);
            }
        } else {
            zeroize_string(&mut self.confirmed);
        }
        self.seg_start = last.code_start.min(self.raw.len());
        self.cursor = if cursor_to_piece_end {
            last.code_end.min(self.raw.len())
        } else {
            self.raw.len()
        };
        last.wipe();
    }

    fn handle_backspace(&mut self, ctrl_only_bs: bool) -> FsmOutcome {
        let mut out = FsmOutcome {
            consumed: true,
            ..FsmOutcome::default()
        };
        self.backspaces = self.backspaces.saturating_add(1);
        let seg_start = self.seg_start.min(self.raw.len());
        let cur = self.cursor.clamp(seg_start, self.raw.len());
        if cur > seg_start {
            if ctrl_only_bs && cur == self.raw.len() {
                let tail_len = self.raw.len() - seg_start;
                let next_tail = match self.prev_syllable_cut {
                    Some(cut) if cut < tail_len => cut,
                    _ => tail_len.saturating_sub(1),
                };
                self.raw.truncate(seg_start + next_tail);
                self.cursor = self.raw.len();
            } else {
                self.raw.remove(cur - 1);
                self.cursor = cur - 1;
            }
            if self.seg_start == self.raw.len() {
                self.pop_last_confirmed_piece(false);
            }
        } else if !self.confirmed_pieces.is_empty() {
            self.pop_last_confirmed_piece(true);
        }

        if self.raw.is_empty() {
            self.clear_session();
            out.need_clear_panel = true;
            out.need_notify_session_clear = true;
        } else {
            out.need_compose = true;
        }
        out
    }

    fn handle_forward_delete(&mut self) -> FsmOutcome {
        let mut out = FsmOutcome {
            consumed: true,
            ..FsmOutcome::default()
        };
        let seg_start = self.seg_start.min(self.raw.len());
        let cur = self.cursor.clamp(seg_start, self.raw.len());
        if cur < self.raw.len() {
            self.backspaces = self.backspaces.saturating_add(1);
            self.raw.remove(cur);
            self.cursor = cur.min(self.raw.len());
            if self.seg_start == self.raw.len() {
                self.pop_last_confirmed_piece(false);
            }
            if self.raw.is_empty() {
                self.clear_session();
                out.need_clear_panel = true;
                out.need_notify_session_clear = true;
            } else {
                out.need_compose = true;
            }
        }
        out
    }

    fn handle_return(&mut self) -> FsmOutcome {
        let pure_raw_ascii = self.confirmed.is_empty();
        let tail = self.tail().to_string();
        let commit_text = if pure_raw_ascii {
            self.raw.clone()
        } else {
            format!("{}{}", self.confirmed, tail)
        };
        let canonical_text = if pure_raw_ascii {
            commit_text.clone()
        } else {
            format!("{}{}", self.build_confirmed_canonical_prefix(), tail)
        };
        let pieces = std::mem::take(&mut self.confirmed_pieces);
        let keystrokes = self.keystrokes;
        let backspaces = self.backspaces;
        let tab_cycles = self.tab_cycles;
        let saw_hint_shown = self.saw_hint_shown;

        self.clear_session();
        if pure_raw_ascii {
            record_recent_ascii_tail(&mut self.recent_ascii_tail, commit_text.as_bytes());
        }
        self.last_commit = FsmCommitRecord {
            kind: FsmCommitKind::RawAscii,
            body_text: commit_text.clone(),
            commit_text,
            canonical_text,
            trailing_punct: String::new(),
            primary_source: "otoha_lex".to_string(),
            candidate_index: None,
            was_top1: false,
            punct_auto_commit: false,
            pure_raw_ascii,
            keystrokes,
            backspaces,
            tab_cycles,
            saw_hint_shown,
            chunk_grid_used: self.matrix.used_in_session,
            auto_punct_commit: false,
            pieces,
            picked: None,
        };
        FsmOutcome {
            consumed: true,
            commit_kind: FsmCommitKind::RawAscii,
            need_clear_panel: true,
            need_notify_session_clear: true,
            ..FsmOutcome::default()
        }
    }

    fn min_cursor_pos(&self) -> usize {
        let seg_start = self.seg_start.min(self.raw.len());
        if seg_start == 0 {
            let b = self.raw.as_bytes();
            if b.first() == Some(&b'=') {
                return 1;
            }
            if b.len() >= 2 && matches!(b[0], b'u' | b'U') && b[1] == b'+' {
                return 2;
            }
        }
        seg_start
    }

    fn try_handle_cursor_move(
        &mut self,
        ev: FsmKeyEvent,
        cfg: &FsmConfig,
        ctrl_only: bool,
    ) -> Option<FsmOutcome> {
        let seg_start = self.seg_start.min(self.raw.len());
        let min_cursor = self.min_cursor_pos();
        let cur = self.cursor.clamp(min_cursor, self.raw.len());
        let allow_lr_cursor = !cfg.horizontal_nav || ctrl_only;

        if allow_lr_cursor && ev.key == FsmKeyCode::Left {
            let next = if ctrl_only {
                let tail = &self.raw.as_bytes()[seg_start..];
                let cuts = compute_tail_syllable_cuts(
                    tail,
                    self.display_preedit.as_bytes(),
                    self.prev_syllable_cut,
                );
                if cuts.is_empty() {
                    cur.saturating_sub(1).max(min_cursor)
                } else {
                    cuts.iter()
                        .rev()
                        .map(|&c| seg_start + c)
                        .find(|&pos| pos < cur && pos >= min_cursor)
                        .unwrap_or(min_cursor)
                }
            } else {
                cur.saturating_sub(1).max(min_cursor)
            };
            let changed = next != cur;
            self.cursor = next;
            return Some(FsmOutcome {
                consumed: true,
                panel_changed: changed,
                ..FsmOutcome::default()
            });
        }

        if allow_lr_cursor && ev.key == FsmKeyCode::Right {
            let next = if ctrl_only {
                let tail = &self.raw.as_bytes()[seg_start..];
                let cuts = compute_tail_syllable_cuts(
                    tail,
                    self.display_preedit.as_bytes(),
                    self.prev_syllable_cut,
                );
                if cuts.is_empty() {
                    (cur + 1).min(self.raw.len())
                } else {
                    cuts.iter()
                        .map(|&c| seg_start + c)
                        .find(|&pos| pos > cur && pos <= self.raw.len())
                        .unwrap_or(self.raw.len())
                }
            } else {
                (cur + 1).min(self.raw.len())
            };
            let changed = next != cur;
            self.cursor = next;
            return Some(FsmOutcome {
                consumed: true,
                panel_changed: changed,
                ..FsmOutcome::default()
            });
        }

        if ev.key == FsmKeyCode::Home {
            let changed = cur != min_cursor;
            self.cursor = min_cursor;
            return Some(FsmOutcome {
                consumed: true,
                panel_changed: changed,
                ..FsmOutcome::default()
            });
        }

        if ev.key == FsmKeyCode::End {
            let changed = cur != self.raw.len();
            self.cursor = self.raw.len();
            return Some(FsmOutcome {
                consumed: true,
                panel_changed: changed,
                ..FsmOutcome::default()
            });
        }

        None
    }

    fn in_tool_mode(&self, cfg: &FsmConfig) -> bool {
        let b = self.raw.as_bytes();
        let in_calc = cfg.tools_calculator && b.first() == Some(&b'=');
        let in_unicode =
            cfg.tools_unicode && b.len() >= 2 && matches!(b[0], b'u' | b'U') && b[1] == b'+';
        in_calc || in_unicode
    }

    fn insert_at_cursor(&mut self, ch: char) {
        let seg_start = self.seg_start.min(self.raw.len());
        let cur = self.cursor.clamp(seg_start, self.raw.len());
        self.raw.insert(cur, ch);
        self.cursor = cur + ch.len_utf8();
    }

    fn try_handle_tool_input(&mut self, ev: FsmKeyEvent, cfg: &FsmConfig) -> Option<FsmOutcome> {
        let b = self.raw.as_bytes();
        let in_calc = cfg.tools_calculator && b.first() == Some(&b'=');
        if in_calc {
            // 命中 `=sx`/`=fh` 等分类符号快选面板且有候选时，数字选词键与 `-`/`=` 翻页键直接交由候选处理
            let in_symbol_panel = !self.candidates.is_empty() && is_eq_symbol_panel(&self.raw);
            if in_symbol_panel
                && (match_candidate_digit_index(ev).is_some()
                    || (ev.key == FsmKeyCode::Ascii
                        && !ev.has_shift()
                        && matches!(ev.ascii_ch, b'-' | b'=')))
            {
                return None;
            }
            let calc_ch = match ev.key {
                FsmKeyCode::KeypadDigit if ev.ascii_ch.is_ascii_digit() => Some(ev.ascii_ch as char),
                FsmKeyCode::KeypadAdd => Some('+'),
                FsmKeyCode::KeypadSub => Some('-'),
                FsmKeyCode::KeypadMul => Some('*'),
                FsmKeyCode::KeypadDiv => Some('/'),
                FsmKeyCode::KeypadDec => Some('.'),
                FsmKeyCode::Ascii
                    if (0x20..0x7f).contains(&ev.ascii_ch)
                        && is_calc_char(i32::from(ev.ascii_ch)) =>
                {
                    Some(ev.ascii_ch as char)
                }
                _ => None,
            };
            if let Some(ch) = calc_ch {
                self.insert_at_cursor(ch);
                return Some(FsmOutcome {
                    consumed: true,
                    need_compose: true,
                    ..FsmOutcome::default()
                });
            }
        }

        if cfg.tools_unicode {
            if (self.raw == "u" || self.raw == "U")
                && self.cursor == self.raw.len()
                && (ev.key == FsmKeyCode::KeypadAdd
                    || (ev.key == FsmKeyCode::Ascii && ev.ascii_ch == b'+'))
            {
                self.insert_at_cursor('+');
                return Some(FsmOutcome {
                    consumed: true,
                    need_compose: true,
                    ..FsmOutcome::default()
                });
            }
            let in_unicode =
                b.len() >= 2 && matches!(b[0], b'u' | b'U') && b[1] == b'+';
            if in_unicode {
                let hex_ch = match ev.key {
                    FsmKeyCode::KeypadDigit if ev.ascii_ch.is_ascii_digit() => {
                        Some(ev.ascii_ch as char)
                    }
                    FsmKeyCode::Ascii
                        if (0x20..0x7f).contains(&ev.ascii_ch)
                            && is_hex_char(i32::from(ev.ascii_ch)) =>
                    {
                        Some((ev.ascii_ch.to_ascii_lowercase()) as char)
                    }
                    _ => None,
                };
                if let Some(ch) = hex_ch {
                    self.insert_at_cursor(ch);
                    return Some(FsmOutcome {
                        consumed: true,
                        need_compose: true,
                        ..FsmOutcome::default()
                    });
                }
            }
        }

        None
    }

    fn try_handle_candidate_key(
        &mut self,
        ev: FsmKeyEvent,
        cfg: &FsmConfig,
    ) -> Option<FsmOutcome> {
        let total = self.candidates.len();
        let page_size = self.page_size.max(1);
        let cur_global = self.selected_idx.min(total - 1);
        let cur_page = cur_global / page_size;
        let page_start = cur_page * page_size;
        let page_len = (total - page_start).min(page_size);

        // 空格首选当前高亮候选
        if ev.key == FsmKeyCode::Space {
            return Some(self.select_candidate(cur_global, "", false));
        }

        // 数字 1–9 / 小键盘 1–9 选当前页对应候选
        if !ev.has_shift()
            && let Some(digit_idx) = match_candidate_digit_index(ev)
        {
            if digit_idx < page_len {
                return Some(self.select_candidate(page_start + digit_idx, "", false));
            }
            return Some(FsmOutcome {
                consumed: true,
                ..FsmOutcome::default()
            });
        }

        // 小键盘 0：顶屏当前高亮并附带 '0'
        if ev.key == FsmKeyCode::KeypadDigit && ev.ascii_ch == b'0' {
            let out = self.select_candidate(cur_global, "0", false);
            self.last_key_was_digit = true;
            record_recent_ascii_tail(&mut self.recent_ascii_tail, b"0");
            return Some(out);
        }

        // 翻页
        let page_prev = ev.key == FsmKeyCode::PageUp
            || (ev.key == FsmKeyCode::Ascii && ev.ascii_ch == b'-')
            || (cfg.comma_period_paging && ev.key == FsmKeyCode::Ascii && ev.ascii_ch == b',');
        let page_next = ev.key == FsmKeyCode::PageDown
            || (ev.key == FsmKeyCode::Ascii && ev.ascii_ch == b'=')
            || (cfg.comma_period_paging && ev.key == FsmKeyCode::Ascii && ev.ascii_ch == b'.');
        if page_prev {
            let mut changed = false;
            if cur_page > 0 {
                self.selected_idx = (cur_page - 1) * page_size;
                changed = true;
            }
            return Some(FsmOutcome {
                consumed: true,
                panel_changed: changed,
                ..FsmOutcome::default()
            });
        }
        if page_next {
            let mut changed = false;
            let next_start = (cur_page + 1) * page_size;
            if next_start < total {
                self.selected_idx = next_start;
                changed = true;
            }
            return Some(FsmOutcome {
                consumed: true,
                panel_changed: changed,
                ..FsmOutcome::default()
            });
        }

        // 候选高亮方向键导航（横排：左/上=前，右/下=后；竖排：上=前，下=后）
        let nav_prev = (cfg.horizontal_nav
            && matches!(ev.key, FsmKeyCode::Left | FsmKeyCode::Up))
            || (!cfg.horizontal_nav && ev.key == FsmKeyCode::Up);
        let nav_next = (cfg.horizontal_nav
            && matches!(ev.key, FsmKeyCode::Right | FsmKeyCode::Down))
            || (!cfg.horizontal_nav && ev.key == FsmKeyCode::Down);
        if nav_prev {
            let prev = if cur_global > 0 {
                cur_global - 1
            } else {
                total - 1
            };
            let changed = prev != cur_global;
            self.selected_idx = prev;
            return Some(FsmOutcome {
                consumed: true,
                panel_changed: changed,
                ..FsmOutcome::default()
            });
        }
        if nav_next {
            let next = if cur_global + 1 < total {
                cur_global + 1
            } else {
                0
            };
            let changed = next != cur_global;
            self.selected_idx = next;
            return Some(FsmOutcome {
                consumed: true,
                panel_changed: changed,
                ..FsmOutcome::default()
            });
        }

        // `[` / `]` 以词定字（取当前高亮候选首字/尾字并立即上屏）
        if cfg.select_char_brackets
            && !ev.has_shift()
            && ev.key == FsmKeyCode::Ascii
            && matches!(ev.ascii_ch, b'[' | b']')
        {
            let picked = self.candidates[cur_global].clone();
            let picked_bytes = if ev.ascii_ch == b'[' {
                utf8_first_char(picked.text.as_bytes())
            } else {
                utf8_last_char(picked.text.as_bytes())
            };
            if let Ok(picked_char) = std::str::from_utf8(picked_bytes)
                && !picked_char.is_empty()
            {
                let mut final_text = String::with_capacity(self.confirmed.len() + picked_char.len());
                final_text.push_str(&self.confirmed);
                final_text.push_str(picked_char);
                let picked_canon_src = if picked.canonical_text.is_empty() {
                    picked.text.as_bytes()
                } else {
                    picked.canonical_text.as_bytes()
                };
                let picked_canon_bytes = if ev.ascii_ch == b'[' {
                    utf8_first_char(picked_canon_src)
                } else {
                    utf8_last_char(picked_canon_src)
                };
                let picked_canon_char = std::str::from_utf8(picked_canon_bytes)
                    .ok()
                    .filter(|s| !s.is_empty())
                    .unwrap_or(picked_char);
                let mut canonical_text = self.build_confirmed_canonical_prefix();
                canonical_text.push_str(picked_canon_char);
                let pieces = std::mem::take(&mut self.confirmed_pieces);
                let keystrokes = self.keystrokes;
                let backspaces = self.backspaces;
                let tab_cycles = self.tab_cycles;
                let saw_hint_shown = self.saw_hint_shown;
                let chunk_grid_used = self.matrix.used_in_session;
                self.clear_session();
                self.last_commit = FsmCommitRecord {
                    kind: FsmCommitKind::SelectChar,
                    body_text: final_text.clone(),
                    commit_text: final_text,
                    canonical_text,
                    trailing_punct: String::new(),
                    primary_source: picked.source.clone(),
                    candidate_index: Some(cur_global),
                    was_top1: false,
                    punct_auto_commit: false,
                    pure_raw_ascii: false,
                    keystrokes,
                    backspaces,
                    tab_cycles,
                    saw_hint_shown,
                    chunk_grid_used,
                    auto_punct_commit: false,
                    pieces,
                    picked: Some(picked),
                };
                return Some(FsmOutcome {
                    consumed: true,
                    commit_kind: FsmCommitKind::SelectChar,
                    need_clear_panel: true,
                    need_notify_session_clear: true,
                    ..FsmOutcome::default()
                });
            }
        }

        // Tab / 反引号整句原地轮换（首次按下且启用 Tab 深搜时向后端申请宽束扩展）
        let cycle_dir = match_cycle_key(ev, cfg.cycle_key);
        if cycle_dir != 0 {
            let mut out = FsmOutcome {
                consumed: true,
                ..FsmOutcome::default()
            };
            let trigger_deep =
                self.tab_deep_search_enabled && !self.tab_expanded && self.sentence_count >= 1;
            if trigger_deep {
                self.pending_expand_beam = true;
                if self.sentence_count >= 2 {
                    let n = self.sentence_count;
                    self.cycle_index = if cycle_dir > 0 {
                        (self.cycle_index + 1) % n
                    } else {
                        (self.cycle_index + n - 1) % n
                    };
                } else {
                    self.cycle_index = 1;
                }
                self.tab_cycles = self.tab_cycles.saturating_add(1);
                out.need_compose = true;
                out.is_cycle_or_hint = true;
            } else if self.sentence_count >= 2 {
                self.pending_expand_beam = false;
                let n = self.sentence_count;
                self.cycle_index = if cycle_dir > 0 {
                    (self.cycle_index + 1) % n
                } else {
                    (self.cycle_index + n - 1) % n
                };
                self.tab_cycles = self.tab_cycles.saturating_add(1);
                out.need_compose = true;
                out.is_cycle_or_hint = true;
            } else {
                self.pending_expand_beam = false;
            }
            return Some(out);
        }

        // 标点一键顶屏与未映射半角符号/大写字母自动顶屏
        if let Some(ch) = direct_printable_ascii(ev) {
            if !self.ascii_punct
                && let Some(punct) = map_cn_punctuation_with_brace_mode(
                    ch,
                    Some(&mut self.quotes),
                    OtohaBracePunctMode::from_u8(cfg.brace_punct_mode),
                )
            {
                if is_auto_commit_punct_key(ch) {
                    let bit = auto_commit_punct_bit(ch);
                    if !cfg.punct_auto_commit || (cfg.punct_auto_commit_mask & bit) == 0 {
                        return Some(FsmOutcome {
                            consumed: true,
                            ..FsmOutcome::default()
                        });
                    }
                    return Some(self.select_candidate(cur_global, punct, true));
                }
                return Some(self.select_candidate(cur_global, punct, false));
            }
            let mut ch_buf = [0u8; 1];
            ch_buf[0] = ch;
            let ch_str = std::str::from_utf8(&ch_buf).unwrap_or("");
            let out = self.select_candidate(cur_global, ch_str, false);
            self.last_key_was_digit = ch.is_ascii_digit();
            record_recent_ascii_tail(&mut self.recent_ascii_tail, &ch_buf);
            return Some(out);
        }

        None
    }
}

/// 估算候选文本的等效汉字宽度（非 ASCII 字符计 2 半宽单位，ASCII 字符计 1 半宽单位）。
fn effective_cjk_char_len(text: &str) -> usize {
    let half_units: usize = text
        .chars()
        .map(|ch| if ch.is_ascii() { 1 } else { 2 })
        .sum();
    half_units.div_ceil(2)
}

/// 根据首选候选长度逐步压缩当页显示的其余候选数量，避免长句将单行候选栏拉得过宽。
///
/// 压缩阶梯（受用户 `base_page_size` 上限约束）：
/// - `0..=3` 字：保持 `base_page_size`；
/// - `4..=5` 字：至多 `5` 项；
/// - `6..=8` 字：至多 `4` 项；
/// - `9..=12` 字：至多 `3` 项；
/// - `>= 13` 字：至多 `2` 项。
pub fn compute_effective_page_size(
    base_page_size: usize,
    adaptive: bool,
    candidates: &[FsmCandidate],
) -> usize {
    if !adaptive || candidates.len() <= 1 {
        return base_page_size;
    }
    let cap = match effective_cjk_char_len(&candidates[0].text) {
        0..=3 => base_page_size,
        4..=5 => 5,
        6..=8 => 4,
        9..=12 => 3,
        _ => 2,
    };
    base_page_size.min(cap).max(1)
}

fn direct_printable_ascii(ev: FsmKeyEvent) -> Option<u8> {
    match ev.key {
        FsmKeyCode::Space => Some(b' '),
        FsmKeyCode::Ascii if (0x20..0x7f).contains(&ev.ascii_ch) => Some(ev.ascii_ch),
        FsmKeyCode::KeypadDigit if ev.ascii_ch.is_ascii_digit() => Some(ev.ascii_ch),
        FsmKeyCode::KeypadAdd => Some(b'+'),
        FsmKeyCode::KeypadSub => Some(b'-'),
        FsmKeyCode::KeypadMul => Some(b'*'),
        FsmKeyCode::KeypadDiv => Some(b'/'),
        FsmKeyCode::KeypadDec => Some(b'.'),
        _ => None,
    }
}

fn match_candidate_digit_index(ev: FsmKeyEvent) -> Option<usize> {
    match ev.key {
        FsmKeyCode::Ascii | FsmKeyCode::KeypadDigit
            if (b'1'..=b'9').contains(&ev.ascii_ch) =>
        {
            Some(usize::from(ev.ascii_ch - b'1'))
        }
        _ => None,
    }
}

fn match_cycle_key(ev: FsmKeyEvent, mode: FsmCycleKey) -> i32 {
    if mode == FsmCycleKey::Off || ev.has_cas() {
        return 0;
    }
    match mode {
        FsmCycleKey::Tab => match ev.key {
            FsmKeyCode::IsoLeftTab => -1,
            FsmKeyCode::Tab => {
                if ev.has_shift() {
                    -1
                } else {
                    1
                }
            }
            _ => 0,
        },
        FsmCycleKey::Grave => match ev.key {
            FsmKeyCode::Ascii if ev.ascii_ch == b'~' => -1,
            FsmKeyCode::Ascii if ev.ascii_ch == b'`' => {
                if ev.has_shift() {
                    -1
                } else {
                    1
                }
            }
            _ => 0,
        },
        FsmCycleKey::Off => 0,
    }
}

/// 辅助函数：判定上屏记录是否应计入统计（汉字、用户自学习词或工具结果）。
pub fn commit_should_record_stats(rec: &FsmCommitRecord) -> bool {
    !rec.body_text.is_empty()
        && (has_any_hanzi(rec.body_text.as_bytes())
            || rec.primary_source == "otoha_user"
            || rec.primary_source == "otoha_tool")
}

/// 辅助函数：返回上屏主体文本的 Unicode 字符数。
pub fn commit_body_char_count(rec: &FsmCommitRecord) -> usize {
    utf8_count(rec.body_text.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_cand(text: &str, source: &str, start: usize, end: usize) -> FsmCandidate {
        FsmCandidate {
            text: text.to_string(),
            canonical_text: String::new(),
            comment: String::new(),
            preedit: String::new(),
            source: source.to_string(),
            start,
            end,
            underline_bytes: text.len(),
            learned_pinyin_key: String::new(),
            learned_word: String::new(),
            punctuated_text: String::new(),
        }
    }

    fn mk_learned_cand(text: &str, py_key: &str, start: usize, end: usize) -> FsmCandidate {
        let mut c = mk_cand(text, "otoha_user", start, end);
        c.learned_pinyin_key = py_key.to_string();
        c.learned_word = text.to_string();
        c
    }

    fn type_letters(fsm: &mut SessionFsm, s: &str, cfg: &FsmConfig) {
        for b in s.bytes() {
            let out = fsm.on_key(FsmKeyEvent::ascii(b, 0), cfg);
            assert!(out.consumed);
            assert!(out.need_compose);
        }
    }

    // 1. 空输入态输入小写字母启动组句
    #[test]
    fn empty_lowercase_starts_composition() {
        let mut fsm = SessionFsm::new();
        let cfg = FsmConfig::default();
        let out = fsm.on_key(FsmKeyEvent::ascii(b'n', 0), &cfg);
        assert!(out.consumed && out.need_compose);
        assert_eq!(fsm.raw(), "n");
        assert_eq!(fsm.cursor(), 1);
        assert_eq!(fsm.keystrokes(), 1);
    }

    // 2. 空输入态大写字母直通并记录 ASCII 尾部与前文
    #[test]
    fn empty_uppercase_passes_through_and_tracks_tail() {
        let mut fsm = SessionFsm::new();
        let cfg = FsmConfig::default();
        let out = fsm.on_key(FsmKeyEvent::ascii(b'H', FSM_MOD_SHIFT), &cfg);
        assert!(!out.consumed);
        assert_eq!(out.direct_ctx_action, FsmDirectCtxAction::CommitAscii);
        assert_eq!(out.direct_ctx_ascii, b'H');
        assert_eq!(fsm.recent_ascii_tail(), b"h");
    }

    // 3. 空输入态 CapsLock 激活时小写字母与标点均直通
    #[test]
    fn empty_capslock_passes_through_letters_and_punct() {
        let mut fsm = SessionFsm::new();
        let cfg = FsmConfig::default();
        let out1 = fsm.on_key(FsmKeyEvent::ascii(b'a', FSM_MOD_CAPSLOCK), &cfg);
        assert!(!out1.consumed);
        assert_eq!(out1.direct_ctx_action, FsmDirectCtxAction::CommitAscii);
        let out2 = fsm.on_key(FsmKeyEvent::ascii(b',', FSM_MOD_CAPSLOCK), &cfg);
        assert!(!out2.consumed);
        assert_eq!(out2.commit_kind, FsmCommitKind::None);
    }

    // 4. 空输入态中文全角标点与成对引号交替
    #[test]
    fn empty_cn_punct_and_quote_pairing() {
        let mut fsm = SessionFsm::new();
        let cfg = FsmConfig::default();
        let o1 = fsm.on_key(FsmKeyEvent::ascii(b'"', FSM_MOD_SHIFT), &cfg);
        assert!(o1.consumed && o1.commit_kind == FsmCommitKind::Punct);
        assert_eq!(fsm.last_commit().commit_text, "“");
        let o2 = fsm.on_key(FsmKeyEvent::ascii(b'"', FSM_MOD_SHIFT), &cfg);
        assert!(o2.consumed && o2.commit_kind == FsmCommitKind::Punct);
        assert_eq!(fsm.last_commit().commit_text, "”");
        let o3 = fsm.on_key(FsmKeyEvent::ascii(b',', 0), &cfg);
        assert_eq!(o3.commit_kind, FsmCommitKind::Punct);
        assert_eq!(fsm.last_commit().commit_text, "，");
    }

    // 5. 数字后 `.` 与 `:` 智能保持半角
    #[test]
    fn smart_number_punct_dot_and_colon() {
        let mut fsm = SessionFsm::new();
        let cfg = FsmConfig::default();
        let od = fsm.on_key(FsmKeyEvent::ascii(b'3', 0), &cfg);
        assert!(!od.consumed && od.direct_ctx_ascii == b'3');
        let op = fsm.on_key(FsmKeyEvent::ascii(b'.', 0), &cfg);
        assert!(op.consumed && op.commit_kind == FsmCommitKind::Punct);
        assert_eq!(fsm.last_commit().commit_text, ".");

        let od2 = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::KeypadDigit, b'9', 0, 0), &cfg);
        assert!(!od2.consumed);
        let oc = fsm.on_key(FsmKeyEvent::ascii(b':', FSM_MOD_SHIFT), &cfg);
        assert!(oc.consumed && fsm.last_commit().commit_text == ":");
    }

    // 6. 关闭 smart_number_punct 时数字后句号映射为中文句号
    #[test]
    fn disabled_smart_number_punct_maps_fullwidth() {
        let mut fsm = SessionFsm::new();
        let cfg = FsmConfig {
            smart_number_punct: false,
            ..FsmConfig::default()
        };
        fsm.on_key(FsmKeyEvent::ascii(b'3', 0), &cfg);
        let op = fsm.on_key(FsmKeyEvent::ascii(b'.', 0), &cfg);
        assert!(op.consumed && fsm.last_commit().commit_text == "。");
    }

    // 7. 协议前缀 `http` Enter 后按 `:` 保持半角冒号
    #[test]
    fn protocol_colon_prefix_after_raw_enter() {
        let mut fsm = SessionFsm::new();
        let cfg = FsmConfig::default();
        type_letters(&mut fsm, "http", &cfg);
        let ret = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Return, 0, 0, 0), &cfg);
        assert!(ret.consumed && ret.commit_kind == FsmCommitKind::RawAscii);
        assert_eq!(fsm.last_commit().commit_text, "http");
        let colon = fsm.on_key(FsmKeyEvent::ascii(b':', FSM_MOD_SHIFT), &cfg);
        assert!(colon.consumed && colon.commit_kind == FsmCommitKind::Punct);
        assert_eq!(fsm.last_commit().commit_text, ":");
    }

    // 8. Ctrl+. 切换半角标点模式后空输入逗号直通，再切回恢复中文逗号
    #[test]
    fn ctrl_period_toggles_ascii_punct() {
        let mut fsm = SessionFsm::new();
        let cfg = FsmConfig::default();
        let t1 = fsm.on_key(FsmKeyEvent::ascii(b'.', FSM_MOD_CTRL), &cfg);
        assert!(t1.consumed && t1.punct_mode_toggled && fsm.ascii_punct);
        let c1 = fsm.on_key(FsmKeyEvent::ascii(b',', 0), &cfg);
        assert!(!c1.consumed && c1.direct_ctx_ascii == b',');
        let t2 = fsm.on_key(FsmKeyEvent::ascii(b'.', FSM_MOD_CTRL), &cfg);
        assert!(t2.consumed && t2.punct_mode_toggled && !fsm.ascii_punct);
        let c2 = fsm.on_key(FsmKeyEvent::ascii(b',', 0), &cfg);
        assert!(c2.consumed && fsm.last_commit().commit_text == "，");
    }

    // 9. 半角标点模式下组句中标点原样 ASCII 顶屏
    #[test]
    fn ascii_punct_mode_commits_candidate_with_halfwidth_punct() {
        let mut fsm = SessionFsm::new();
        let cfg = FsmConfig::default();
        fsm.toggle_ascii_punct();
        type_letters(&mut fsm, "ni", &cfg);
        fsm.apply_compose_response(
            Some("ni".into()),
            None,
            vec![mk_cand("你", "otoha", 0, 2)],
            1,
            false,
            400,
            false,
            &cfg,
        );
        let out = fsm.on_key(FsmKeyEvent::ascii(b',', 0), &cfg);
        assert!(out.consumed && out.commit_kind == FsmCommitKind::Candidate);
        assert_eq!(fsm.last_commit().commit_text, "你,");
        assert_eq!(fsm.last_commit().trailing_punct, ",");
    }

    // 10. 标点一键顶屏开关与按位掩码生效
    #[test]
    fn punct_auto_commit_mask_controls_keys() {
        let mut fsm = SessionFsm::new();
        let mut cfg = FsmConfig {
            punct_auto_commit: true,
            punct_auto_commit_mask: auto_commit_punct_bit(b','),
            ..FsmConfig::default()
        };
        type_letters(&mut fsm, "ni", &cfg);
        fsm.apply_compose_response(
            Some("ni".into()),
            None,
            vec![mk_cand("你", "otoha", 0, 2)],
            1,
            false,
            400,
            false,
            &cfg,
        );
        // 句号未在掩码内，被吞掉但不上屏
        let dot = fsm.on_key(FsmKeyEvent::ascii(b'.', 0), &cfg);
        assert!(dot.consumed && dot.commit_kind == FsmCommitKind::None);
        assert_eq!(fsm.raw(), "ni");
        // 逗号在掩码内，一键顶屏
        let comma = fsm.on_key(FsmKeyEvent::ascii(b',', 0), &cfg);
        assert!(comma.consumed && comma.commit_kind == FsmCommitKind::PunctAutoCommit);
        assert_eq!(fsm.last_commit().commit_text, "你，");
        assert!(fsm.last_commit().punct_auto_commit);

        // 总开关关闭时逗号亦不顶屏
        cfg.punct_auto_commit = false;
        type_letters(&mut fsm, "ni", &cfg);
        fsm.apply_compose_response(
            Some("ni".into()),
            None,
            vec![mk_cand("你", "otoha", 0, 2)],
            1,
            false,
            400,
            false,
            &cfg,
        );
        let comma2 = fsm.on_key(FsmKeyEvent::ascii(b',', 0), &cfg);
        assert!(comma2.consumed && comma2.commit_kind == FsmCommitKind::None);
    }

    // 11. 非可配置标点（如引号、括号）组句中直接带全角标点顶屏
    #[test]
    fn non_configurable_cn_punct_commits_candidate_with_quote() {
        let mut fsm = SessionFsm::new();
        let cfg = FsmConfig::default();
        type_letters(&mut fsm, "ni", &cfg);
        fsm.apply_compose_response(
            Some("ni".into()),
            None,
            vec![mk_cand("你", "otoha", 0, 2)],
            1,
            false,
            400,
            false,
            &cfg,
        );
        let out = fsm.on_key(FsmKeyEvent::ascii(b'"', FSM_MOD_SHIFT), &cfg);
        assert!(out.consumed && out.commit_kind == FsmCommitKind::Candidate);
        assert_eq!(fsm.last_commit().commit_text, "你“");
        assert!(!fsm.last_commit().punct_auto_commit);
    }

    // 12. 空格选当前高亮候选并清空会话
    #[test]
    fn space_commits_highlighted_candidate() {
        let mut fsm = SessionFsm::new();
        let cfg = FsmConfig::default();
        type_letters(&mut fsm, "nihao", &cfg);
        fsm.apply_compose_response(
            Some("ni'hao".into()),
            Some(2),
            vec![
                mk_cand("你好", "otoha", 0, 5),
                mk_cand("拟好", "otoha_alt", 0, 5),
            ],
            2,
            true,
            400,
            false,
            &cfg,
        );
        let out = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Space, 0, 0, 0), &cfg);
        assert!(out.consumed && out.commit_kind == FsmCommitKind::Candidate);
        assert_eq!(fsm.last_commit().commit_text, "你好");
        assert!(fsm.last_commit().was_top1);
        assert_eq!(fsm.last_commit().primary_source, "otoha");
        assert!(!fsm.is_composing());
    }

    // 13. 主键盘与小键盘数字选词
    #[test]
    fn main_and_keypad_digit_selection() {
        let mut fsm = SessionFsm::new();
        let cfg = FsmConfig::default();
        type_letters(&mut fsm, "ni", &cfg);
        fsm.apply_compose_response(
            Some("ni".into()),
            None,
            vec![mk_cand("你", "otoha", 0, 2), mk_cand("泥", "otoha_lex", 0, 2)],
            1,
            false,
            400,
            false,
            &cfg,
        );
        let out = fsm.on_key(FsmKeyEvent::ascii(b'2', 0), &cfg);
        assert!(out.consumed && fsm.last_commit().commit_text == "泥");
        assert!(!fsm.last_commit().was_top1);

        type_letters(&mut fsm, "ni", &cfg);
        fsm.apply_compose_response(
            Some("ni".into()),
            None,
            vec![mk_cand("你", "otoha", 0, 2), mk_cand("泥", "otoha_lex", 0, 2)],
            1,
            false,
            400,
            false,
            &cfg,
        );
        let out2 = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::KeypadDigit, b'1', 0, 0), &cfg);
        assert!(out2.consumed && fsm.last_commit().commit_text == "你");
    }

    // 14. 越界数字键吞掉但不误上屏
    #[test]
    fn out_of_range_digit_consumed_without_commit() {
        let mut fsm = SessionFsm::new();
        let cfg = FsmConfig::default();
        type_letters(&mut fsm, "ni", &cfg);
        fsm.apply_compose_response(
            Some("ni".into()),
            None,
            vec![mk_cand("你", "otoha", 0, 2)],
            1,
            false,
            400,
            false,
            &cfg,
        );
        let out = fsm.on_key(FsmKeyEvent::ascii(b'5', 0), &cfg);
        assert!(out.consumed && out.commit_kind == FsmCommitKind::None);
        assert_eq!(fsm.raw(), "ni");
    }

    // 15. 小键盘 0 顶屏候选并附带 `'0'`，同时置位数字态
    #[test]
    fn keypad_zero_commits_candidate_with_zero_and_sets_digit_flag() {
        let mut fsm = SessionFsm::new();
        let cfg = FsmConfig::default();
        type_letters(&mut fsm, "ni", &cfg);
        fsm.apply_compose_response(
            Some("ni".into()),
            None,
            vec![mk_cand("你", "otoha", 0, 2)],
            1,
            false,
            400,
            false,
            &cfg,
        );
        let out = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::KeypadDigit, b'0', 0, 0), &cfg);
        assert!(out.consumed && fsm.last_commit().commit_text == "你0");
        assert!(fsm.last_key_was_digit);
        assert_eq!(fsm.recent_ascii_tail(), b"0");
    }

    // 16. 分段锁词与续拼再合整句上屏
    #[test]
    fn partial_prefix_lock_and_second_segment_commit() {
        let mut fsm = SessionFsm::new();
        let cfg = FsmConfig::default();
        type_letters(&mut fsm, "nihao", &cfg);
        fsm.apply_compose_response(
            Some("ni'hao".into()),
            Some(2),
            vec![
                mk_cand("你好", "otoha", 0, 5),
                mk_cand("你", "otoha_lex", 0, 2),
            ],
            1,
            false,
            400,
            false,
            &cfg,
        );
        let o1 = fsm.on_key(FsmKeyEvent::ascii(b'2', 0), &cfg);
        assert!(o1.consumed && o1.need_compose && o1.commit_kind == FsmCommitKind::None);
        assert_eq!(fsm.confirmed(), "你");
        assert_eq!(fsm.seg_start(), 2);
        assert_eq!(fsm.tail(), "hao");
        assert_eq!(fsm.confirmed_pieces().len(), 1);

        fsm.apply_compose_response(
            Some("hao".into()),
            None,
            vec![mk_cand("好", "otoha_word", 2, 5)],
            1,
            false,
            400,
            false,
            &cfg,
        );
        let o2 = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Space, 0, 0, 0), &cfg);
        assert!(o2.consumed && o2.commit_kind == FsmCommitKind::Candidate);
        assert_eq!(fsm.last_commit().commit_text, "你好");
        assert_eq!(fsm.last_commit().pieces.len(), 1);
        assert_eq!(fsm.last_commit().primary_source, "otoha_word");
    }

    // 17. 分段后按 Backspace 删光尾段自动回撤锁定段
    #[test]
    fn backspace_across_segment_boundary_pops_confirmed_piece() {
        let mut fsm = SessionFsm::new();
        let cfg = FsmConfig::default();
        type_letters(&mut fsm, "nih", &cfg);
        fsm.apply_compose_response(
            Some("ni'h".into()),
            Some(2),
            vec![mk_cand("你", "otoha_lex", 0, 2)],
            1,
            false,
            400,
            false,
            &cfg,
        );
        fsm.select_candidate(0, "", false);
        assert_eq!(fsm.seg_start(), 2);
        assert_eq!(fsm.tail(), "h");

        // 删掉尾段唯一字母 'h' 后，自动回撤 "你"
        let bs = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::BackSpace, 0, 0, 0), &cfg);
        assert!(bs.consumed && bs.need_compose);
        assert_eq!(fsm.raw(), "ni");
        assert_eq!(fsm.seg_start(), 0);
        assert!(fsm.confirmed().is_empty());
        assert!(fsm.confirmed_pieces().is_empty());
    }

    // 18. 光标位于 seg_start 时按 Backspace 直接撤销前一段锁定词并落位段尾
    #[test]
    fn backspace_at_seg_start_undoes_piece_without_deleting_tail() {
        let mut fsm = SessionFsm::new();
        let cfg = FsmConfig::default();
        type_letters(&mut fsm, "nihao", &cfg);
        fsm.apply_compose_response(
            Some("ni'hao".into()),
            Some(2),
            vec![mk_cand("你", "otoha_lex", 0, 2)],
            1,
            false,
            400,
            false,
            &cfg,
        );
        fsm.select_candidate(0, "", false);
        assert_eq!(fsm.seg_start(), 2);
        // Home 移至 seg_start
        fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Home, 0, 0, 0), &cfg);
        assert_eq!(fsm.cursor(), 2);
        let bs = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::BackSpace, 0, 0, 0), &cfg);
        assert!(bs.consumed && bs.need_compose);
        assert_eq!(fsm.raw(), "nihao");
        assert_eq!(fsm.seg_start(), 0);
        assert_eq!(fsm.cursor(), 2);
        assert!(fsm.confirmed().is_empty());
    }

    // 19. Ctrl+BackSpace 按 prev_syllable_cut 整音节退格
    #[test]
    fn ctrl_backspace_deletes_by_syllable_cut() {
        let mut fsm = SessionFsm::new();
        let cfg = FsmConfig::default();
        type_letters(&mut fsm, "jbtm", &cfg);
        fsm.apply_compose_response(
            Some("jin'tian".into()),
            Some(2),
            vec![mk_cand("今天", "otoha", 0, 4)],
            1,
            false,
            400,
            false,
            &cfg,
        );
        let o1 = fsm.on_key(
            FsmKeyEvent::new(FsmKeyCode::BackSpace, 0, FSM_MOD_CTRL, 0),
            &cfg,
        );
        assert!(o1.consumed && o1.need_compose);
        assert_eq!(fsm.raw(), "jb");
        fsm.apply_compose_response(
            Some("jin".into()),
            Some(0),
            vec![mk_cand("今", "otoha", 0, 2)],
            1,
            false,
            400,
            false,
            &cfg,
        );
        let o2 = fsm.on_key(
            FsmKeyEvent::new(FsmKeyCode::BackSpace, 0, FSM_MOD_CTRL, 0),
            &cfg,
        );
        assert!(o2.consumed && o2.need_clear_panel && o2.need_notify_session_clear);
        assert!(fsm.raw().is_empty());
    }

    // 20. 删空唯一字符时清理会话
    #[test]
    fn backspace_last_char_clears_session() {
        let mut fsm = SessionFsm::new();
        let cfg = FsmConfig::default();
        type_letters(&mut fsm, "a", &cfg);
        let out = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::BackSpace, 0, 0, 0), &cfg);
        assert!(out.consumed && out.need_clear_panel && out.need_notify_session_clear);
        assert!(!fsm.is_composing());
    }

    // 21. 竖排模式 Left/Right/Home/End 单字光标移动与中部插入/Delete
    #[test]
    fn vertical_mode_cursor_move_mid_insert_and_delete() {
        let mut fsm = SessionFsm::new();
        let cfg = FsmConfig {
            horizontal_nav: false,
            ..FsmConfig::default()
        };
        type_letters(&mut fsm, "wshi", &cfg);
        fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Home, 0, 0, 0), &cfg);
        assert_eq!(fsm.cursor(), 0);
        fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Right, 0, 0, 0), &cfg);
        assert_eq!(fsm.cursor(), 1);
        let ins = fsm.on_key(FsmKeyEvent::ascii(b'o', 0), &cfg);
        assert!(ins.consumed && ins.need_compose);
        assert_eq!(fsm.raw(), "woshi");
        assert_eq!(fsm.cursor(), 2);

        // Delete 删掉光标后的 's'
        let del = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Delete, 0, 0, 0), &cfg);
        assert!(del.consumed && del.need_compose);
        assert_eq!(fsm.raw(), "wohi");
        assert_eq!(fsm.cursor(), 2);

        fsm.on_key(FsmKeyEvent::new(FsmKeyCode::End, 0, 0, 0), &cfg);
        assert_eq!(fsm.cursor(), 4);
    }

    // 22. Ctrl+Left / Ctrl+Right 按音节边界跳转（全拼 `ni'hao'ma`）
    #[test]
    fn ctrl_left_right_jumps_by_syllable_boundaries() {
        let mut fsm = SessionFsm::new();
        let cfg = FsmConfig::default();
        type_letters(&mut fsm, "nihaoma", &cfg);
        fsm.apply_compose_response(
            Some("ni'hao'ma".into()),
            Some(5),
            vec![mk_cand("你好吗", "otoha", 0, 7)],
            1,
            false,
            400,
            false,
            &cfg,
        );
        assert_eq!(fsm.cursor(), 7);
        let l1 = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Left, 0, FSM_MOD_CTRL, 0), &cfg);
        assert!(l1.consumed && l1.panel_changed && fsm.cursor() == 5);
        let l2 = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Left, 0, FSM_MOD_CTRL, 0), &cfg);
        assert!(l2.consumed && l2.panel_changed && fsm.cursor() == 2);
        let l3 = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Left, 0, FSM_MOD_CTRL, 0), &cfg);
        assert!(l3.consumed && l3.panel_changed && fsm.cursor() == 0);
        // 到段首后不再变化
        let l4 = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Left, 0, FSM_MOD_CTRL, 0), &cfg);
        assert!(l4.consumed && !l4.panel_changed && fsm.cursor() == 0);

        let r1 = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Right, 0, FSM_MOD_CTRL, 0), &cfg);
        assert!(r1.consumed && r1.panel_changed && fsm.cursor() == 2);
        let r2 = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Right, 0, FSM_MOD_CTRL, 0), &cfg);
        assert!(r2.consumed && r2.panel_changed && fsm.cursor() == 5);
        let r3 = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Right, 0, FSM_MOD_CTRL, 0), &cfg);
        assert!(r3.consumed && r3.panel_changed && fsm.cursor() == 7);
    }

    // 23. 单音节（无内部切分点）下 Ctrl+Left / Ctrl+Right 平滑单字符步进（兼容横排微调）
    #[test]
    fn ctrl_left_right_single_syllable_steps_by_char() {
        let mut fsm = SessionFsm::new();
        let cfg = FsmConfig::default();
        type_letters(&mut fsm, "o", &cfg);
        fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Home, 0, 0, 0), &cfg);
        fsm.on_key(FsmKeyEvent::ascii(b'w', 0), &cfg);
        assert_eq!(fsm.raw(), "wo");
        assert_eq!(fsm.cursor(), 1);
        let r = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Right, 0, FSM_MOD_CTRL, 0), &cfg);
        assert!(r.consumed && r.panel_changed && fsm.cursor() == 2);
        let l = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Left, 0, FSM_MOD_CTRL, 0), &cfg);
        assert!(l.consumed && l.panel_changed && fsm.cursor() == 1);
    }

    // 24. 双拼展开下 Ctrl+Left 回退利用 prev_syllable_cut 跳转
    #[test]
    fn ctrl_left_shuangpin_uses_prev_syllable_cut() {
        let mut fsm = SessionFsm::new();
        let cfg = FsmConfig::default();
        type_letters(&mut fsm, "jbtm", &cfg);
        fsm.apply_compose_response(
            Some("jin'tian".into()),
            Some(2),
            vec![mk_cand("今天", "otoha", 0, 4)],
            1,
            false,
            400,
            false,
            &cfg,
        );
        let l = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Left, 0, FSM_MOD_CTRL, 0), &cfg);
        assert!(l.consumed && l.panel_changed && fsm.cursor() == 2);
    }

    // 25. 横排候选翻页（PageUp/PageDown/- / = 与可配置 ,/.）
    #[test]
    fn candidate_paging_all_keys() {
        let mut fsm = SessionFsm::new();
        let mut cfg = FsmConfig {
            page_size: 3,
            comma_period_paging: false,
            ..FsmConfig::default()
        };
        type_letters(&mut fsm, "yi", &cfg);
        let cands: Vec<_> = ["一", "以", "已", "意", "义", "艺", "易"]
            .iter()
            .map(|t| mk_cand(t, "otoha_lex", 0, 2))
            .collect();
        fsm.apply_compose_response(Some("yi".into()), None, cands, 1, false, 400, false, &cfg);
        assert_eq!(fsm.current_page(), 0);

        let n1 = fsm.on_key(FsmKeyEvent::ascii(b'=', 0), &cfg);
        assert!(n1.consumed && n1.panel_changed && fsm.selected_idx() == 3);
        let n2 = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::PageDown, 0, 0, 0), &cfg);
        assert!(n2.consumed && n2.panel_changed && fsm.selected_idx() == 6);
        // 已到末页再翻不越界
        let n3 = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::PageDown, 0, 0, 0), &cfg);
        assert!(n3.consumed && !n3.panel_changed && fsm.selected_idx() == 6);

        let p1 = fsm.on_key(FsmKeyEvent::ascii(b'-', 0), &cfg);
        assert!(p1.consumed && p1.panel_changed && fsm.selected_idx() == 3);
        let p2 = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::PageUp, 0, 0, 0), &cfg);
        assert!(p2.consumed && p2.panel_changed && fsm.selected_idx() == 0);

        // 开启逗号句号翻页
        cfg.comma_period_paging = true;
        let cp_next = fsm.on_key(FsmKeyEvent::ascii(b'.', 0), &cfg);
        assert!(cp_next.consumed && cp_next.panel_changed && fsm.selected_idx() == 3);
        let cp_prev = fsm.on_key(FsmKeyEvent::ascii(b',', 0), &cfg);
        assert!(cp_prev.consumed && cp_prev.panel_changed && fsm.selected_idx() == 0);
    }

    // 26. 翻页后按数字 2 选中第二页第 2 项
    #[test]
    fn digit_selects_relative_to_current_page() {
        let mut fsm = SessionFsm::new();
        let cfg = FsmConfig {
            page_size: 3,
            ..FsmConfig::default()
        };
        type_letters(&mut fsm, "yi", &cfg);
        let cands: Vec<_> = ["一", "以", "已", "意", "义", "艺"]
            .iter()
            .map(|t| mk_cand(t, "otoha_lex", 0, 2))
            .collect();
        fsm.apply_compose_response(Some("yi".into()), None, cands, 1, false, 400, false, &cfg);
        fsm.on_key(FsmKeyEvent::ascii(b'=', 0), &cfg);
        let sel = fsm.on_key(FsmKeyEvent::ascii(b'2', 0), &cfg);
        assert!(sel.consumed && fsm.last_commit().commit_text == "义");
        assert_eq!(fsm.last_commit().candidate_index, Some(4));
    }

    // 27. 横排模式 Left/Right/Up/Down 候选循环导航
    #[test]
    fn horizontal_candidate_navigation_wraps() {
        let mut fsm = SessionFsm::new();
        let cfg = FsmConfig::default();
        type_letters(&mut fsm, "ni", &cfg);
        fsm.apply_compose_response(
            Some("ni".into()),
            None,
            vec![
                mk_cand("你", "otoha", 0, 2),
                mk_cand("泥", "otoha_lex", 0, 2),
                mk_cand("拟", "otoha_lex", 0, 2),
            ],
            1,
            false,
            400,
            false,
            &cfg,
        );
        let prev = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Left, 0, 0, 0), &cfg);
        assert!(prev.consumed && prev.panel_changed && fsm.selected_idx() == 2);
        let next = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Right, 0, 0, 0), &cfg);
        assert!(next.consumed && next.panel_changed && fsm.selected_idx() == 0);
        let down = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Down, 0, 0, 0), &cfg);
        assert!(down.consumed && down.panel_changed && fsm.selected_idx() == 1);
        let up = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Up, 0, 0, 0), &cfg);
        assert!(up.consumed && up.panel_changed && fsm.selected_idx() == 0);
    }

    // 28. `[` 与 `]` 以词定字（支持多字节中文字符与前置已锁段）
    #[test]
    fn select_char_brackets_first_and_last_utf8_char() {
        let mut fsm = SessionFsm::new();
        let cfg = FsmConfig::default();
        type_letters(&mut fsm, "zhongguo", &cfg);
        fsm.apply_compose_response(
            Some("zhong'guo".into()),
            Some(5),
            vec![mk_cand("中华人民共和国", "otoha", 0, 8)],
            1,
            false,
            400,
            false,
            &cfg,
        );
        let o1 = fsm.on_key(FsmKeyEvent::ascii(b'[', 0), &cfg);
        assert!(o1.consumed && o1.commit_kind == FsmCommitKind::SelectChar);
        assert_eq!(fsm.last_commit().commit_text, "中");

        type_letters(&mut fsm, "zhongguo", &cfg);
        fsm.apply_compose_response(
            Some("zhong'guo".into()),
            Some(5),
            vec![mk_cand("中国", "otoha", 0, 8)],
            1,
            false,
            400,
            false,
            &cfg,
        );
        let o2 = fsm.on_key(FsmKeyEvent::ascii(b']', 0), &cfg);
        assert!(o2.consumed && o2.commit_kind == FsmCommitKind::SelectChar);
        assert_eq!(fsm.last_commit().commit_text, "国");
    }

    // 29. 关闭 select_char_brackets 时 `[` 触发中文标点【顶屏
    #[test]
    fn disabled_select_char_brackets_commits_cn_bracket() {
        let mut fsm = SessionFsm::new();
        let cfg = FsmConfig {
            select_char_brackets: false,
            ..FsmConfig::default()
        };
        type_letters(&mut fsm, "ni", &cfg);
        fsm.apply_compose_response(
            Some("ni".into()),
            None,
            vec![mk_cand("你好", "otoha", 0, 2)],
            1,
            false,
            400,
            false,
            &cfg,
        );
        let out = fsm.on_key(FsmKeyEvent::ascii(b'[', 0), &cfg);
        assert!(out.consumed && out.commit_kind == FsmCommitKind::Candidate);
        assert_eq!(fsm.last_commit().commit_text, "你好【");
    }

    // 30. Tab / Shift+Tab / ISO_Left_Tab 整句正反向轮换
    #[test]
    fn tab_and_shift_tab_cycle_sentences() {
        let mut fsm = SessionFsm::new();
        let cfg = FsmConfig::default();
        type_letters(&mut fsm, "wsh", &cfg);
        fsm.apply_compose_response(
            Some("w'sh".into()),
            None,
            vec![mk_cand("我是", "otoha", 0, 3)],
            3,
            true,
            400,
            false,
            &cfg,
        );
        let f1 = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Tab, 0, 0, 0), &cfg);
        assert!(f1.consumed && f1.need_compose && f1.is_cycle_or_hint);
        assert_eq!(fsm.cycle_index(), 1);
        assert_eq!(fsm.tab_cycles(), 1);

        let b1 = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::IsoLeftTab, 0, 0, 0), &cfg);
        assert!(b1.consumed && b1.need_compose && fsm.cycle_index() == 0);
        let b2 = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Tab, 0, FSM_MOD_SHIFT, 0), &cfg);
        assert!(b2.consumed && b2.need_compose && fsm.cycle_index() == 2);
    }

    // 31. 反引号模式（Grave）正反向轮换及关闭模式（Off）忽略 Tab
    #[test]
    fn grave_cycle_mode_and_off_mode() {
        let mut fsm = SessionFsm::new();
        let mut cfg = FsmConfig {
            cycle_key: FsmCycleKey::Grave,
            ..FsmConfig::default()
        };
        type_letters(&mut fsm, "ni", &cfg);
        fsm.apply_compose_response(
            Some("ni".into()),
            None,
            vec![mk_cand("你", "otoha", 0, 2)],
            2,
            true,
            400,
            false,
            &cfg,
        );
        let g1 = fsm.on_key(FsmKeyEvent::ascii(b'`', 0), &cfg);
        assert!(g1.consumed && g1.need_compose && fsm.cycle_index() == 1);
        let g2 = fsm.on_key(FsmKeyEvent::ascii(b'~', FSM_MOD_SHIFT), &cfg);
        assert!(g2.consumed && g2.need_compose && fsm.cycle_index() == 0);

        cfg.cycle_key = FsmCycleKey::Off;
        let t = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Tab, 0, 0, 0), &cfg);
        assert!(t.consumed && !t.need_compose);
    }

    // 32. 只有 1 条整句时 Tab 不发重复 compose
    #[test]
    fn tab_with_single_sentence_is_noop() {
        let mut fsm = SessionFsm::new();
        let cfg = FsmConfig::default();
        type_letters(&mut fsm, "ni", &cfg);
        fsm.apply_compose_response(
            Some("ni".into()),
            None,
            vec![mk_cand("你", "otoha", 0, 2)],
            1,
            false,
            400,
            false,
            &cfg,
        );
        let out = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Tab, 0, 0, 0), &cfg);
        assert!(out.consumed && !out.need_compose && fsm.tab_cycles() == 0);
    }

    // 33. 停手提示定时器触发与非轮换刷新重置
    #[test]
    fn hint_timer_scheduling_and_firing() {
        let mut fsm = SessionFsm::new();
        let cfg = FsmConfig {
            hint_delay_ms: 400,
            ..FsmConfig::default()
        };
        type_letters(&mut fsm, "nihao", &cfg);
        let should_sched = fsm.apply_compose_response(
            Some("ni'hao".into()),
            None,
            vec![mk_cand("你好", "otoha", 0, 5)],
            2,
            true,
            400,
            false,
            &cfg,
        );
        assert!(should_sched);
        assert!(!fsm.hint_revealed());
        assert!(fsm.on_hint_timer_fired());
        assert!(fsm.hint_revealed());
        assert!(fsm.saw_hint_shown());
        // 重复触发幂等返回 false
        assert!(!fsm.on_hint_timer_fired());

        // 非轮换请求应重置 cycle_index 与 hint_revealed
        let (ci, allow) = fsm.prepare_compose_request(false, &cfg);
        assert_eq!(ci, 0);
        assert!(!allow);
    }

    // 34. hint_delay_ms == 0 时立即显式允许提示且不排定时器
    #[test]
    fn hint_delay_zero_reveals_immediately() {
        let mut fsm = SessionFsm::new();
        let cfg = FsmConfig {
            hint_delay_ms: 0,
            ..FsmConfig::default()
        };
        type_letters(&mut fsm, "nihao", &cfg);
        let (_, allow) = fsm.prepare_compose_request(false, &cfg);
        assert!(allow);
        let should_sched = fsm.apply_compose_response(
            Some("ni'hao".into()),
            None,
            vec![mk_cand("你好", "otoha", 0, 5)],
            2,
            true,
            0,
            false,
            &cfg,
        );
        assert!(!should_sched);
        assert!(fsm.hint_revealed());
        assert!(fsm.saw_hint_shown());
    }

    // 35. Ctrl+Delete / Shift+Delete 原地遗忘自学习词条，普通词绝不误删
    #[test]
    fn ctrl_and_shift_delete_forgets_only_learned_candidate() {
        let mut fsm = SessionFsm::new();
        let cfg = FsmConfig::default();
        type_letters(&mut fsm, "yy", &cfg);
        fsm.apply_compose_response(
            Some("y'y".into()),
            None,
            vec![
                mk_learned_cand("音羽", "yin'yu", 0, 2),
                mk_cand("银鱼", "otoha_lex", 0, 2),
            ],
            1,
            false,
            400,
            false,
            &cfg,
        );
        let f1 = fsm.on_key(
            FsmKeyEvent::new(FsmKeyCode::Delete, 0, FSM_MOD_CTRL, 0),
            &cfg,
        );
        assert!(f1.consumed && f1.has_forget && f1.forget_candidate_idx == 0);

        // 移动到普通系统词条，Shift+Delete 不触发遗忘也不破坏编码
        fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Right, 0, 0, 0), &cfg);
        let f2 = fsm.on_key(
            FsmKeyEvent::new(FsmKeyCode::Delete, 0, FSM_MOD_SHIFT, 0),
            &cfg,
        );
        assert!(f2.consumed && !f2.has_forget);
        assert_eq!(fsm.raw(), "yy");
    }

    // 36. Shift+BackSpace 对自学习词原地遗忘，对普通词平滑退化为普通退格
    #[test]
    fn shift_backspace_forgets_learned_or_falls_back_to_backspace() {
        let mut fsm = SessionFsm::new();
        let cfg = FsmConfig::default();
        type_letters(&mut fsm, "yy", &cfg);
        fsm.apply_compose_response(
            Some("y'y".into()),
            None,
            vec![
                mk_learned_cand("音羽", "yin'yu", 0, 2),
                mk_cand("银鱼", "otoha_lex", 0, 2),
            ],
            1,
            false,
            400,
            false,
            &cfg,
        );
        let f1 = fsm.on_key(
            FsmKeyEvent::new(FsmKeyCode::BackSpace, 0, FSM_MOD_SHIFT, 0),
            &cfg,
        );
        assert!(f1.consumed && f1.has_forget && f1.forget_candidate_idx == 0);

        fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Right, 0, 0, 0), &cfg);
        let f2 = fsm.on_key(
            FsmKeyEvent::new(FsmKeyCode::BackSpace, 0, FSM_MOD_SHIFT, 0),
            &cfg,
        );
        assert!(f2.consumed && !f2.has_forget && f2.need_compose);
        assert_eq!(fsm.raw(), "y");
    }

    // 37. Escape 中止组句并保留中止按键遥测计数
    #[test]
    fn escape_aborts_composition_and_records_counters() {
        let mut fsm = SessionFsm::new();
        let cfg = FsmConfig::default();
        type_letters(&mut fsm, "nihao", &cfg);
        fsm.on_key(FsmKeyEvent::new(FsmKeyCode::BackSpace, 0, 0, 0), &cfg);
        let esc = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Escape, 0, 0, 0), &cfg);
        assert!(esc.consumed && esc.aborted && esc.need_clear_panel && esc.need_notify_session_clear);
        assert!(!fsm.is_composing());
        assert_eq!(fsm.last_abort_keystrokes(), 5);
        assert_eq!(fsm.last_abort_backspaces(), 1);
    }

    // 38. 组句中按下 CapsLock 提交已键入编码并放行按键
    #[test]
    fn capslock_while_composing_commits_raw_and_passes_through() {
        let mut fsm = SessionFsm::new();
        let cfg = FsmConfig::default();
        type_letters(&mut fsm, "wo", &cfg);
        let cap = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::CapsLock, 0, 0, 0), &cfg);
        assert!(!cap.consumed);
        assert_eq!(cap.commit_kind, FsmCommitKind::CapsLockRaw);
        assert_eq!(fsm.last_commit().commit_text, "wo");
        assert!(cap.need_clear_panel && cap.need_notify_session_clear);
        assert!(!fsm.is_composing());
    }

    // 39. 计算器模式 `=` 续写算术字符与小键盘运算符，保护首字符 `=` 不被越过
    #[test]
    fn calculator_mode_accepts_math_and_protects_prefix() {
        let mut fsm = SessionFsm::new();
        let cfg = FsmConfig {
            horizontal_nav: false,
            ..FsmConfig::default()
        };
        let o0 = fsm.on_key(FsmKeyEvent::ascii(b'=', 0), &cfg);
        assert!(o0.consumed && o0.need_compose && fsm.raw() == "=");
        fsm.on_key(FsmKeyEvent::ascii(b'1', 0), &cfg);
        fsm.on_key(FsmKeyEvent::new(FsmKeyCode::KeypadAdd, 0, 0, 0), &cfg);
        fsm.on_key(FsmKeyEvent::new(FsmKeyCode::KeypadDigit, b'2', 0, 0), &cfg);
        assert_eq!(fsm.raw(), "=1+2");
        // Home 停在索引 1（保护首字符 '='）
        fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Home, 0, 0, 0), &cfg);
        assert_eq!(fsm.cursor(), 1);
    }

    // 40. Unicode `u+` 编码模式接受十六进制、屏蔽撇号与分号并保护 `u+` 前缀
    #[test]
    fn unicode_mode_accepts_hex_and_blocks_apostrophe() {
        let mut fsm = SessionFsm::new();
        let cfg = FsmConfig {
            scheme_uses_semicolon: true,
            ..FsmConfig::default()
        };
        type_letters(&mut fsm, "u", &cfg);
        let plus = fsm.on_key(FsmKeyEvent::ascii(b'+', FSM_MOD_SHIFT), &cfg);
        assert!(plus.consumed && plus.need_compose && fsm.raw() == "u+");
        fsm.on_key(FsmKeyEvent::ascii(b'4', 0), &cfg);
        fsm.on_key(FsmKeyEvent::ascii(b'E', FSM_MOD_SHIFT), &cfg);
        assert_eq!(fsm.raw(), "u+4e");
        // 工具模式下撇号与分号不应作为编码插入
        let ap = fsm.on_key(FsmKeyEvent::ascii(b'\'', 0), &cfg);
        assert!(ap.consumed && !ap.need_compose);
        let sc = fsm.on_key(FsmKeyEvent::ascii(b';', 0), &cfg);
        assert!(sc.consumed && !sc.need_compose);
        fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Home, 0, 0, 0), &cfg);
        assert_eq!(fsm.cursor(), 2);
    }

    // 41. 双拼分号韵母键在开启 scheme_uses_semicolon 时区分韵母位与标点顶屏位
    #[test]
    fn shuangpin_semicolon_inserts_when_enabled() {
        let mut fsm = SessionFsm::new();
        let cfg = FsmConfig {
            scheme_uses_semicolon: true,
            punct_auto_commit: true,
            punct_auto_commit_mask: 0xFF,
            ..FsmConfig::default()
        };
        // 41a. 空串直接输出中文分号 `；`
        let empty_sc = fsm.on_key(FsmKeyEvent::ascii(b';', 0), &cfg);
        assert!(empty_sc.consumed && fsm.last_commit().commit_text == "；");

        // 41b. 单声母后（奇数位 → 偶数韵母位）作为双拼韵母键插入
        type_letters(&mut fsm, "k", &cfg);
        let sc = fsm.on_key(FsmKeyEvent::ascii(b';', 0), &cfg);
        assert!(sc.consumed && sc.need_compose && fsm.raw() == "k;");

        // 41c. 完整双拼音节后（偶数位 → 新音节奇数声母位）触发中文标点一键顶屏
        fsm.apply_compose_response(
            Some("kan".into()),
            Some(0),
            vec![mk_cand("看", "otoha_top1", 0, 2)],
            1,
            false,
            0,
            false,
            &cfg,
        );
        let commit_sc = fsm.on_key(FsmKeyEvent::ascii(b';', 0), &cfg);
        assert!(commit_sc.consumed && fsm.last_commit().commit_text == "看；");
        assert!(fsm.last_commit().punct_auto_commit);
        assert!(!fsm.is_composing());

        // 41d. 多音节中途第三个字母后（`jbk` -> 3 字节）继续把 `;` 作为韵母键插入
        type_letters(&mut fsm, "jbk", &cfg);
        let mid_sc = fsm.on_key(FsmKeyEvent::ascii(b';', 0), &cfg);
        assert!(mid_sc.consumed && mid_sc.need_compose && fsm.raw() == "jbk;");
    }

    // 42. 只读离线/无模型提示态下空格与数字键均被拦截，不把提示文案上屏
    #[test]
    fn readonly_notice_blocks_space_and_digits() {
        let mut fsm = SessionFsm::new();
        let cfg = FsmConfig::default();
        type_letters(&mut fsm, "ni", &cfg);
        fsm.apply_readonly_notice("Otoha 服务离线".into(), "按 Esc 取消".into());
        assert!(fsm.readonly_notice());
        let sp = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Space, 0, 0, 0), &cfg);
        assert!(sp.consumed && sp.commit_kind == FsmCommitKind::None);
        let d1 = fsm.on_key(FsmKeyEvent::ascii(b'1', 0), &cfg);
        assert!(d1.consumed && d1.commit_kind == FsmCommitKind::None);
        assert!(fsm.is_composing());
    }

    // 43. 繁体候选保留简体 canonical_text 供前文池与诊断使用
    #[test]
    fn traditional_candidate_preserves_canonical_text_on_commit() {
        let mut fsm = SessionFsm::new();
        let cfg = FsmConfig::default();
        type_letters(&mut fsm, "ruanjian", &cfg);
        let mut c = mk_cand("軟體", "otoha", 0, 8);
        c.canonical_text = "软件".to_string();
        fsm.apply_compose_response(Some("ruan'jian".into()), Some(4), vec![c], 1, false, 400, false, &cfg);
        let out = fsm.on_key(FsmKeyEvent::ascii(b',', 0), &cfg);
        assert!(out.consumed && out.commit_kind == FsmCommitKind::PunctAutoCommit);
        assert_eq!(fsm.last_commit().commit_text, "軟體，");
        assert_eq!(fsm.last_commit().canonical_text, "软件，");
    }

    // 44. 标点顶屏前缀词时不丢弃未确认尾码
    #[test]
    fn punct_commit_on_prefix_candidate_keeps_unconfirmed_tail() {
        let mut fsm = SessionFsm::new();
        let cfg = FsmConfig::default();
        type_letters(&mut fsm, "nihao", &cfg);
        fsm.apply_compose_response(
            Some("ni'hao".into()),
            Some(2),
            vec![mk_cand("你", "otoha_lex", 0, 2)],
            1,
            false,
            400,
            false,
            &cfg,
        );
        let out = fsm.on_key(FsmKeyEvent::ascii(b',', 0), &cfg);
        assert!(out.consumed && out.commit_kind == FsmCommitKind::PunctAutoCommit);
        assert_eq!(fsm.last_commit().commit_text, "你hao，");
    }

    // 45. 英文态回合计数：输入两个字符后按 Enter 结算上报
    #[test]
    fn english_mode_turn_reports_on_enter() {
        let mut fsm = SessionFsm::new();
        let cfg = FsmConfig::default();
        fsm.switch_ascii_mode(true, false);
        let a = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Ascii, b'h', 0, 1_000), &cfg);
        assert!(!a.consumed && a.en_turn_report_chars == 0);
        let b = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Ascii, b'i', 0, 2_000), &cfg);
        assert!(!b.consumed && b.en_turn_report_chars == 0);
        let ret = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Return, 0, 0, 3_000), &cfg);
        assert!(!ret.consumed);
        assert_eq!(ret.en_turn_report_chars, 2);
        assert_eq!(ret.direct_ctx_action, FsmDirectCtxAction::Enter);
    }

    // 46. 英文态切换回中文时自动提交当前未完成编码并保留引号配对
    #[test]
    fn switch_ascii_mode_commits_raw_and_preserves_quote_pair() {
        let mut fsm = SessionFsm::new();
        let cfg = FsmConfig::default();
        // 先输入开引号 “
        fsm.on_key(FsmKeyEvent::ascii(b'"', FSM_MOD_SHIFT), &cfg);
        assert_eq!(fsm.last_commit().commit_text, "“");
        // 切英文再切回中文，引号应保持已打开，下一次按 " 产出闭引号 ”
        type_letters(&mut fsm, "abc", &cfg);
        let sw1 = fsm.switch_ascii_mode(true, true);
        assert_eq!(sw1.commit_kind, FsmCommitKind::RawAscii);
        assert_eq!(fsm.last_commit().commit_text, "abc");
        fsm.switch_ascii_mode(false, false);
        let q2 = fsm.on_key(FsmKeyEvent::ascii(b'"', FSM_MOD_SHIFT), &cfg);
        assert!(q2.consumed && fsm.last_commit().commit_text == "”");
    }

    // 47. 直通态前文分类：Enter / 裸 BackSpace / Ctrl+BackSpace
    #[test]
    fn direct_context_key_enter_and_backspace() {
        let mut fsm = SessionFsm::new();
        let cfg = FsmConfig::default();
        let ent = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Return, 0, 0, 0), &cfg);
        assert_eq!(ent.direct_ctx_action, FsmDirectCtxAction::Enter);

        let bs = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::BackSpace, 0, 0, 0), &cfg);
        assert_eq!(bs.direct_ctx_action, FsmDirectCtxAction::BareBackspace);

        let cbs = fsm.on_key(
            FsmKeyEvent::new(FsmKeyCode::BackSpace, 0, FSM_MOD_CTRL, 0),
            &cfg,
        );
        assert_eq!(cbs.direct_ctx_action, FsmDirectCtxAction::CursorBreak);
    }

    // 48. 直通态 Ctrl+A + BackSpace / Delete 判定为整段清空（CursorBreakClearedAll）
    #[test]
    fn direct_context_key_ctrl_a_then_delete_or_backspace() {
        let mut fsm = SessionFsm::new();
        let cfg = FsmConfig::default();
        let ca = fsm.on_key(FsmKeyEvent::ascii(b'a', FSM_MOD_CTRL), &cfg);
        assert!(!ca.consumed && ca.direct_ctx_action == FsmDirectCtxAction::None);
        assert!(fsm.saw_ctrl_a);
        let del = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Delete, 0, 0, 0), &cfg);
        assert_eq!(del.direct_ctx_action, FsmDirectCtxAction::CursorBreakClearedAll);
        assert!(!fsm.saw_ctrl_a);

        fsm.on_key(FsmKeyEvent::ascii(b'A', FSM_MOD_CTRL), &cfg);
        let bs = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::BackSpace, 0, 0, 0), &cfg);
        assert_eq!(bs.direct_ctx_action, FsmDirectCtxAction::CursorBreakClearedAll);
    }

    // 49. 直通态方向键与 Ctrl+V / Ctrl+Z / Ctrl+Shift+Z / Ctrl+X / Ctrl+Y 触发光标打断
    #[test]
    fn direct_context_key_arrows_and_clipboard_shortcuts() {
        let mut fsm = SessionFsm::new();
        let cfg = FsmConfig::default();
        for key in [
            FsmKeyCode::Left,
            FsmKeyCode::Right,
            FsmKeyCode::Up,
            FsmKeyCode::Down,
            FsmKeyCode::Home,
            FsmKeyCode::End,
            FsmKeyCode::PageUp,
            FsmKeyCode::PageDown,
        ] {
            let out = fsm.on_key(FsmKeyEvent::new(key, 0, 0, 0), &cfg);
            assert_eq!(out.direct_ctx_action, FsmDirectCtxAction::CursorBreak);
        }
        for ch in *b"vzxy" {
            let out = fsm.on_key(FsmKeyEvent::ascii(ch, FSM_MOD_CTRL), &cfg);
            assert_eq!(out.direct_ctx_action, FsmDirectCtxAction::CursorBreak);
        }
        let redo = fsm.on_key(FsmKeyEvent::ascii(b'Z', FSM_MOD_CTRL | FSM_MOD_SHIFT), &cfg);
        assert_eq!(redo.direct_ctx_action, FsmDirectCtxAction::CursorBreak);
    }

    // 50. 组合 Alt/Super 快捷键不触发光标打断或直通前文写入
    #[test]
    fn alt_or_super_shortcuts_do_not_trigger_direct_context_action() {
        let mut fsm = SessionFsm::new();
        let cfg = FsmConfig::default();
        let o1 = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Left, 0, FSM_MOD_ALT, 0), &cfg);
        assert!(!o1.consumed && o1.direct_ctx_action == FsmDirectCtxAction::None);
        let o2 = fsm.on_key(FsmKeyEvent::ascii(b'v', FSM_MOD_SUPER), &cfg);
        assert!(!o2.consumed && o2.direct_ctx_action == FsmDirectCtxAction::None);
    }

    // 51. 隐私重置擦除编码、引号、英文回合与最近上屏记录
    #[test]
    fn clear_privacy_and_quotes_wipes_everything() {
        let mut fsm = SessionFsm::new();
        let cfg = FsmConfig::default();
        fsm.on_key(FsmKeyEvent::ascii(b'"', FSM_MOD_SHIFT), &cfg);
        type_letters(&mut fsm, "mima", &cfg);
        fsm.saw_ctrl_a = true;
        let had = fsm.clear_privacy_and_quotes();
        assert!(had);
        assert!(!fsm.is_composing());
        assert!(!fsm.quotes.double_open);
        assert!(!fsm.saw_ctrl_a);
        assert!(fsm.last_commit().commit_text.is_empty());
        assert!(fsm.recent_ascii_tail().is_empty());
    }

    // 52. 主来源归类优先级：otoha_user > otoha_tool/emoji > otoha_word > otoha_alt > neural > lex
    #[test]
    fn primary_source_classification_priority() {
        let lex_piece = FsmConfirmedPiece {
            source: "otoha_lex".into(),
            ..FsmConfirmedPiece::default()
        };
        let neural_piece = FsmConfirmedPiece {
            source: "otoha_partial".into(),
            ..FsmConfirmedPiece::default()
        };
        let user_piece = FsmConfirmedPiece {
            source: "otoha_user".into(),
            ..FsmConfirmedPiece::default()
        };
        assert_eq!(classify_primary_source(std::slice::from_ref(&lex_piece), "otoha_lex"), "otoha_lex");
        assert_eq!(classify_primary_source(std::slice::from_ref(&neural_piece), "otoha_lex"), "otoha");
        assert_eq!(classify_primary_source(std::slice::from_ref(&neural_piece), "otoha_alt"), "otoha_alt");
        assert_eq!(classify_primary_source(std::slice::from_ref(&neural_piece), "otoha_word"), "otoha_word");
        assert_eq!(classify_primary_source(std::slice::from_ref(&neural_piece), "otoha_emoji"), "otoha_tool");
        assert_eq!(classify_primary_source(&[user_piece], "otoha_tool"), "otoha_user");
    }

    // 53. 组句中普通组合键（如 Ctrl+C）透传给宿主应用
    #[test]
    fn composing_passthrough_for_non_editing_ctrl_combo() {
        let mut fsm = SessionFsm::new();
        let cfg = FsmConfig::default();
        type_letters(&mut fsm, "ni", &cfg);
        let ctrl_c = fsm.on_key(FsmKeyEvent::ascii(b'c', FSM_MOD_CTRL), &cfg);
        assert!(!ctrl_c.consumed);
        assert_eq!(fsm.raw(), "ni");
    }

    // 54. 组句中混合锁定段 + 未确认编码按 Enter 拼接上屏且不标记为纯 ASCII
    #[test]
    fn return_after_partial_lock_commits_confirmed_plus_tail() {
        let mut fsm = SessionFsm::new();
        let cfg = FsmConfig::default();
        type_letters(&mut fsm, "nihao", &cfg);
        fsm.apply_compose_response(
            Some("ni'hao".into()),
            Some(2),
            vec![mk_cand("你", "otoha_lex", 0, 2)],
            1,
            false,
            400,
            false,
            &cfg,
        );
        fsm.select_candidate(0, "", false);
        let ret = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Return, 0, 0, 0), &cfg);
        assert!(ret.consumed && ret.commit_kind == FsmCommitKind::RawAscii);
        assert_eq!(fsm.last_commit().commit_text, "你hao");
        assert!(!fsm.last_commit().pure_raw_ascii);
        assert_eq!(fsm.last_commit().pieces.len(), 1);
    }

    // 55. 统计判定辅助函数对汉字、自学习词、工具与纯英文正确区分
    #[test]
    fn stats_record_and_char_count_helpers() {
        let mut rec = FsmCommitRecord {
            body_text: "你好".into(),
            primary_source: "otoha".into(),
            ..FsmCommitRecord::default()
        };
        assert!(commit_should_record_stats(&rec));
        assert_eq!(commit_body_char_count(&rec), 2);

        rec.body_text = "42".into();
        rec.primary_source = "otoha_tool".into();
        assert!(commit_should_record_stats(&rec));

        rec.body_text = "hello".into();
        rec.primary_source = "otoha_lex".into();
        assert!(!commit_should_record_stats(&rec));
    }

    // 56. 繁体模式下以词定字与混合段 Return/CapsLock/Shift 切英文保留简体 canonical_text
    #[test]
    fn traditional_canonical_text_preserved_on_select_char_and_partial_commits() {
        let mut fsm = SessionFsm::new();
        let cfg = FsmConfig::default();

        // 56a: 锁定繁体前缀 "軟體"（canonical="软件"）后，对 "計算機"（canonical="计算机"）按 `[` 取首字
        type_letters(&mut fsm, "ruanjianjisuanji", &cfg);
        let mut prefix_c = mk_cand("軟體", "otoha", 0, 8);
        prefix_c.canonical_text = "软件".into();
        fsm.apply_compose_response(Some("ruan'jian'ji'suan'ji".into()), None, vec![prefix_c], 1, false, 400, false, &cfg);
        fsm.select_candidate(0, "", false);

        let mut tail_c = mk_cand("計算機", "otoha", 8, 16);
        tail_c.canonical_text = "计算机".into();
        fsm.apply_compose_response(Some("ji'suan'ji".into()), None, vec![tail_c], 1, false, 400, false, &cfg);
        let sc = fsm.on_key(FsmKeyEvent::ascii(b'[', 0), &cfg);
        assert!(sc.consumed && sc.commit_kind == FsmCommitKind::SelectChar);
        assert_eq!(fsm.last_commit().commit_text, "軟體計");
        assert_eq!(fsm.last_commit().canonical_text, "软件计");

        // 56b: 锁定繁体前缀后按 Enter 上屏，canonical_text 保留简体前缀 + 尾段编码
        type_letters(&mut fsm, "ruanjianx", &cfg);
        let mut prefix_c2 = mk_cand("軟體", "otoha", 0, 8);
        prefix_c2.canonical_text = "软件".into();
        fsm.apply_compose_response(Some("ruan'jian'x".into()), None, vec![prefix_c2], 1, false, 400, false, &cfg);
        fsm.select_candidate(0, "", false);
        let ret = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Return, 0, 0, 0), &cfg);
        assert!(ret.consumed && ret.commit_kind == FsmCommitKind::RawAscii);
        assert_eq!(fsm.last_commit().commit_text, "軟體x");
        assert_eq!(fsm.last_commit().canonical_text, "软件x");
    }

    // 57. Unicode `u+` 触发要求光标位于末尾，光标位于 0 时不误拼出 `+u`
    #[test]
    fn unicode_trigger_requires_cursor_at_end() {
        let mut fsm = SessionFsm::new();
        let cfg = FsmConfig::default();
        type_letters(&mut fsm, "u", &cfg);
        let home = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Home, 0, 0, 0), &cfg);
        assert!(home.consumed && fsm.cursor() == 0);
        let plus = fsm.on_key(FsmKeyEvent::ascii(b'+', FSM_MOD_SHIFT), &cfg);
        assert!(plus.consumed);
        assert_ne!(fsm.raw(), "+u");
    }

    // 58. 10,000 步确定性伪随机按键与后端响应压力测试：验证全状态机零 panic 与所有边界不变量
    #[test]
    fn deterministic_random_10k_steps_preserve_invariants() {
        let mut fsm = SessionFsm::new();
        let mut cfg = FsmConfig::default();
        let mut rng: u64 = 0x9E37_79B9_7F4A_7C15;
        let next_u64 = |s: &mut u64| -> u64 {
            *s ^= *s << 13;
            *s ^= *s >> 7;
            *s ^= *s << 17;
            *s
        };
        let key_pool: &[FsmKeyEvent] = &[
            FsmKeyEvent::ascii(b'a', 0),
            FsmKeyEvent::ascii(b'n', 0),
            FsmKeyEvent::ascii(b'i', 0),
            FsmKeyEvent::ascii(b'h', 0),
            FsmKeyEvent::ascii(b'o', 0),
            FsmKeyEvent::ascii(b'u', 0),
            FsmKeyEvent::ascii(b'\'', 0),
            FsmKeyEvent::ascii(b';', 0),
            FsmKeyEvent::ascii(b'=', 0),
            FsmKeyEvent::ascii(b'+', FSM_MOD_SHIFT),
            FsmKeyEvent::ascii(b'1', 0),
            FsmKeyEvent::ascii(b'2', 0),
            FsmKeyEvent::ascii(b'0', 0),
            FsmKeyEvent::ascii(b',', 0),
            FsmKeyEvent::ascii(b'.', 0),
            FsmKeyEvent::ascii(b'[', 0),
            FsmKeyEvent::ascii(b']', 0),
            FsmKeyEvent::ascii(b'-', 0),
            FsmKeyEvent::ascii(b'"', FSM_MOD_SHIFT),
            FsmKeyEvent::ascii(b'.', FSM_MOD_CTRL),
            FsmKeyEvent::new(FsmKeyCode::Space, 0, 0, 0),
            FsmKeyEvent::new(FsmKeyCode::Return, 0, 0, 0),
            FsmKeyEvent::new(FsmKeyCode::BackSpace, 0, 0, 0),
            FsmKeyEvent::new(FsmKeyCode::Delete, 0, 0, 0),
            FsmKeyEvent::new(FsmKeyCode::Escape, 0, 0, 0),
            FsmKeyEvent::new(FsmKeyCode::Tab, 0, 0, 0),
            FsmKeyEvent::new(FsmKeyCode::Left, 0, 0, 0),
            FsmKeyEvent::new(FsmKeyCode::Right, 0, 0, 0),
            FsmKeyEvent::new(FsmKeyCode::Up, 0, 0, 0),
            FsmKeyEvent::new(FsmKeyCode::Down, 0, 0, 0),
            FsmKeyEvent::new(FsmKeyCode::Home, 0, 0, 0),
            FsmKeyEvent::new(FsmKeyCode::End, 0, 0, 0),
            FsmKeyEvent::new(FsmKeyCode::PageUp, 0, 0, 0),
            FsmKeyEvent::new(FsmKeyCode::PageDown, 0, 0, 0),
            FsmKeyEvent::new(FsmKeyCode::CapsLock, 0, 0, 0),
        ];

        for step in 0..10_000usize {
            let r = next_u64(&mut rng);
            if step % 257 == 0 {
                cfg.scheme_uses_semicolon = (r & 1) != 0;
                cfg.comma_period_paging = (r & 2) != 0;
                cfg.select_char_brackets = (r & 4) != 0;
                cfg.punct_auto_commit = (r & 8) != 0;
                cfg.horizontal_nav = (r & 16) != 0;
                cfg.page_size = (3 + ((r >> 5) % 7)) as u8;
            }
            if step % 311 == 0 {
                let _ = fsm.switch_ascii_mode((r & 1) != 0, (r & 2) != 0);
            }
            let mut ev = key_pool[(r as usize) % key_pool.len()];
            ev.now_us = (step as u64) * 15_000;
            let outcome = fsm.on_key(ev, &cfg);

            if outcome.need_compose && !fsm.raw().is_empty() {
                let seg = fsm.seg_start();
                let raw_len = fsm.raw().len();
                let mid = seg + ((raw_len - seg).max(1) / 2);
                let mut c1 = mk_cand("測試詞組", "otoha", seg, raw_len);
                c1.canonical_text = "测试词组".into();
                let c2 = mk_cand("单", "otoha_word", seg, mid.max(seg + 1).min(raw_len));
                let c3 = mk_cand("備選", "otoha_alt", seg, raw_len);
                let cands = match (r >> 12) % 4 {
                    0 => vec![c1, c2, c3],
                    1 => vec![c2],
                    2 => vec![mk_cand("OtohaRuntime 离线", "otoha_offline", seg, raw_len)],
                    _ => vec![],
                };
                let prev_cut = if (r & 32) != 0 && mid > seg { Some(mid) } else { None };
                fsm.apply_compose_response(
                    Some(fsm.tail().to_string()),
                    prev_cut,
                    cands,
                    2,
                    (r & 64) != 0,
                    400,
                    false,
                    &cfg,
                );
            }

            // 严格不变量校验
            let raw = fsm.raw();
            assert!(fsm.seg_start() <= raw.len());
            assert!(fsm.cursor() <= raw.len());
            assert!(fsm.cursor() >= fsm.seg_start());
            assert!(raw.is_char_boundary(fsm.seg_start()));
            assert!(raw.is_char_boundary(fsm.cursor()));
            if !fsm.candidates().is_empty() {
                assert!(fsm.selected_idx < fsm.candidates().len());
            } else {
                assert_eq!(fsm.selected_idx, 0);
            }
        }
    }

    #[test]
    fn non_advancing_candidate_end_commits_instead_of_looping() {
        let mut fsm = SessionFsm::new();
        let cfg = FsmConfig::default();
        for ch in *b"nihao" {
            let _ = fsm.on_key(FsmKeyEvent::ascii(ch, 0), &cfg);
        }
        // 构造畸形/陈旧候选：end == seg_start (0) < raw.len() (5)，必须直接整串上屏并结束组合，绝不卡死在非递增前缀锁
        let malformed = mk_cand("异常词", "otoha_word", 0, 0);
        fsm.apply_compose_response(
            Some("nihao".into()),
            None,
            vec![malformed],
            0,
            false,
            400,
            false,
            &cfg,
        );
        let outcome = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Space, 0, 0, 0), &cfg);
        assert_ne!(outcome.commit_kind, FsmCommitKind::None);
        assert_eq!(fsm.last_commit().commit_text, "异常词");
        assert!(!fsm.is_composing());
        assert_eq!(fsm.seg_start(), 0);
    }

    #[test]
    fn segmented_selection_marks_was_top1_false_even_if_final_tail_picks_first() {
        let mut fsm = SessionFsm::new();
        let cfg = FsmConfig::default();
        type_letters(&mut fsm, "nihaoshijie", &cfg);
        fsm.apply_compose_response(
            Some("ni'hao'shi'jie".into()),
            Some(8),
            vec![
                mk_cand("你号世界", "otoha", 0, 11),
                mk_cand("你好", "otoha_word", 0, 5),
            ],
            1,
            false,
            400,
            false,
            &cfg,
        );
        // 锁定前缀第 2 项「你好」
        let seg_out = fsm.on_key(FsmKeyEvent::ascii(b'2', 0), &cfg);
        assert!(seg_out.consumed && seg_out.need_compose);
        assert_eq!(fsm.confirmed(), "你好");
        assert_eq!(fsm.seg_start(), 5);

        // 尾段选择第 1 项「世界」上屏：因为经过分段改选，整体 was_top1 必须为 false
        fsm.apply_compose_response(
            Some("shi'jie".into()),
            Some(3),
            vec![mk_cand("世界", "otoha", 5, 11)],
            1,
            false,
            400,
            false,
            &cfg,
        );
        let commit_out = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Space, 0, 0, 0), &cfg);
        assert!(commit_out.consumed && commit_out.commit_kind == FsmCommitKind::Candidate);
        assert_eq!(fsm.last_commit().commit_text, "你好世界");
        assert!(!fsm.last_commit().was_top1);
    }

    #[test]
    fn ctrl_left_right_jumps_syllable_cuts_including_explicit_apostrophe_and_prev_cut() {
        // 1. 后端分节撇号对齐
        assert_eq!(
            compute_tail_syllable_cuts(b"nihaoshijie", b"ni'hao'shi'jie", Some(8)),
            vec![2, 5, 8]
        );
        // 2. 用户手打隔音撇号（如 xi'an / ni'hao'ma）同样应提供音节跳转点
        assert_eq!(
            compute_tail_syllable_cuts(b"xi'an", b"xi'an", None),
            vec![3]
        );
        assert_eq!(
            compute_tail_syllable_cuts(b"ni'hao'ma", b"ni'hao'ma", None),
            vec![3, 7]
        );
        // 3. 双拼展开无法逐字节对齐时回退到 prev_syllable_cut，且越界 cut 须忽略
        assert_eq!(
            compute_tail_syllable_cuts(b"nhsj", b"ni'hao'shi'jie", Some(2)),
            vec![2]
        );
        assert_eq!(
            compute_tail_syllable_cuts(b"nh", b"ni'hao", Some(0)),
            Vec::<usize>::new()
        );
        assert_eq!(
            compute_tail_syllable_cuts(b"nh", b"ni'hao", Some(2)),
            Vec::<usize>::new()
        );

        // 4. 在状态机内验证 Ctrl+Left / Ctrl+Right 沿音节边界跳转
        let mut fsm = SessionFsm::new();
        let cfg = FsmConfig::default();
        type_letters(&mut fsm, "nihaoshijie", &cfg);
        fsm.apply_compose_response(
            Some("ni'hao'shi'jie".into()),
            Some(8),
            vec![mk_cand("你好世界", "otoha", 0, 11)],
            1,
            false,
            400,
            false,
            &cfg,
        );
        assert_eq!(fsm.cursor(), 11);
        let l1 = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Left, 0, FSM_MOD_CTRL, 0), &cfg);
        assert!(l1.consumed && l1.panel_changed && fsm.cursor() == 8);
        let l2 = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Left, 0, FSM_MOD_CTRL, 0), &cfg);
        assert!(l2.consumed && l2.panel_changed && fsm.cursor() == 5);
        let r1 = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Right, 0, FSM_MOD_CTRL, 0), &cfg);
        assert!(r1.consumed && r1.panel_changed && fsm.cursor() == 8);
    }

    #[test]
    fn switch_ascii_mode_and_primary_source_priority_match_contract() {
        // primary_source 优先级：otoha_user > otoha_tool/emoji > otoha_word > otoha_alt > otoha > otoha_lex
        let piece = |src: &str| FsmConfirmedPiece {
            text: "测".into(),
            canonical_text: "测".into(),
            source: src.into(),
            preedit: "ce".into(),
            code_start: 0,
            code_end: 2,
            candidate_index: 0,
        };
        assert_eq!(classify_primary_source(&[piece("otoha_user")], "otoha_lex"), "otoha_user");
        assert_eq!(classify_primary_source(&[piece("otoha_emoji")], "otoha_lex"), "otoha_tool");
        assert_eq!(classify_primary_source(&[piece("otoha_word")], "otoha_lex"), "otoha_word");
        assert_eq!(classify_primary_source(&[piece("otoha_alt")], "otoha_lex"), "otoha_alt");
        assert_eq!(classify_primary_source(&[piece("otoha")], "otoha_lex"), "otoha");
        assert_eq!(classify_primary_source(&[piece("otoha_lex")], "otoha_lex"), "otoha_lex");

        // switch_ascii_mode(commit_raw=true) 上屏并通知清空；commit_raw=false 不上屏
        let mut fsm = SessionFsm::new();
        let cfg = FsmConfig::default();
        type_letters(&mut fsm, "hello", &cfg);
        let out_keep = fsm.switch_ascii_mode(true, false);
        assert_eq!(out_keep.commit_kind, FsmCommitKind::None);
        assert!(!out_keep.need_clear_panel);
        assert!(fsm.ascii_mode);

        let out_commit = fsm.switch_ascii_mode(true, true);
        assert_eq!(out_commit.commit_kind, FsmCommitKind::RawAscii);
        assert!(out_commit.need_clear_panel);
        assert!(out_commit.need_notify_session_clear);
        assert_eq!(fsm.last_commit().commit_text, "hello");

        // auto_commit_punct_bit 与 compute_tail_syllable_cuts 边界校验
        assert_eq!(auto_commit_punct_bit(b','), 1 << 0);
        assert_eq!(auto_commit_punct_bit(b'^'), 1 << 7);
        assert_eq!(auto_commit_punct_bit(b'a'), 0);
        // 前导撇号不得产生 0 切分点；尾部多余字符不对齐时回退 prev_syllable_cut
        assert_eq!(compute_tail_syllable_cuts(b"nihao", b"'ni'hao", None), vec![2]);
        assert_eq!(compute_tail_syllable_cuts(b"nihao", b"ni'hao'x", Some(2)), vec![2]);
        assert_eq!(compute_tail_syllable_cuts(b"ni", b"ni'", None), Vec::<usize>::new());
    }

    #[test]
    fn shift_braces_map_corner_quotes_across_modes_and_composing() {
        let mut fsm = SessionFsm::new();
        let mut cfg = FsmConfig::default();

        // 1. 默认 Corner 模式：空态 { / } 直接输出 「 / 」
        let o1 = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Ascii, b'{', FSM_MOD_SHIFT, 0), &cfg);
        assert!(o1.consumed && o1.commit_kind == FsmCommitKind::Punct);
        assert_eq!(fsm.last_commit().commit_text, "「");
        let o2 = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Ascii, b'}', FSM_MOD_SHIFT, 0), &cfg);
        assert!(o2.consumed && o2.commit_kind == FsmCommitKind::Punct);
        assert_eq!(fsm.last_commit().commit_text, "」");

        // 2. 组句态按 } 上屏首选并附带 」
        type_letters(&mut fsm, "nihao", &cfg);
        fsm.apply_compose_response(
            Some("ni'hao".into()),
            None,
            vec![mk_cand("你好", "otoha", 0, 5)],
            1,
            false,
            0,
            false,
            &cfg,
        );
        let oc = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Ascii, b'}', FSM_MOD_SHIFT, 0), &cfg);
        assert!(oc.consumed && oc.commit_kind == FsmCommitKind::Candidate);
        assert_eq!(fsm.last_commit().commit_text, "你好」");

        // 3. DoubleCorner 模式输出 『 / 』；Halfwidth 模式透传半角 { / }
        cfg.brace_punct_mode = OtohaBracePunctMode::DoubleCorner as u8;
        let od = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Ascii, b'{', FSM_MOD_SHIFT, 0), &cfg);
        assert!(od.consumed && fsm.last_commit().commit_text == "『");

        cfg.brace_punct_mode = OtohaBracePunctMode::Halfwidth as u8;
        let oh = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Ascii, b'{', FSM_MOD_SHIFT, 0), &cfg);
        assert!(!oh.consumed && oh.direct_ctx_ascii == b'{');

        // 4. 半角标点态（Ctrl+.）下即使 Corner 模式也透传半角 {
        cfg.brace_punct_mode = OtohaBracePunctMode::Corner as u8;
        fsm.toggle_ascii_punct();
        let oa = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Ascii, b'{', FSM_MOD_SHIFT, 0), &cfg);
        assert!(!oa.consumed && oa.direct_ctx_ascii == b'{');
    }

    #[test]
    fn eq_mode_accepts_extended_expr_and_allows_digit_pick_in_symbol_panel() {
        let mut fsm = SessionFsm::new();
        let cfg = FsmConfig {
            page_size: 3,
            ..FsmConfig::default()
        };

        // 1. 科学计算器与单位换算扩展字符（字母、>、括号、逗号）
        let _ = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Ascii, b'=', 0, 0), &cfg);
        for &b in b"100km>mi" {
            let mods = if b == b'>' { FSM_MOD_SHIFT } else { 0 };
            let o = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Ascii, b, mods, 0), &cfg);
            assert!(o.consumed && o.need_compose);
        }
        assert_eq!(fsm.raw(), "=100km>mi");
        fsm.clear_session();

        // 2. 符号面板 `=sx` 下数字键 2 选词、`=` 翻页而非拼入编码
        let _ = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Ascii, b'=', 0, 0), &cfg);
        let _ = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Ascii, b's', 0, 0), &cfg);
        let _ = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Ascii, b'x', 0, 0), &cfg);
        assert_eq!(fsm.raw(), "=sx");
        fsm.apply_compose_response(
            Some("=sx".into()),
            None,
            vec![
                mk_cand("≠", "otoha_tool", 0, 3),
                mk_cand("≤", "otoha_tool", 0, 3),
                mk_cand("≥", "otoha_tool", 0, 3),
                mk_cand("≈", "otoha_tool", 0, 3),
            ],
            0,
            false,
            0,
            false,
            &cfg,
        );
        // `=` 翻页至第 2 页（索引 3 -> ≈）
        let pg = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Ascii, b'=', 0, 0), &cfg);
        assert!(pg.consumed && pg.panel_changed && !pg.need_compose);
        assert_eq!(fsm.raw(), "=sx");
        // `-` 翻回第 1 页后按 `2` 选中 `≤`
        let pg_back = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Ascii, b'-', 0, 0), &cfg);
        assert!(pg_back.consumed && pg_back.panel_changed);
        let pick = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Ascii, b'2', 0, 0), &cfg);
        assert!(pick.consumed && pick.commit_kind == FsmCommitKind::Candidate);
        assert_eq!(fsm.last_commit().commit_text, "≤");
    }

    // --- 二维多粒度词组修订矩阵与自动标点预留热键单元测试 ---

    fn mk_sample_matrix() -> ComposeMatrixPayload {
        // 4 个音节列，对应 "woquwangming" (rel: 0..2, 2..4, 4..8, 8..12)
        // 词块 0: [0..2) "我去" (alt: ["握拳", "我取"])
        // 词块 1: [2..3) "网"   (alt: [] -> 无多字替换词，验证平滑吸附到单字区)
        // 词块 2: [3..4) "名"   (alt: ["明"])
        use crate::matrix_state::{MatrixCharColumn, MatrixWordChunk};
        ComposeMatrixPayload {
            word_row_count: 2,
            word_chunks: vec![
                MatrixWordChunk {
                    col_start: 0,
                    col_end: 2,
                    rel_start: 0,
                    rel_end: 4,
                    current_text: "我去".into(),
                    min_margin: 0.9,
                    pinned: false,
                    explicit_pin: false,
                    alt_words: vec!["握拳".into(), "我取".into()],
                },
                MatrixWordChunk {
                    col_start: 2,
                    col_end: 3,
                    rel_start: 4,
                    rel_end: 8,
                    current_text: "网".into(),
                    min_margin: 0.1,
                    pinned: false,
                    explicit_pin: false,
                    alt_words: vec![],
                },
                MatrixWordChunk {
                    col_start: 3,
                    col_end: 4,
                    rel_start: 8,
                    rel_end: 12,
                    current_text: "名".into(),
                    min_margin: 0.4,
                    pinned: false,
                    explicit_pin: false,
                    alt_words: vec!["明".into()],
                },
            ],
            char_columns: vec![
                MatrixCharColumn {
                    col_idx: 0,
                    rel_start: 0,
                    rel_end: 2,
                    current_char: "我".into(),
                    margin: 0.9,
                    pinned: false,
                    alt_chars: vec!["握".into(), "卧".into(), "沃".into(), "斡".into(), "涡".into(), "蜗".into()],
                },
                MatrixCharColumn {
                    col_idx: 1,
                    rel_start: 2,
                    rel_end: 4,
                    current_char: "去".into(),
                    margin: 0.95,
                    pinned: false,
                    alt_chars: vec!["取".into(), "区".into()],
                },
                MatrixCharColumn {
                    col_idx: 2,
                    rel_start: 4,
                    rel_end: 8,
                    current_char: "网".into(),
                    margin: 0.1,
                    pinned: false,
                    alt_chars: vec![
                        "王".into(),
                        "往".into(),
                        "望".into(),
                        "汪".into(),
                        "亡".into(),
                        "忘".into(),
                        "妄".into(),
                        "旺".into(),
                        "枉".into(),
                    ],
                },
                MatrixCharColumn {
                    col_idx: 3,
                    rel_start: 8,
                    rel_end: 12,
                    current_char: "名".into(),
                    margin: 0.4,
                    pinned: false,
                    alt_chars: vec!["明".into(), "鸣".into()],
                },
            ],
            initial_focus: (1, 0, 0),
        }
    }

    fn setup_composing_matrix(fsm: &mut SessionFsm, cfg: &FsmConfig) {
        type_letters(fsm, "woquwangming", cfg);
        fsm.apply_compose_response(
            Some("wo'qu'wang'ming".into()),
            Some(8),
            vec![mk_cand("我去网名", "otoha", 0, 12)],
            2,
            true,
            400,
            false,
            cfg,
        );
        let trig = fsm.on_key(
            FsmKeyEvent::new(FsmKeyCode::Down, 0, FSM_MOD_CTRL, 0),
            cfg,
        );
        assert!(trig.consumed && trig.need_compose && fsm.is_matrix_active() && fsm.want_matrix());
        fsm.apply_matrix_payload(mk_sample_matrix());
        assert!(!fsm.want_matrix());
    }

    #[test]
    fn matrix_trigger_modes_and_off() {
        let cfg = FsmConfig::default();

        // Tab trigger
        let mut fsm = SessionFsm::new();
        fsm.set_matrix_config(MatrixConfig {
            chunk_grid_trigger_key: MatrixTriggerKey::Tab,
            ..MatrixConfig::default()
        });
        type_letters(&mut fsm, "nihao", &cfg);
        fsm.apply_compose_response(
            Some("ni'hao".into()),
            None,
            vec![mk_cand("你好", "otoha", 0, 5)],
            2,
            true,
            400,
            false,
            &cfg,
        );
        let out = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Tab, 0, 0, 0), &cfg);
        assert!(out.consumed && out.need_compose && fsm.is_matrix_active() && fsm.want_matrix());

        // Down trigger
        let mut fsm2 = SessionFsm::new();
        fsm2.set_matrix_config(MatrixConfig {
            chunk_grid_trigger_key: MatrixTriggerKey::Down,
            ..MatrixConfig::default()
        });
        type_letters(&mut fsm2, "nihao", &cfg);
        fsm2.apply_compose_response(
            Some("ni'hao".into()),
            None,
            vec![mk_cand("你好", "otoha", 0, 5)],
            1,
            false,
            400,
            false,
            &cfg,
        );
        let out2 = fsm2.on_key(FsmKeyEvent::new(FsmKeyCode::Down, 0, 0, 0), &cfg);
        assert!(out2.consumed && out2.need_compose && fsm2.is_matrix_active());

        // Shift+Tab trigger (both IsoLeftTab and Tab+Shift)
        let mut fsm3 = SessionFsm::new();
        fsm3.set_matrix_config(MatrixConfig {
            chunk_grid_trigger_key: MatrixTriggerKey::ShiftTab,
            ..MatrixConfig::default()
        });
        type_letters(&mut fsm3, "nihao", &cfg);
        fsm3.apply_compose_response(
            Some("ni'hao".into()),
            None,
            vec![mk_cand("你好", "otoha", 0, 5)],
            2,
            false,
            400,
            false,
            &cfg,
        );
        let out3 = fsm3.on_key(FsmKeyEvent::new(FsmKeyCode::IsoLeftTab, 0, 0, 0), &cfg);
        assert!(out3.consumed && out3.need_compose && fsm3.is_matrix_active());

        // Disabled via Off
        let mut fsm4 = SessionFsm::new();
        fsm4.set_matrix_config(MatrixConfig {
            chunk_grid_trigger_key: MatrixTriggerKey::Off,
            ..MatrixConfig::default()
        });
        type_letters(&mut fsm4, "nihao", &cfg);
        let out4 = fsm4.on_key(FsmKeyEvent::new(FsmKeyCode::Down, 0, FSM_MOD_CTRL, 0), &cfg);
        assert!(!out4.consumed && !fsm4.is_matrix_active());

        // Disabled via chunk_grid_enabled = false
        let mut fsm5 = SessionFsm::new();
        fsm5.set_matrix_config(MatrixConfig {
            chunk_grid_enabled: false,
            ..MatrixConfig::default()
        });
        type_letters(&mut fsm5, "nihao", &cfg);
        let out5 = fsm5.on_key(FsmKeyEvent::new(FsmKeyCode::Down, 0, FSM_MOD_CTRL, 0), &cfg);
        assert!(!out5.consumed && !fsm5.is_matrix_active());
    }

    #[test]
    fn matrix_2d_navigation_and_col_memory() {
        let mut fsm = SessionFsm::new();
        let cfg = FsmConfig::default();
        setup_composing_matrix(&mut fsm, &cfg);

        // Initial focus: WordRows (col 0, row 0)
        assert_eq!(fsm.matrix_state().zone, MatrixZone::WordRows);
        assert_eq!(fsm.matrix_state().col_idx, 0);
        assert_eq!(fsm.matrix_state().row_in_zone, 0);

        // Down -> row 1 in WordRows (chunk 0 has 2 alt words)
        fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Down, 0, 0, 0), &cfg);
        assert_eq!((fsm.matrix_state().zone, fsm.matrix_state().col_idx, fsm.matrix_state().row_in_zone), (MatrixZone::WordRows, 0, 1));

        // Down -> CharRows (col 0, row 0)
        fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Down, 0, 0, 0), &cfg);
        assert_eq!((fsm.matrix_state().zone, fsm.matrix_state().col_idx, fsm.matrix_state().row_in_zone), (MatrixZone::CharRows, 0, 0));

        // Right in CharRows -> col 1 (preserves row 0), then Down to row 1
        fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Right, 0, 0, 0), &cfg);
        fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Down, 0, 0, 0), &cfg);
        assert_eq!((fsm.matrix_state().zone, fsm.matrix_state().col_idx, fsm.matrix_state().row_in_zone), (MatrixZone::CharRows, 1, 1));

        // Up from col 1 row 1 -> col 1 row 0 -> WordRows col 1 row 1 (bottom-most of chunk 0!)
        fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Up, 0, 0, 0), &cfg);
        fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Up, 0, 0, 0), &cfg);
        assert_eq!((fsm.matrix_state().zone, fsm.matrix_state().col_idx, fsm.matrix_state().row_in_zone), (MatrixZone::WordRows, 1, 1));

        // Right from chunk 0 (alt_words len=2) -> chunk 1 (alt_words empty) snaps smoothly to CharRows (col 2, row 0)
        fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Right, 0, 0, 0), &cfg);
        assert_eq!((fsm.matrix_state().zone, fsm.matrix_state().col_idx, fsm.matrix_state().row_in_zone), (MatrixZone::CharRows, 2, 0));

        // Up from col 2 CharRows row 0 (chunk 1 has no alt_words) -> HeaderRow0 col 2
        fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Up, 0, 0, 0), &cfg);
        assert_eq!((fsm.matrix_state().zone, fsm.matrix_state().col_idx, fsm.matrix_state().row_in_zone), (MatrixZone::HeaderRow0, 2, 0));

        // Down from HeaderRow0 col 2 -> CharRows col 2 (since no alt_words)
        fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Down, 0, 0, 0), &cfg);
        assert_eq!((fsm.matrix_state().zone, fsm.matrix_state().col_idx, fsm.matrix_state().row_in_zone), (MatrixZone::CharRows, 2, 0));

        // HeaderRow0 chunk jump: Right -> chunk 2 (col 3), Left -> chunk 1 (col 2), Left -> chunk 0 (col 0)
        fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Up, 0, 0, 0), &cfg);
        fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Right, 0, 0, 0), &cfg);
        assert_eq!(fsm.matrix_state().col_idx, 3);
        fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Left, 0, 0, 0), &cfg);
        assert_eq!(fsm.matrix_state().col_idx, 2);
        fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Left, 0, 0, 0), &cfg);
        assert_eq!(fsm.matrix_state().col_idx, 0);

        // WordRows clamping: row 1 on chunk 0 -> Right (chunk 1 empty -> CharRows col 2) -> back to WordRows col 3 (only 1 alt word)
        fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Down, 0, 0, 0), &cfg); // WordRows col 0 row 0
        fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Down, 0, 0, 0), &cfg); // WordRows col 0 row 1
        fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Right, 0, 0, 0), &cfg); // snaps to CharRows col 2 row 0
        fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Right, 0, 0, 0), &cfg); // CharRows col 3 row 0
        fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Up, 0, 0, 0), &cfg); // WordRows col 3 row 0
        assert_eq!((fsm.matrix_state().zone, fsm.matrix_state().col_idx, fsm.matrix_state().row_in_zone), (MatrixZone::WordRows, 3, 0));
    }

    #[test]
    fn matrix_single_column_independent_scroll() {
        let mut fsm = SessionFsm::new();
        let cfg = FsmConfig::default();
        setup_composing_matrix(&mut fsm, &cfg);

        // Jump to CharRows col 2 (9 alt chars)
        fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Right, 0, 0, 0), &cfg); // snaps to CharRows col 2 row 0
        assert_eq!((fsm.matrix_state().zone, fsm.matrix_state().col_idx), (MatrixZone::CharRows, 2));

        // Down x3 reaches bottom visible row (row 3) with scroll still 0
        for r in 1..=3 {
            fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Down, 0, 0, 0), &cfg);
            assert_eq!(fsm.matrix_state().row_in_zone, r);
            assert_eq!(fsm.matrix_state().col_scroll(2), 0);
        }

        // Next Down scrolls ONLY col 2 to 1; cols 0, 1, 3 stay at 0!
        fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Down, 0, 0, 0), &cfg);
        assert_eq!(fsm.matrix_state().col_scroll(2), 1);
        assert_eq!(fsm.matrix_state().row_in_zone, 3);
        assert_eq!(fsm.matrix_state().col_scroll(0), 0);
        assert_eq!(fsm.matrix_state().col_scroll(1), 0);
        assert_eq!(fsm.matrix_state().col_scroll(3), 0);

        // PageDown / '=' advances col 2 by 4 (1 -> 5, max = 9 - 4 = 5)
        fsm.on_key(FsmKeyEvent::new(FsmKeyCode::PageDown, 0, 0, 0), &cfg);
        assert_eq!(fsm.matrix_state().col_scroll(2), 5);
        assert_eq!(fsm.matrix_state().col_scroll(0), 0);

        // '=' at bottom is clamped at max_scroll = 5
        let noop = fsm.on_key(FsmKeyEvent::ascii(b'=', 0), &cfg);
        assert!(noop.consumed && !noop.panel_changed);
        assert_eq!(fsm.matrix_state().col_scroll(2), 5);

        // '-' scrolls up by 4 (5 -> 1)
        fsm.on_key(FsmKeyEvent::ascii(b'-', 0), &cfg);
        assert_eq!(fsm.matrix_state().col_scroll(2), 1);

        // Up x3 reaches row 0 with scroll still 1; next Up scrolls col 2 back to 0
        for _ in 0..3 {
            fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Up, 0, 0, 0), &cfg);
        }
        assert_eq!(fsm.matrix_state().row_in_zone, 0);
        assert_eq!(fsm.matrix_state().col_scroll(2), 1);
        fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Up, 0, 0, 0), &cfg);
        assert_eq!(fsm.matrix_state().col_scroll(2), 0);
        assert_eq!(fsm.matrix_state().col_scroll(0), 0);
        assert_eq!(fsm.matrix_state().col_scroll(1), 0);
        assert_eq!(fsm.matrix_state().col_scroll(3), 0);

        // Re-applying payload resets all scroll offsets to 0
        assert!(fsm.matrix_scroll_col(2, 4));
        assert_eq!(fsm.matrix_state().col_scroll(2), 4);
        fsm.apply_matrix_payload(mk_sample_matrix());
        assert_eq!(fsm.matrix_state().col_scroll(2), 0);
    }

    #[test]
    fn matrix_header_pin_unpin_toggle() {
        let mut fsm = SessionFsm::new();
        let cfg = FsmConfig::default();
        setup_composing_matrix(&mut fsm, &cfg);

        // Move to HeaderRow0 col 0 ("我去")
        fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Up, 0, 0, 0), &cfg);
        assert_eq!((fsm.matrix_state().zone, fsm.matrix_state().col_idx), (MatrixZone::HeaderRow0, 0));

        // Enter pins chunk 0 locally (explicit_pin = true, no repredict)
        let pin_out = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Return, 0, 0, 0), &cfg);
        assert!(pin_out.consumed && pin_out.panel_changed && !pin_out.need_compose);
        assert_eq!(fsm.pinned_spans().len(), 1);
        assert_eq!(fsm.pinned_spans()[0].text, "我去");
        assert!(fsm.pinned_spans()[0].explicit_pin);

        // Enter again unpins chunk 0; under LockLeftAuto triggers repredict with want_matrix = true
        let unpin_out = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Return, 0, 0, 0), &cfg);
        assert!(unpin_out.consumed && unpin_out.panel_changed && unpin_out.need_compose);
        assert!(fsm.want_matrix());
        assert!(fsm.pinned_spans().is_empty());
    }

    #[test]
    fn matrix_lock_left_auto_vs_shift_enter_vs_explicit() {
        let mut fsm = SessionFsm::new();
        let cfg = FsmConfig::default();
        setup_composing_matrix(&mut fsm, &cfg);

        // First explicitly pin right chunk 2 ("名", 8..12)
        fsm.matrix_click_cell(MatrixZone::HeaderRow0, 3, 0, false);
        assert_eq!(fsm.pinned_spans().len(), 1);
        assert_eq!(fsm.pinned_spans()[0].rel_start, 8);

        // Click alt word "握拳" on chunk 0 (0..4) with LockLeftAuto
        let res = fsm.matrix_click_cell(MatrixZone::WordRows, 0, 0, false);
        assert!(res.consumed && res.panel_changed && res.need_compose && fsm.want_matrix());
        assert_eq!(fsm.pinned_spans().len(), 2);
        assert_eq!(fsm.pinned_spans()[0].text, "握拳");
        assert!(fsm.pinned_spans()[0].explicit_pin);
        // Right explicit pin preserved!
        assert_eq!(fsm.pinned_spans()[1].text, "名");
        assert!(fsm.pinned_spans()[1].explicit_pin);

        // Shift+Enter does local static replacement without neural repredict
        let res_shift = fsm.matrix_click_cell(MatrixZone::WordRows, 0, 0, true);
        assert!(res_shift.consumed && res_shift.panel_changed && !res_shift.need_compose);
        assert!(!fsm.want_matrix());
        // Swapped back to "我去" cleanly (no duplicate in alt_words!)
        let chunk0 = &fsm.matrix_state().matrix.as_ref().unwrap().word_chunks[0];
        assert_eq!(chunk0.current_text, "我去");
        assert_eq!(chunk0.alt_words, vec!["握拳", "我取"]);

        // Explicit mode also replaces locally without repredict
        let mut fsm2 = SessionFsm::new();
        fsm2.set_matrix_config(MatrixConfig {
            chunk_repredict_mode: crate::matrix_state::MatrixRepredictMode::Explicit,
            ..MatrixConfig::default()
        });
        setup_composing_matrix(&mut fsm2, &cfg);
        let res_exp = fsm2.on_key(FsmKeyEvent::new(FsmKeyCode::Return, 0, 0, 0), &cfg);
        assert!(res_exp.consumed && res_exp.panel_changed && !res_exp.need_compose);
        assert_eq!(fsm2.pinned_spans()[0].text, "握拳");
        assert!(fsm2.pinned_spans()[0].explicit_pin);
    }

    #[test]
    fn matrix_single_char_split_of_multichar_pin() {
        let mut fsm = SessionFsm::new();
        let cfg = FsmConfig::default();
        use crate::matrix_state::{MatrixCharColumn, MatrixWordChunk};
        let payload = ComposeMatrixPayload {
            word_row_count: 1,
            word_chunks: vec![MatrixWordChunk {
                col_start: 0,
                col_end: 3,
                rel_start: 0,
                rel_end: 7,
                current_text: "你好吗".into(),
                min_margin: 0.5,
                pinned: false,
                explicit_pin: false,
                alt_words: vec!["拟好吗".into()],
            }],
            char_columns: vec![
                MatrixCharColumn {
                    col_idx: 0,
                    rel_start: 0,
                    rel_end: 2,
                    current_char: "你".into(),
                    margin: 0.8,
                    pinned: false,
                    alt_chars: vec!["拟".into()],
                },
                MatrixCharColumn {
                    col_idx: 1,
                    rel_start: 2,
                    rel_end: 5,
                    current_char: "好".into(),
                    margin: 0.2,
                    pinned: false,
                    alt_chars: vec!["号".into()],
                },
                MatrixCharColumn {
                    col_idx: 2,
                    rel_start: 5,
                    rel_end: 7,
                    current_char: "吗".into(),
                    margin: 0.9,
                    pinned: false,
                    alt_chars: vec!["嘛".into()],
                },
            ],
            initial_focus: (2, 1, 0),
        };
        type_letters(&mut fsm, "nihaoma", &cfg);
        fsm.apply_compose_response(
            Some("ni'hao'ma".into()),
            Some(5),
            vec![mk_cand("你好吗", "otoha", 0, 7)],
            1,
            false,
            400,
            false,
            &cfg,
        );
        fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Down, 0, FSM_MOD_CTRL, 0), &cfg);
        fsm.apply_matrix_payload(payload);

        // Pin whole 3-char chunk via HeaderRow0
        fsm.matrix_click_cell(MatrixZone::HeaderRow0, 0, 0, false);
        assert_eq!(fsm.pinned_spans().len(), 1);
        assert_eq!(fsm.pinned_spans()[0].text, "你好吗");

        // Replace middle single char (col 1, "好" -> "号") under LockLeftAuto:
        // must split into left ("你", explicit=true) + middle ("号", explicit=true) + right ("吗", explicit=true)!
        let res = fsm.matrix_click_cell(MatrixZone::CharRows, 1, 0, false);
        assert!(res.consumed && res.need_compose && fsm.want_matrix());
        let pins = fsm.pinned_spans();
        assert_eq!(pins.len(), 3);
        assert_eq!((pins[0].rel_start, pins[0].rel_end, pins[0].text.as_str(), pins[0].explicit_pin), (0, 2, "你", true));
        assert_eq!((pins[1].rel_start, pins[1].rel_end, pins[1].text.as_str(), pins[1].explicit_pin), (2, 5, "号", true));
        assert_eq!((pins[2].rel_start, pins[2].rel_end, pins[2].text.as_str(), pins[2].explicit_pin), (5, 7, "吗", true));
    }

    #[test]
    fn matrix_space_commit_esc_ctrl_up_and_edit_pin_pruning() {
        let mut fsm = SessionFsm::new();
        let cfg = FsmConfig::default();
        setup_composing_matrix(&mut fsm, &cfg);

        // Pin chunk 0 (0..4) and chunk 2 (8..12)
        fsm.matrix_click_cell(MatrixZone::HeaderRow0, 0, 0, false);
        fsm.matrix_click_cell(MatrixZone::HeaderRow0, 3, 0, false);
        assert_eq!(fsm.pinned_spans().len(), 2);

        // Esc collapses without losing raw or pinned_spans
        let esc = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Escape, 0, 0, 0), &cfg);
        assert!(esc.consumed && esc.panel_changed && !esc.aborted && !esc.need_clear_panel);
        assert!(!fsm.is_matrix_active());
        assert_eq!(fsm.raw(), "woquwangming");
        assert_eq!(fsm.pinned_spans().len(), 2);

        // Re-enter matrix, then exit via Ctrl+Up (still retains raw & pins!)
        fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Down, 0, FSM_MOD_CTRL, 0), &cfg);
        assert!(fsm.is_matrix_active());
        let cup = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Up, 0, FSM_MOD_CTRL, 0), &cfg);
        assert!(cup.consumed && !fsm.is_matrix_active());
        assert_eq!(fsm.pinned_spans().len(), 2);

        // Re-enter matrix and press BackSpace at end (byte 11):
        // collapses matrix, prunes ONLY right pin (8..12), keeps left pin (0..4)!
        fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Down, 0, FSM_MOD_CTRL, 0), &cfg);
        let bs = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::BackSpace, 0, 0, 0), &cfg);
        assert!(bs.consumed && bs.need_compose && !fsm.is_matrix_active() && !fsm.want_matrix());
        assert_eq!(fsm.raw(), "woquwangmin");
        assert_eq!(fsm.pinned_spans().len(), 1);
        assert_eq!(fsm.pinned_spans()[0].text, "我去");

        // Re-enter matrix and type alpha / apostrophe / shuangpin semicolon: ignored in matrix mode
        fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Down, 0, FSM_MOD_CTRL, 0), &cfg);
        assert!(fsm.is_matrix_active());
        let g = fsm.on_key(FsmKeyEvent::ascii(b'g', 0), &cfg);
        assert!(g.consumed && !g.need_compose && !g.panel_changed && fsm.is_matrix_active());
        assert_eq!(fsm.raw(), "woquwangmin");
        assert_eq!(fsm.pinned_spans().len(), 1);
        let sp_cfg = FsmConfig {
            scheme_uses_semicolon: true,
            ..cfg
        };
        let semi = fsm.on_key(FsmKeyEvent::ascii(b';', 0), &sp_cfg);
        assert!(semi.consumed && !semi.need_compose && fsm.is_matrix_active());
        let quote = fsm.on_key(FsmKeyEvent::ascii(b'\'', 0), &sp_cfg);
        assert!(quote.consumed && !quote.need_compose && fsm.is_matrix_active());
        assert_eq!(fsm.raw(), "woquwangmin");

        // Space after confirming a cell (focus returns to HeaderRow0) commits updated Row 0 without swapping back
        fsm.apply_matrix_payload(mk_sample_matrix());
        fsm.matrix_click_cell(MatrixZone::WordRows, 0, 0, true); // Row 0 becomes "握拳网名", focus -> HeaderRow0
        assert_eq!(fsm.matrix_state().zone, MatrixZone::HeaderRow0);
        let sp = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Space, 0, 0, 0), &cfg);
        assert!(sp.consumed && sp.commit_kind == FsmCommitKind::Candidate);
        assert_eq!(fsm.last_commit().commit_text, "握拳网名");
        assert!(fsm.last_commit().chunk_grid_used);
        assert!(!fsm.last_commit().auto_punct_commit);
        assert!(!fsm.is_composing());

        // Space while focusing an unselected WordRows candidate selects it then commits full sentence
        setup_composing_matrix(&mut fsm, &cfg);
        // Initial focus is WordRows (col 0, row 0) = "握拳"; move Down to row 1 = "我取"
        fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Down, 0, 0, 0), &cfg);
        assert_eq!(
            (fsm.matrix_state().zone, fsm.matrix_state().col_idx, fsm.matrix_state().row_in_zone),
            (MatrixZone::WordRows, 0, 1)
        );
        let sp_word = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Space, 0, 0, 0), &cfg);
        assert!(sp_word.consumed && sp_word.commit_kind == FsmCommitKind::Candidate);
        assert_eq!(fsm.last_commit().commit_text, "我取网名");
        assert!(fsm.last_commit().chunk_grid_used);

        // Space while focusing an unselected CharRows candidate selects that char then commits full sentence
        setup_composing_matrix(&mut fsm, &cfg);
        // Move Right to col 2 (chunk 1 "网" has no alt_words -> snaps to CharRows col 2 row 0 = "王")
        fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Right, 0, 0, 0), &cfg);
        assert_eq!(
            (fsm.matrix_state().zone, fsm.matrix_state().col_idx, fsm.matrix_state().row_in_zone),
            (MatrixZone::CharRows, 2, 0)
        );
        let sp_char = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Space, 0, 0, 0), &cfg);
        assert!(sp_char.consumed && sp_char.commit_kind == FsmCommitKind::Candidate);
        assert_eq!(fsm.last_commit().commit_text, "我去王名");
        assert!(fsm.last_commit().chunk_grid_used);
    }

    #[test]
    fn auto_punct_hotkey_passthrough_vs_enabled_both_modes() {
        let cfg = FsmConfig::default();

        // 1. Default auto_punct_enabled = false: Ctrl+Enter passes through in BOTH single-line and matrix modes
        let mut fsm = SessionFsm::new();
        type_letters(&mut fsm, "nihao", &cfg);
        fsm.apply_compose_response(
            Some("ni'hao".into()),
            None,
            vec![mk_cand("你好", "otoha", 0, 5)],
            1,
            false,
            400,
            false,
            &cfg,
        );
        let pass_single = fsm.on_key(
            FsmKeyEvent::new(FsmKeyCode::Return, 0, FSM_MOD_CTRL, 0),
            &cfg,
        );
        assert!(!pass_single.consumed);

        fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Down, 0, FSM_MOD_CTRL, 0), &cfg);
        assert!(fsm.is_matrix_active());
        let pass_matrix = fsm.on_key(
            FsmKeyEvent::new(FsmKeyCode::Return, 0, FSM_MOD_CTRL, 0),
            &cfg,
        );
        assert!(!pass_matrix.consumed && fsm.is_matrix_active());

        // 2. Enabled with punctuated_text present -> commits punctuated_text and sets auto_punct_commit = true
        fsm.set_matrix_config(MatrixConfig {
            auto_punct_enabled: true,
            ..MatrixConfig::default()
        });
        assert!(fsm.set_candidate_punctuated_text(0, "你好。".into()));
        let ap_m = fsm.on_key(
            FsmKeyEvent::new(FsmKeyCode::Return, 0, FSM_MOD_CTRL, 0),
            &cfg,
        );
        assert!(ap_m.consumed && ap_m.commit_kind == FsmCommitKind::Candidate);
        assert_eq!(fsm.last_commit().commit_text, "你好。");
        assert!(fsm.last_commit().auto_punct_commit);
        assert!(fsm.last_commit().chunk_grid_used);

        // 3. Enabled without punctuated_text in single-line mode -> falls back to raw candidate with auto_punct_commit = false
        type_letters(&mut fsm, "nihao", &cfg);
        fsm.apply_compose_response(
            Some("ni'hao".into()),
            None,
            vec![mk_cand("你好", "otoha", 0, 5)],
            1,
            false,
            400,
            false,
            &cfg,
        );
        let ap_fb = fsm.on_key(
            FsmKeyEvent::new(FsmKeyCode::Return, 0, FSM_MOD_CTRL, 0),
            &cfg,
        );
        assert!(ap_fb.consumed && ap_fb.commit_kind == FsmCommitKind::Candidate);
        assert_eq!(fsm.last_commit().commit_text, "你好");
        assert!(!fsm.last_commit().auto_punct_commit);
        assert!(!fsm.last_commit().chunk_grid_used);

        // 4. Shift+Space trigger variant
        fsm.set_matrix_config(MatrixConfig {
            auto_punct_enabled: true,
            auto_punct_commit_key: crate::matrix_state::AutoPunctCommitKey::ShiftSpace,
            ..MatrixConfig::default()
        });
        type_letters(&mut fsm, "nihao", &cfg);
        fsm.apply_compose_response(
            Some("ni'hao".into()),
            None,
            vec![mk_cand("你好", "otoha", 0, 5)],
            1,
            false,
            400,
            false,
            &cfg,
        );
        assert!(fsm.set_candidate_punctuated_text(0, "你好！".into()));
        let ap_ss = fsm.on_key(
            FsmKeyEvent::new(FsmKeyCode::Space, 0, FSM_MOD_SHIFT, 0),
            &cfg,
        );
        assert!(ap_ss.consumed && fsm.last_commit().commit_text == "你好！");
        assert!(fsm.last_commit().auto_punct_commit);
    }

    #[test]
    fn matrix_split_pin_across_apostrophe_syllables() {
        // #338-2: raw = "xi'an" (col0: 0..2 西, apostrophe at byte 2, col1: 3..5 安)
        use crate::matrix_state::{MatrixCharColumn, MatrixWordChunk};
        let mk_xian = || ComposeMatrixPayload {
            word_row_count: 1,
            word_chunks: vec![MatrixWordChunk {
                col_start: 0,
                col_end: 2,
                rel_start: 0,
                rel_end: 5,
                current_text: "西安".into(),
                min_margin: 0.4,
                pinned: false,
                explicit_pin: false,
                alt_words: vec!["先".into()],
            }],
            char_columns: vec![
                MatrixCharColumn {
                    col_idx: 0,
                    rel_start: 0,
                    rel_end: 2,
                    current_char: "西".into(),
                    margin: 0.4,
                    pinned: false,
                    alt_chars: vec!["夕".into()],
                },
                MatrixCharColumn {
                    col_idx: 1,
                    rel_start: 3,
                    rel_end: 5,
                    current_char: "安".into(),
                    margin: 0.5,
                    pinned: false,
                    alt_chars: vec!["按".into()],
                },
            ],
            initial_focus: (2, 0, 0),
        };
        let cfg = FsmConfig::default();

        // Split at col0 (0..2): right remainder must survive as (3..5, "安", explicit=true)
        let mut fsm1 = SessionFsm::new();
        type_letters(&mut fsm1, "xi'an", &cfg);
        fsm1.apply_compose_response(
            Some("xi'an".into()),
            Some(3),
            vec![mk_cand("西安", "otoha", 0, 5)],
            1,
            false,
            400,
            false,
            &cfg,
        );
        fsm1.on_key(FsmKeyEvent::new(FsmKeyCode::Down, 0, FSM_MOD_CTRL, 0), &cfg);
        fsm1.apply_matrix_payload(mk_xian());
        fsm1.matrix_click_cell(MatrixZone::HeaderRow0, 0, 0, false);
        assert_eq!(fsm1.pinned_spans().len(), 1);
        let res1 = fsm1.matrix_click_cell(MatrixZone::CharRows, 0, 0, false);
        assert!(res1.consumed && res1.need_compose);
        let pins1 = fsm1.pinned_spans();
        assert_eq!(pins1.len(), 2);
        assert_eq!((pins1[0].rel_start, pins1[0].rel_end, pins1[0].text.as_str(), pins1[0].explicit_pin), (0, 2, "夕", true));
        assert_eq!((pins1[1].rel_start, pins1[1].rel_end, pins1[1].text.as_str(), pins1[1].explicit_pin), (3, 5, "安", true));

        // Split at col1 (3..5): left remainder must survive as (0..2, "西", explicit=true)
        let mut fsm2 = SessionFsm::new();
        type_letters(&mut fsm2, "xi'an", &cfg);
        fsm2.apply_compose_response(
            Some("xi'an".into()),
            Some(3),
            vec![mk_cand("西安", "otoha", 0, 5)],
            1,
            false,
            400,
            false,
            &cfg,
        );
        fsm2.on_key(FsmKeyEvent::new(FsmKeyCode::Down, 0, FSM_MOD_CTRL, 0), &cfg);
        fsm2.apply_matrix_payload(mk_xian());
        fsm2.matrix_click_cell(MatrixZone::HeaderRow0, 0, 0, false);
        let res2 = fsm2.matrix_click_cell(MatrixZone::CharRows, 1, 0, true);
        assert!(res2.consumed && !res2.need_compose);
        let pins2 = fsm2.pinned_spans();
        assert_eq!(pins2.len(), 2);
        assert_eq!((pins2[0].rel_start, pins2[0].rel_end, pins2[0].text.as_str(), pins2[0].explicit_pin), (0, 2, "西", true));
        assert_eq!((pins2[1].rel_start, pins2[1].rel_end, pins2[1].text.as_str(), pins2[1].explicit_pin), (3, 5, "按", true));
    }

    #[test]
    fn matrix_partial_select_candidate_collapses_and_rebases_pins() {
        // #338-3: partial confirm shifts seg_start by delta=4; earlier/overlapping pins drop, later pin shifts by -4.
        let mut fsm = SessionFsm::new();
        let cfg = FsmConfig::default();
        setup_composing_matrix(&mut fsm, &cfg);
        // Pin chunk 0 (0..4 "我去") and chunk 2 (8..12 "名")
        fsm.matrix_click_cell(MatrixZone::HeaderRow0, 0, 0, false);
        fsm.matrix_click_cell(MatrixZone::HeaderRow0, 3, 0, false);
        assert_eq!(fsm.pinned_spans().len(), 2);

        // Add a partial prefix candidate (0..4) and select it while matrix is active
        fsm.apply_compose_response(
            Some("wo'qu'wang'ming".into()),
            Some(8),
            vec![mk_cand("我去网名", "otoha", 0, 12), mk_cand("我去", "otoha", 0, 4)],
            1,
            false,
            400,
            false,
            &cfg,
        );
        fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Down, 0, FSM_MOD_CTRL, 0), &cfg);
        fsm.apply_matrix_payload(mk_sample_matrix());
        assert!(fsm.is_matrix_active());

        let out = fsm.select_candidate(1, "", false);
        assert!(out.consumed && out.need_compose);
        assert!(!fsm.is_matrix_active());
        assert!(!fsm.want_matrix());
        assert!(fsm.matrix_state().stale);
        let pins = fsm.pinned_spans();
        assert_eq!(pins.len(), 1);
        assert_eq!((pins[0].rel_start, pins[0].rel_end, pins[0].text.as_str()), (4, 8, "名"));
    }

    #[test]
    fn matrix_auto_punct_does_not_commit_stale_after_row0_edit() {
        // #338-4: editing Row 0 via Enter or Shift+Enter clears candidates[0].punctuated_text
        // and prevents Ctrl+Enter from committing stale pre-edit text.
        let cfg = FsmConfig::default();

        // Case A: Shift+Enter static edit
        let mut fsm1 = SessionFsm::new();
        fsm1.set_matrix_config(MatrixConfig {
            auto_punct_enabled: true,
            ..MatrixConfig::default()
        });
        setup_composing_matrix(&mut fsm1, &cfg);
        assert!(fsm1.set_candidate_punctuated_text(0, "我去网名。".into()));
        let edit_s = fsm1.on_key(FsmKeyEvent::new(FsmKeyCode::Return, 0, FSM_MOD_SHIFT, 0), &cfg);
        assert!(edit_s.consumed && !edit_s.need_compose);
        assert!(fsm1.candidates()[0].punctuated_text.is_empty());
        let ap1 = fsm1.on_key(FsmKeyEvent::new(FsmKeyCode::Return, 0, FSM_MOD_CTRL, 0), &cfg);
        assert!(ap1.consumed && ap1.commit_kind == FsmCommitKind::Candidate);
        assert_eq!(fsm1.last_commit().commit_text, "握拳网名");
        assert!(!fsm1.last_commit().auto_punct_commit);

        // Case B: LockLeftAuto Enter edit before backend replies
        let mut fsm2 = SessionFsm::new();
        fsm2.set_matrix_config(MatrixConfig {
            auto_punct_enabled: true,
            ..MatrixConfig::default()
        });
        setup_composing_matrix(&mut fsm2, &cfg);
        assert!(fsm2.set_candidate_punctuated_text(0, "我去网名。".into()));
        let edit_a = fsm2.on_key(FsmKeyEvent::new(FsmKeyCode::Return, 0, 0, 0), &cfg);
        assert!(edit_a.consumed && edit_a.need_compose);
        assert!(fsm2.candidates()[0].punctuated_text.is_empty());
        // Even if someone re-injects stale punctuated_text matching old Row 0, mismatch refuses it.
        assert!(fsm2.set_candidate_punctuated_text(0, "我去网名。".into()));
        let ap2 = fsm2.on_key(FsmKeyEvent::new(FsmKeyCode::Return, 0, FSM_MOD_CTRL, 0), &cfg);
        assert!(ap2.consumed && ap2.commit_kind == FsmCommitKind::Candidate);
        assert_eq!(fsm2.last_commit().commit_text, "握拳网名");
        assert!(!fsm2.last_commit().auto_punct_commit);
    }

    #[test]
    fn matrix_collapses_on_readonly_notice() {
        // #336-1: offline/no-model notice must collapse active matrix so notice is never masked.
        let mut fsm = SessionFsm::new();
        let cfg = FsmConfig::default();
        setup_composing_matrix(&mut fsm, &cfg);
        assert!(fsm.is_matrix_active());

        fsm.apply_readonly_notice("模型未就绪".into(), "offline".into());
        assert!(!fsm.is_matrix_active());
        assert!(!fsm.want_matrix());
        assert!(fsm.readonly_notice());
    }

    #[test]
    fn matrix_trigger_guards_empty_candidates_and_vertical_down() {
        // #338-7: (a) before first compose response (candidates empty), Ctrl+Down must not enter matrix.
        let cfg = FsmConfig::default();
        let mut fsm = SessionFsm::new();
        type_letters(&mut fsm, "nihao", &cfg);
        assert!(fsm.candidates().is_empty());
        let pre = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Down, 0, FSM_MOD_CTRL, 0), &cfg);
        assert!(pre.consumed && !pre.need_compose && !fsm.is_matrix_active() && !fsm.want_matrix());

        // (b) When trigger is Down and candidate list is vertical (horizontal_nav == false),
        // Down navigates candidates instead of opening matrix.
        let vcfg = FsmConfig {
            horizontal_nav: false,
            ..FsmConfig::default()
        };
        let mut fsm2 = SessionFsm::new();
        fsm2.set_matrix_config(MatrixConfig {
            chunk_grid_trigger_key: MatrixTriggerKey::Down,
            ..MatrixConfig::default()
        });
        type_letters(&mut fsm2, "nihao", &vcfg);
        fsm2.apply_compose_response(
            Some("ni'hao".into()),
            None,
            vec![mk_cand("你好", "otoha", 0, 5), mk_cand("拟好", "otoha", 0, 5)],
            1,
            false,
            400,
            false,
            &vcfg,
        );
        let nav = fsm2.on_key(FsmKeyEvent::new(FsmKeyCode::Down, 0, 0, 0), &vcfg);
        assert!(nav.consumed && nav.panel_changed && !nav.need_compose);
        assert!(!fsm2.is_matrix_active());
        assert_eq!(fsm2.selected_idx(), 1);
    }

    #[test]
    fn matrix_esc_after_static_edit_syncs_candidate_and_requests_compose() {
        // #338-10: Shift+Enter static edit -> Esc/Ctrl+Up syncs candidates[0].text and sets need_compose = true.
        let cfg = FsmConfig::default();
        let mut fsm = SessionFsm::new();
        setup_composing_matrix(&mut fsm, &cfg);
        assert_eq!(fsm.candidates()[0].text, "我去网名");

        let edit = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Return, 0, FSM_MOD_SHIFT, 0), &cfg);
        assert!(edit.consumed && !edit.need_compose);
        assert!(fsm.matrix_state().dirty_static_edit);

        let esc = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Escape, 0, 0, 0), &cfg);
        assert!(esc.consumed && esc.panel_changed && esc.need_compose);
        assert!(!fsm.is_matrix_active());
        assert!(!fsm.matrix_state().dirty_static_edit);
        assert_eq!(fsm.candidates()[0].text, "握拳网名");

        // Subsequent Space in single-line mode commits the edited text (even before backend replies).
        let sp = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Space, 0, 0, 0), &cfg);
        assert!(sp.consumed && sp.commit_kind == FsmCommitKind::Candidate);
        assert_eq!(fsm.last_commit().commit_text, "握拳网名");
    }

    #[test]
    fn matrix_sync_pin_flags_matches_col_idx_not_slice_index() {
        // #338-12: sparse char_columns whose col_idx does not equal vector index must not panic.
        use crate::matrix_state::{MatrixCharColumn, MatrixWordChunk};
        let cfg = FsmConfig::default();
        let mut fsm = SessionFsm::new();
        type_letters(&mut fsm, "woqu", &cfg);
        fsm.apply_compose_response(
            Some("wo'qu".into()),
            None,
            vec![mk_cand("我去", "otoha", 0, 4)],
            1,
            false,
            400,
            false,
            &cfg,
        );
        fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Down, 0, FSM_MOD_CTRL, 0), &cfg);
        fsm.apply_matrix_payload(ComposeMatrixPayload {
            word_row_count: 1,
            word_chunks: vec![MatrixWordChunk {
                col_start: 2,
                col_end: 4,
                rel_start: 0,
                rel_end: 4,
                current_text: "我去".into(),
                min_margin: 0.3,
                pinned: false,
                explicit_pin: false,
                alt_words: vec!["握拳".into()],
            }],
            char_columns: vec![
                MatrixCharColumn {
                    col_idx: 2,
                    rel_start: 0,
                    rel_end: 2,
                    current_char: "我".into(),
                    margin: 0.3,
                    pinned: false,
                    alt_chars: vec!["握".into()],
                },
                MatrixCharColumn {
                    col_idx: 3,
                    rel_start: 2,
                    rel_end: 4,
                    current_char: "去".into(),
                    margin: 0.7,
                    pinned: false,
                    alt_chars: vec!["取".into()],
                },
            ],
            initial_focus: (2, 0, 0),
        });
        // Confirming single chars covers chunk (col_start=2, col_end=4) via col_idx matching without panicking.
        let r1 = fsm.matrix_click_cell(MatrixZone::CharRows, 0, 0, true);
        let r2 = fsm.matrix_click_cell(MatrixZone::CharRows, 1, 0, true);
        assert!(r1.consumed && r2.consumed);
        let chunk = &fsm.matrix_state().matrix.as_ref().unwrap().word_chunks[0];
        assert!(chunk.pinned);
    }

    #[test]
    fn adaptive_candidate_count_compresses_page_size_by_first_sentence_length() {
        let mut fsm = SessionFsm::new();
        fsm.set_adaptive_candidate_count(true);
        let cfg = FsmConfig {
            page_size: 7,
            ..FsmConfig::default()
        };
        type_letters(&mut fsm, "jintiantianqizhenbucuo", &cfg);

        let make_cands = |head: &str| {
            let mut v = vec![mk_cand(head, "otoha", 0, head.len())];
            for w in ["今天", "今", "进", "近", "金", "紧", "尽", "斤"] {
                v.push(mk_cand(w, "otoha_lex", 0, 2));
            }
            v
        };

        // 3 字以内保持满配 7
        fsm.apply_compose_response(None, None, make_cands("输入法"), 2, false, 400, false, &cfg);
        assert_eq!(fsm.page_size(), 7);

        // 4..=5 字压缩至 5
        fsm.apply_compose_response(None, None, make_cands("今天天气"), 2, false, 400, false, &cfg);
        assert_eq!(fsm.page_size(), 5);

        // 6..=8 字压缩至 4
        fsm.apply_compose_response(None, None, make_cands("今天天气真不错"), 2, false, 400, false, &cfg);
        assert_eq!(fsm.page_size(), 4);

        // 9..=12 字压缩至 3，数字键 4 应被忽略不误选第 4 条隐藏候选
        fsm.apply_compose_response(
            None,
            None,
            make_cands("今天天气真不错我们出去玩"),
            2,
            false,
            400,
            false,
            &cfg,
        );
        assert_eq!(fsm.page_size(), 3);
        let d4 = fsm.on_key(FsmKeyEvent::ascii(b'4', 0), &cfg);
        assert!(d4.consumed && d4.commit_kind == FsmCommitKind::None);
        assert_eq!(fsm.page_size(), 3);

        // 13 字及以上压缩至 2
        fsm.apply_compose_response(
            None,
            None,
            make_cands("今天天气真不错我们下午一起去散步"),
            2,
            false,
            400,
            false,
            &cfg,
        );
        assert_eq!(fsm.page_size(), 2);

        // 关闭开关后恢复满配 7
        fsm.set_adaptive_candidate_count(false);
        fsm.apply_compose_response(
            None,
            None,
            make_cands("今天天气真不错我们下午一起去散步"),
            2,
            false,
            400,
            false,
            &cfg,
        );
        assert_eq!(fsm.page_size(), 7);
    }

    #[test]
    fn tab_deep_search_requests_expand_beam_once_even_for_single_sentence() {
        let mut fsm = SessionFsm::new();
        fsm.set_tab_deep_search_enabled(true);
        let cfg = FsmConfig::default();
        type_letters(&mut fsm, "nihao", &cfg);

        // 常规窄搜仅产出 1 条整句
        fsm.apply_compose_response(
            Some("ni'hao".into()),
            None,
            vec![mk_cand("你好", "otoha", 0, 5)],
            1,
            false,
            400,
            false,
            &cfg,
        );
        assert!(!fsm.want_expand_beam());

        // 首次按 Tab 触发一次宽束深搜扩展
        let t1 = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Tab, 0, 0, 0), &cfg);
        assert!(t1.consumed && t1.need_compose && t1.is_cycle_or_hint);
        assert_eq!(fsm.cycle_index(), 1);
        let (ci1, _) = fsm.prepare_compose_request(true, &cfg);
        assert_eq!(ci1, 1);
        assert!(fsm.want_expand_beam());

        // 后端深搜扩展出 5 条整句
        fsm.apply_compose_response(
            Some("ni'hao".into()),
            None,
            vec![mk_cand("拟好", "otoha_alt", 0, 5)],
            5,
            false,
            400,
            true,
            &cfg,
        );
        assert!(!fsm.want_expand_beam());
        assert_eq!(fsm.sentence_count(), 5);
        assert_eq!(fsm.cycle_index(), 1);

        // 后续再按 Tab 走会话缓存原地轮换，不再请求 expand_beam
        let t2 = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Tab, 0, 0, 0), &cfg);
        assert!(t2.consumed && t2.need_compose && t2.is_cycle_or_hint);
        assert_eq!(fsm.cycle_index(), 2);
        let (ci2, _) = fsm.prepare_compose_request(true, &cfg);
        assert_eq!(ci2, 2);
        assert!(!fsm.want_expand_beam());

        // 续敲字母重置深搜标记
        let _ = fsm.on_key(FsmKeyEvent::ascii(b'a', 0), &cfg);
        let (ci3, _) = fsm.prepare_compose_request(false, &cfg);
        assert_eq!(ci3, 0);
        assert!(!fsm.want_expand_beam());

        // 深搜后仍只有 1 条整句时，不再重复发起 IPC
        fsm.apply_compose_response(
            Some("ni'hao'a".into()),
            None,
            vec![mk_cand("你好啊", "otoha", 0, 6)],
            1,
            false,
            400,
            false,
            &cfg,
        );
        let t3 = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Tab, 0, 0, 0), &cfg);
        assert!(t3.consumed && t3.need_compose && fsm.want_expand_beam());
        fsm.apply_compose_response(
            Some("ni'hao'a".into()),
            None,
            vec![mk_cand("你好啊", "otoha", 0, 6)],
            1,
            false,
            400,
            true,
            &cfg,
        );
        assert_eq!(fsm.cycle_index(), 0);
        assert!(!fsm.want_expand_beam());
        let t4 = fsm.on_key(FsmKeyEvent::new(FsmKeyCode::Tab, 0, 0, 0), &cfg);
        assert!(t4.consumed && !t4.need_compose);
    }
}
