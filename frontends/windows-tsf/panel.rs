//! 在离线引擎独立线程复用 Linux 候选窗渲染器。宿主 DLL 不建窗、不绘制。
use anyhow::Result;
use otoha_session::session_fsm::SessionFsm;
use otoha_ui_renderer::{
    OtohaUiRenderer,
    layout::{CandidateInput, PanelSnapshot, RenderConfig},
    matrix_layout::{MatrixCharColInput, MatrixChunkInput, MatrixHit, MatrixSnapshot, MatrixZone},
    motion::ExitReason,
    tokens::ThemeMode,
};
use std::{
    mem::{size_of, zeroed},
    ptr::{null, null_mut},
    sync::{Arc, Mutex, mpsc},
    time::Instant,
};
use windows_sys::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        Storage::FileSystem::WriteFile,
        System::{LibraryLoader::GetModuleHandleW, Threading::GetCurrentThreadId},
        UI::{
            Controls::WM_MOUSELEAVE, HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*,
        },
    },
    core::w,
};

const REFRESH: u32 = WM_APP + 1;
fn renderer() -> OtohaUiRenderer {
    let Some(root) = std::env::var_os("SystemRoot") else {
        return OtohaUiRenderer::new();
    };
    let fonts = std::path::PathBuf::from(root).join("Fonts");
    OtohaUiRenderer::with_font_files(
        [
            "NotoSansSC-VF.ttf",
            "msyh.ttc",
            "segoeui.ttf",
            "seguisb.ttf",
            "seguiemj.ttf",
            "seguisym.ttf",
            "CascadiaMono.ttf",
        ]
        .into_iter()
        .map(|file| fonts.join(file)),
    )
}
struct Update {
    style: Style,
    snap: PanelSnapshot,
    grid: Option<MatrixSnapshot>,
    caret: [i32; 4],
    frame: u32,
    exit: ExitReason,
    reset: bool,
}
type Pending = Arc<Mutex<Option<Update>>>;
const ANIMATION: usize = 1;
const WAKE: u32 = WM_APP + 0x341;

// 单个引擎仅有一个输入会话。管道校验当前帧后才处理该格的坐标。
static CLICK: Mutex<MatrixHit> = Mutex::new(MatrixHit::None);
pub fn apply_click(
    s: &mut SessionFsm,
    cfg: &super::FsmConfig,
) -> otoha_session::session_fsm::FsmOutcome {
    use otoha_session::matrix_state::MatrixZone as Zone;
    match std::mem::take(&mut *CLICK.lock().unwrap()) {
        MatrixHit::HeaderRow0 { col_idx, .. } => {
            s.matrix_click_cell(Zone::HeaderRow0, col_idx, 0, false)
        }
        MatrixHit::WordCell {
            col_idx,
            row_in_zone,
            ..
        } => s.matrix_click_cell(Zone::WordRows, col_idx, row_in_zone, false),
        MatrixHit::CharCell {
            col_idx,
            row_in_zone,
        } => s.matrix_click_cell(Zone::CharRows, col_idx, row_in_zone, false),
        MatrixHit::ViewportPrev => s.on_key(super::key(1).unwrap(), cfg),
        MatrixHit::ViewportNext => s.on_key(super::key(2).unwrap(), cfg),
        hit => {
            match hit {
                MatrixHit::ColScrollUp { col_idx } => {
                    s.matrix_scroll_col(col_idx, -1);
                }
                MatrixHit::ColScrollDown { col_idx } => {
                    s.matrix_scroll_col(col_idx, 1);
                }
                _ => {}
            }
            otoha_session::session_fsm::FsmOutcome {
                consumed: true,
                ..Default::default()
            }
        }
    }
}
fn matrix_snapshot(s: &SessionFsm, snap: &PanelSnapshot) -> Option<MatrixSnapshot> {
    if !s.is_matrix_active() {
        return None;
    }
    let state = s.matrix_state();
    let m = state.matrix.as_ref()?;
    Some(MatrixSnapshot {
        preedit: snap.preedit.clone(),
        preedit_cursor: snap.preedit_cursor,
        chunks: m
            .word_chunks
            .iter()
            .map(|w| MatrixChunkInput {
                col_start: w.col_start,
                col_end: w.col_end,
                current_text: w.current_text.clone(),
                min_margin: w.min_margin,
                pinned: w.pinned,
                explicit_pin: w.explicit_pin,
                alt_words: w.alt_words.clone(),
            })
            .collect(),
        char_cols: m
            .char_columns
            .iter()
            .map(|c| MatrixCharColInput {
                col_idx: c.col_idx,
                current_char: c.current_char.clone(),
                margin: c.margin,
                pinned: c.pinned,
                scroll_offset: state.char_col_scroll.get(c.col_idx).copied().unwrap_or(0),
                alt_chars: c.alt_chars.clone(),
            })
            .collect(),
        word_row_count: m.word_row_count,
        visible_char_rows: otoha_session::matrix_state::VISIBLE_CHAR_ROWS,
        focus_zone: match state.zone as u8 {
            1 => MatrixZone::WordRows,
            2 => MatrixZone::CharRows,
            _ => MatrixZone::HeaderRow0,
        },
        focus_col_idx: state.col_idx,
        focus_row_in_zone: state.row_in_zone,
        low_margin_threshold: 0.35,
        visible: true,
        ..Default::default()
    })
}

unsafe extern "system" fn panel_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        WM_CLOSE => 0,
        _ => unsafe { DefWindowProcW(hwnd, msg, w, l) },
    }
}

#[derive(Default)]
struct Pointer {
    matrix: bool,
    matrix_pressed: MatrixHit,
    frame: u32,
    scale: f32,
    prev: bool,
    next: bool,
    pressed: Option<u8>,
}
impl Pointer {
    fn action(&self, hit: i32) -> Option<u8> {
        match hit {
            -2 if self.prev => Some(5),
            -3 if self.next => Some(6),
            0..=8 => Some(b'1' + hit as u8),
            _ => None,
        }
    }
    fn button(&mut self, down: bool, hit: i32) -> Option<u8> {
        let action = self.action(hit);
        if down {
            self.pressed = action;
            return None;
        }
        self.pressed.take().filter(|a| Some(*a) == action)
    }
}

// 点击只回传显示帧号和页内操作。旧宿主没有传入通知窗口时仍保持穿透。
struct Listener {
    hwnd: usize,
    pipe: usize,
}
impl Listener {
    fn from_args() -> Option<Self> {
        let mut args = std::env::args().skip(2);
        Some(Self {
            hwnd: args.next()?.parse().ok()?,
            pipe: args.next()?.parse().ok()?,
        })
    }
    fn send(&self, frame: u32, code: u8) {
        let mut event = [0; 5];
        event[..4].copy_from_slice(&frame.to_le_bytes());
        event[4] = code;
        let mut n = 0;
        unsafe {
            if WriteFile(self.pipe as HANDLE, event.as_ptr(), 5, &mut n, null_mut()) != 0 && n == 5
            {
                PostMessageW(self.hwnd as HWND, WAKE, 0, 0);
            }
        }
    }
}

fn snapshot(s: &SessionFsm) -> PanelSnapshot {
    if !s.is_composing() {
        return PanelSnapshot::default();
    }
    let start = s.current_page() * s.page_size();
    let candidates = s
        .candidates()
        .iter()
        .skip(start)
        .take(s.page_size())
        .enumerate()
        .map(|(i, c)| CandidateInput {
            label: (i + 1).to_string(),
            text: c.text.clone(),
            comment: if c.is_learned() && c.comment.is_empty() {
                "习".to_owned()
            } else {
                c.comment.clone()
            },
            underline_start: 0,
            underline_end: c.underline_bytes,
            ghost_punct: None,
        })
        .collect();
    let (preedit, cursor) = super::preedit(s);
    PanelSnapshot {
        preedit,
        preedit_cursor: Some(cursor),
        cursor_index: Some(s.page_offset()),
        page_index: Some(s.current_page() as i32),
        has_prev_page: start > 0,
        has_next_page: start + s.page_size() < s.candidates().len(),
        candidates,
        visible: true,
        ..Default::default()
    }
}

// 单条候选也可能比屏幕宽。只折叠显示文字，保留与首选不同的部分和末尾，
// 状态机中的上屏内容、光标与候选索引保持原样。
fn fit(snap: &mut PanelSnapshot, width: f32, font: f32) {
    let limit = ((width - 120.) / (font * 1.1)).floor().max(4.) as usize;
    let Some(first) = snap.candidates.first().map(|c| c.text.clone()) else {
        return;
    };
    for c in &mut snap.candidates {
        let count = c.text.chars().count();
        if count + c.comment.chars().count() + 2 > limit {
            c.comment.clear();
        }
        if count <= limit {
            continue;
        }
        let common = c
            .text
            .chars()
            .zip(first.chars())
            .take_while(|(a, b)| a == b)
            .count();
        let keep = limit - 2;
        let start = common.saturating_sub(keep / 3).min(count - keep);
        let mut shown = String::new();
        if start > 0 {
            shown.push('…');
        }
        shown.extend(c.text.chars().skip(start).take(keep));
        if start + keep < count {
            shown.push('…');
        }
        c.text = shown;
        c.underline_end = 0;
    }
}

#[derive(Clone, Copy)]
struct Style {
    zoom: f32,
    font: f32,
    max_width: f32,
    theme: ThemeMode,
    reduced_motion: bool,
}
impl From<&super::Preferences> for Style {
    fn from(prefs: &super::Preferences) -> Self {
        let zoom = if prefs.scale == 0 {
            1.
        } else {
            prefs.scale.clamp(75, 150) as f32 / 100.
        };
        let font = if prefs.font_size == 0. {
            17.5
        } else {
            prefs.font_size.clamp(11., 28.)
        };
        let max_width = if prefs.width == 0 {
            800.
        } else {
            prefs.width.clamp(360, 1280) as f32
        };
        let theme = match prefs.theme.as_str() {
            "dark" => ThemeMode::Dark,
            "sakura_dark" => ThemeMode::SakuraDark,
            "sakura_light" => ThemeMode::SakuraLight,
            _ => ThemeMode::Light,
        };
        Self {
            zoom,
            font,
            max_width,
            theme,
            reduced_motion: prefs.reduced_motion,
        }
    }
}

// 只有一个待绘制快照。消息不带文本和指针，慢帧不会让推理线程等待。
pub fn start() -> Result<impl FnMut(&SessionFsm, [i32; 4], bool, &super::Preferences, bool)> {
    let listener = Listener::from_args();
    let pending: Pending = Arc::default();
    let next = pending.clone();
    let (tx, rx) = mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("otoha-panel".into())
        .spawn(move || {
            // 窗口和 GDI 对象仅在本线程使用，主线程关闭管道时整个引擎退出。
            unsafe {
                SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
                let class = WNDCLASSW {
                    hInstance: GetModuleHandleW(null()),
                    lpfnWndProc: Some(panel_proc),
                    lpszClassName: w!("Otoha.TSF.Candidates"),
                    ..zeroed()
                };
                if RegisterClassW(&class) == 0 {
                    return;
                }
                let hwnd = CreateWindowExW(
                    WS_EX_LAYERED
                        | WS_EX_TOOLWINDOW
                        | WS_EX_NOACTIVATE
                        | WS_EX_TOPMOST
                        | if listener.is_none() {
                            WS_EX_TRANSPARENT
                        } else {
                            0
                        },
                    class.lpszClassName,
                    null(),
                    WS_POPUP,
                    0,
                    0,
                    0,
                    0,
                    null_mut(),
                    null_mut(),
                    class.hInstance,
                    null(),
                );
                if hwnd.is_null() {
                    return;
                }
                if tx.send(GetCurrentThreadId()).is_err() {
                    DestroyWindow(hwnd);
                    return;
                }
                let mut ui = renderer();
                ui.set_wrap_candidates(true);
                let mut surface = Surface::default();
                let mut pointer = Pointer::default();
                let mut placement = None;
                let mut ticking = false;
                let since = Instant::now();
                let mut msg: MSG = zeroed();
                while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                    if msg.hwnd == hwnd
                        && matches!(
                            msg.message,
                            WM_MOUSEMOVE | WM_MOUSELEAVE | WM_LBUTTONDOWN | WM_LBUTTONUP
                        )
                    {
                        let Some(host) = &listener else { continue };
                        if pointer.scale == 0. || next.lock().unwrap().is_some() {
                            continue;
                        }
                        let mut cell = MatrixHit::None;
                        let hit = if msg.message == WM_MOUSELEAVE {
                            pointer.pressed = None;
                            pointer.matrix_pressed = MatrixHit::None;
                            -1
                        } else {
                            let x = msg.lParam as i16 as f32 / pointer.scale;
                            let y = (msg.lParam >> 16) as i16 as f32 / pointer.scale;
                            cell = ui.matrix_hit_test(x, y);
                            ui.hit_test(x, y)
                        };
                        if matches!(msg.message, WM_LBUTTONDOWN | WM_LBUTTONUP) {
                            if pointer.matrix {
                                if msg.message == WM_LBUTTONDOWN {
                                    pointer.matrix_pressed = cell;
                                } else if std::mem::take(&mut pointer.matrix_pressed) == cell
                                    && cell != MatrixHit::None
                                {
                                    *CLICK.lock().unwrap() = cell;
                                    host.send(pointer.frame, 0x90);
                                }
                            } else if let Some(code) =
                                pointer.button(msg.message == WM_LBUTTONDOWN, hit)
                            {
                                host.send(pointer.frame, code);
                            }
                            continue;
                        }
                        if msg.message == WM_MOUSEMOVE {
                            TrackMouseEvent(&mut TRACKMOUSEEVENT {
                                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                                dwFlags: TME_LEAVE,
                                hwndTrack: hwnd,
                                dwHoverTime: 0,
                            });
                            SetCursor(LoadCursorW(
                                null_mut(),
                                if pointer.action(hit).is_some() || cell != MatrixHit::None {
                                    IDC_HAND
                                } else {
                                    IDC_ARROW
                                },
                            ));
                        }
                        let time = since.elapsed().as_millis() as u64;
                        let changed = if pointer.matrix {
                            ui.matrix_set_hover_at(cell, time)
                        } else {
                            ui.set_hover_at(hit, time)
                        };
                        if !changed {
                            continue;
                        }
                    } else if msg.message == REFRESH && msg.hwnd.is_null() {
                        let Some(Update {
                            style:
                                Style {
                                    zoom,
                                    font,
                                    max_width,
                                    theme,
                                    reduced_motion,
                                },
                            mut snap,
                            grid,
                            caret: [left, top, right, bottom],
                            frame,
                            exit,
                            reset,
                        }) = next.lock().unwrap().take()
                        else {
                            continue;
                        };
                        pointer = Pointer::default();
                        let time = since.elapsed().as_millis() as u64;
                        if reset {
                            // 焦点或隐私边界即使与新按键合并，也不沿用上个输入框的画面。
                            ui.reset_immediate();
                            ShowWindow(hwnd, SW_HIDE);
                            placement = None;
                            surface = Surface::default();
                            if ticking {
                                KillTimer(hwnd, ANIMATION);
                                ticking = false;
                            }
                        }
                        if !snap.visible {
                            if placement.is_none() {
                                continue;
                            }
                            ui.set_next_exit_reason(exit);
                            ui.update_snapshot(snap, time);
                        } else {
                            let caret = RECT {
                                left,
                                top,
                                right,
                                bottom,
                            };
                            let mon = MonitorFromRect(&caret, MONITOR_DEFAULTTONEAREST);
                            let mut info: MONITORINFO = zeroed();
                            info.cbSize = size_of::<MONITORINFO>() as u32;
                            if GetMonitorInfoW(mon, &mut info) == 0 {
                                continue;
                            }
                            let wa = info.rcWork;
                            let (mut dpi, mut dy) = (96, 96);
                            GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dpi, &mut dy);
                            let scale = (dpi as f32 / 96. * zoom).clamp(0.75, 4.);
                            let width_cap =
                                ((wa.right - wa.left) as f32 / scale - 48.).clamp(200., max_width);
                            fit(&mut snap, width_cap, font);
                            ui.set_config(RenderConfig {
                                theme,
                                reduced_motion,
                                font_size_px: font,
                                scale_factor: scale,
                                max_logical_w: width_cap,
                            });
                            let time = since.elapsed().as_millis() as u64;
                            let (prev, more) = (snap.has_prev_page, snap.has_next_page);
                            ui.set_hover_at(-1, time);
                            let matrix = grid.is_some();
                            if let Some(grid) = grid {
                                ui.update_matrix(grid, time);
                            } else {
                                ui.update_snapshot(snap, time);
                            }
                            placement = Some((caret, wa, scale));
                            pointer = Pointer {
                                matrix,
                                matrix_pressed: MatrixHit::None,
                                frame,
                                scale,
                                prev,
                                next: more,
                                pressed: None,
                            };
                        }
                    } else if msg.hwnd != hwnd
                        || msg.message != WM_TIMER
                        || msg.wParam != ANIMATION
                        || !ticking
                    {
                        DispatchMessageW(&msg);
                        continue;
                    }
                    // 只在渲染器需要下一帧时唤醒。动效不推进输入序号，也不清除按下的目标。
                    let Some((caret, wa, scale)) = placement else {
                        continue;
                    };
                    if next.lock().unwrap().is_some() {
                        continue;
                    }
                    let RECT {
                        left, top, bottom, ..
                    } = caret;
                    let time = since.elapsed().as_millis() as u64;
                    let m = ui.measure(time);
                    let (width, height) = (m.buffer_w, m.buffer_h);
                    if m.visible == 0 || !surface.draw(&mut ui, width, height, time) {
                        ShowWindow(hwnd, SW_HIDE);
                        if ticking {
                            KillTimer(hwnd, ANIMATION);
                            ticking = false;
                        }
                        ui.reset_immediate();
                        pointer = Pointer::default();
                        placement = None;
                        surface = Surface::default();
                        continue;
                    }
                    // 绘制期间有更新则舍弃旧帧，避免提交后又闪现旧候选。
                    if next.lock().unwrap().is_some() {
                        continue;
                    }
                    let ax = (m.anchor_offset_x as f32 * scale).round() as i32;
                    let ay = (m.anchor_offset_y as f32 * scale).round() as i32;
                    let gap = (4. * scale) as i32;
                    let x = (left - ax).clamp(
                        wa.left - ax,
                        (wa.right - width as i32 + ax).max(wa.left - ax),
                    );
                    let below = bottom + gap - ay;
                    let y = if below + height as i32 <= wa.bottom {
                        below
                    } else {
                        let above = top - height as i32 - gap + ay;
                        if above < wa.top - ay && wa.bottom - bottom > top - wa.top {
                            (wa.bottom - height as i32).max(wa.top - ay)
                        } else {
                            above.max(wa.top - ay)
                        }
                    };
                    if surface.show(hwnd, &POINT { x, y }, width, height)
                        && IsWindowVisible(hwnd) == 0
                    {
                        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                    }
                    if m.needs_next_frame != 0 && !ticking {
                        ticking = SetTimer(hwnd, ANIMATION, 16, None) != 0;
                    } else if m.needs_next_frame == 0 && ticking {
                        KillTimer(hwnd, ANIMATION);
                        ticking = false;
                    }
                }
                DestroyWindow(hwnd);
            }
        })?;
    let tid = rx.recv()?;
    let mut frame = 0u32;
    Ok(
        move |session: &SessionFsm,
              caret,
              reset: bool,
              prefs: &super::Preferences,
              advance: bool| {
            if advance {
                frame = frame.wrapping_add(1);
            }
            let snap = snapshot(session);
            let mut grid = matrix_snapshot(session, &snap);
            if let Some(g) = &mut grid {
                g.low_margin_threshold = prefs
                    .advanced
                    .chunk_low_margin_threshold
                    .unwrap_or(0.35)
                    .clamp(0., 5.);
            }
            let exit = if session.last_commit().commit_text.is_empty() {
                ExitReason::Cancel
            } else {
                ExitReason::Commit
            };
            let wake = {
                let mut slot = pending.lock().unwrap();
                let reset = reset || slot.as_ref().is_some_and(|old| old.reset);
                slot.replace(Update {
                    style: Style::from(prefs),
                    snap,
                    grid,
                    caret,
                    frame,
                    exit,
                    reset,
                })
                .is_none()
            };
            if wake {
                // 线程消息只唤醒本进程的绘制线程。
                unsafe {
                    PostThreadMessageW(tid, REFRESH, 0, 0);
                }
            }
        },
    )
}

impl Surface {
    unsafe fn show(&self, hwnd: HWND, position: &POINT, width: u32, height: u32) -> bool {
        let size = SIZE {
            cx: width as i32,
            cy: height as i32,
        };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        unsafe {
            UpdateLayeredWindow(
                hwnd,
                null_mut(),
                position,
                &size,
                self.dc,
                &POINT { x: 0, y: 0 },
                0,
                &blend,
                ULW_ALPHA,
            ) != 0
        }
    }
}

#[derive(Default)]
struct Surface {
    dc: HDC,
    bitmap: HBITMAP,
    pixels: *mut u8,
    width: u32,
    height: u32,
}
impl Drop for Surface {
    fn drop(&mut self) {
        // 先解除位图与内存 DC 的关联。
        unsafe {
            if !self.dc.is_null() {
                DeleteDC(self.dc);
            }
            if !self.bitmap.is_null() {
                DeleteObject(self.bitmap);
            }
        }
    }
}
impl Surface {
    fn draw(&mut self, ui: &mut OtohaUiRenderer, width: u32, height: u32, time: u64) -> bool {
        if width == 0 || height == 0 || width > 8192 || height > 4096 {
            return false;
        }
        // 顶向下的预乘 BGRA 缓冲区直接供渲染器写入。容量只增不减，清空时释放。
        unsafe {
            if self.width < width || self.height < height {
                let mut dib: BITMAPINFO = zeroed();
                let w = width.next_multiple_of(128).max(self.width);
                let h = height.next_multiple_of(32).max(self.height);
                dib.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
                dib.bmiHeader.biWidth = w as i32;
                dib.bmiHeader.biHeight = -(h as i32);
                dib.bmiHeader.biPlanes = 1;
                dib.bmiHeader.biBitCount = 32;
                let mut temp = Surface {
                    dc: CreateCompatibleDC(null_mut()),
                    ..Default::default()
                };
                if temp.dc.is_null() {
                    return false;
                }
                let mut bits = null_mut();
                temp.bitmap =
                    CreateDIBSection(temp.dc, &dib, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
                if temp.bitmap.is_null()
                    || bits.is_null()
                    || SelectObject(temp.dc, temp.bitmap).is_null()
                {
                    return false;
                }
                temp.pixels = bits.cast();
                temp.width = w;
                temp.height = h;
                *self = temp;
            }
            let bytes = std::slice::from_raw_parts_mut(
                self.pixels,
                (self.width * self.height * 4) as usize,
            );
            ui.render_bgra(time, bytes, width, height, self.width * 4);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn motion_stops_and_new_input_interrupts_exit() {
        let mut ui = renderer();
        let snap = PanelSnapshot {
            visible: true,
            preedit: "ni".into(),
            ..Default::default()
        };
        for reduced_motion in [false, true] {
            ui.set_config(RenderConfig {
                reduced_motion,
                ..Default::default()
            });
            let t = if reduced_motion { 3000 } else { 0 };
            ui.update_snapshot(snap.clone(), t);
            assert_eq!(ui.measure(t).needs_next_frame, u8::from(!reduced_motion));
            assert_eq!(ui.measure(t + 900).needs_next_frame, 0);
            ui.set_next_exit_reason(ExitReason::Commit);
            ui.update_snapshot(PanelSnapshot::default(), t + 901);
            assert_eq!(ui.measure(t + 917).visible, u8::from(!reduced_motion));
            ui.update_snapshot(snap.clone(), t + 920);
            assert_eq!(ui.measure(t + 1500).visible, 1);
            ui.update_snapshot(PanelSnapshot::default(), t + 1501);
            assert_eq!(ui.measure(t + 2100).visible, 0);
            assert_eq!(ui.measure(t + 2100).needs_next_frame, 0);
        }
    }
    #[test]
    fn long_candidates_fit_and_stay_clickable() {
        let mut ui = renderer();
        let mut snap = PanelSnapshot {
            visible: true,
            preedit: "a".repeat(256),
            preedit_cursor: Some(256),
            cursor_index: Some(0),
            candidates: (0..9)
                .map(|i| CandidateInput {
                    label: (i + 1).to_string(),
                    text: format!("{}{i}", "长".repeat(255)),
                    comment: String::new(),
                    underline_start: 0,
                    underline_end: 0,
                    ghost_punct: None,
                })
                .collect(),
            has_next_page: true,
            ..Default::default()
        };
        ui.set_config(RenderConfig {
            reduced_motion: true,
            scale_factor: 2.,
            font_size_px: 18.,
            max_logical_w: 600.,
            ..Default::default()
        });
        ui.update_snapshot(snap.clone(), 0);
        let old = ui.measure(0).buffer_w;
        assert!(old > 8192);
        ui.set_wrap_candidates(true);
        fit(&mut snap, 600., 18.);
        assert!(snap.candidates[8].text.ends_with('8'));
        ui.update_snapshot(snap, 10);
        let m = ui.measure(10);
        eprintln!("width {old} -> {}x{}", m.buffer_w, m.buffer_h);
        assert!(m.visible != 0 && m.buffer_w <= 1260 && m.buffer_h < 1100);
        assert!(Surface::default().draw(&mut ui, m.buffer_w, m.buffer_h, 10));
        let mut hits = std::collections::BTreeSet::new();
        for x in (0..m.buffer_w).step_by(10) {
            for y in (0..m.buffer_h).step_by(10) {
                hits.insert(ui.hit_test(x as f32 / 2., y as f32 / 2.));
            }
        }
        assert!((0..9).all(|i| hits.contains(&i)) && hits.contains(&-3));
    }
    #[test]
    fn clicks_require_same_enabled_target() {
        let mut p = Pointer {
            next: true,
            ..Default::default()
        };
        assert_eq!(p.action(-2), None);
        assert_eq!(p.action(-1), None);
        assert_eq!(p.button(true, -3), None);
        assert_eq!(p.button(false, -3), Some(6));
        assert_eq!(p.button(false, -3), None);
        p = Pointer {
            prev: true,
            ..Default::default()
        };
        assert_eq!(p.action(-3), None);
        assert_eq!(p.action(-2), Some(5));
        p.button(true, 1);
        assert_eq!(p.button(false, 2), None);
        p.button(true, 4);
        assert_eq!(p.button(false, 4), Some(b'5'));
        p.button(true, 0);
        p = Pointer::default();
        assert_eq!(p.button(false, 0), None);
    }
    #[test]
    fn draw_panel_when_text_changes() {
        let started = Instant::now();
        let mut ui = renderer();
        eprintln!(
            "font init {:?} {:?}",
            started.elapsed(),
            ui.resolved_fonts()
        );
        ui.set_config(RenderConfig {
            theme: ThemeMode::Light,
            reduced_motion: true,
            ..Default::default()
        });
        let mut surface = Surface::default();
        for (i, raw) in ["ni", "nihao", "gaixia", "ni"].iter().enumerate() {
            let start = Instant::now();
            let now = 200 * i as u64;
            let snap = PanelSnapshot {
                preedit: raw.to_string(),
                preedit_cursor: Some(raw.len()),
                cursor_index: Some(0),
                candidates: ["你好", "拟好", "你", "呢", "您好"]
                    .into_iter()
                    .enumerate()
                    .map(|(i, text)| CandidateInput {
                        label: (i + 1).to_string(),
                        text: text.to_string(),
                        comment: String::new(),
                        underline_start: 0,
                        underline_end: 0,
                        ghost_punct: None,
                    })
                    .collect(),
                visible: true,
                ..Default::default()
            };
            ui.update_snapshot(snap, now);
            let m = ui.measure(now);
            assert_eq!(m.visible, 1);
            assert!(m.buffer_w > 150 && m.buffer_h > 40);
            assert!(surface.draw(&mut ui, m.buffer_w, m.buffer_h, now));
            // 检查当前帧的像素，防止窗口初次更新得到全透明帧。
            let data = unsafe {
                std::slice::from_raw_parts(
                    surface.pixels,
                    (surface.width * m.buffer_h * 4) as usize,
                )
            };
            assert!(data.iter().skip(3).step_by(4).any(|a| *a > 180));
            eprintln!("frame {}x{} {:?}", m.buffer_w, m.buffer_h, start.elapsed());
        }
    }
}
