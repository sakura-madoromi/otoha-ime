//! Windows 社区前端的独立会话和常驻推理。
//! 许可证：GPL-3.0-or-later
use anyhow::{Result, ensure};
use otoha_inference::{
    config::RuntimeConfig,
    protocol::{ComposeRequest, VERSION},
};
use otoha_session::session_fsm::{
    FsmCandidate, FsmConfig, FsmCycleKey, FsmKeyCode as Key, FsmKeyEvent, SessionFsm,
    auto_commit_punct_bit,
};
use std::{
    io::{self, Read, Write},
    path::Path,
};
use zeroize::Zeroizing;

mod matrix;
mod memory;
mod models;
#[cfg(windows)]
mod panel;
#[cfg(windows)]
mod pipe;
mod preferences;
mod studio;
mod window;
mod worker;
use preferences::Preferences;

struct Engine {
    memory: memory::Memory,
    prefs: Preferences,
    client: worker::Client,
    syllables: Vec<String>,
    semicolon: bool,
    prefix_limit: u8,
    prefix: Zeroizing<String>,
    cfg: RuntimeConfig,
    windows: window::PredictionWindows,
}

impl Engine {
    fn load() -> Result<Self> {
        let mut client = worker::Client::new()?;
        let snapshot = client
            .begin(false)?
            .ok_or_else(|| anyhow::anyhow!("缺少初始配置"))?;
        client.end()?;
        Ok(Self {
            cfg: snapshot.prefs.runtime(),
            prefs: snapshot.prefs,
            client,
            syllables: snapshot.syllables,
            semicolon: snapshot.semicolon,
            prefix_limit: snapshot.prefix_limit,
            prefix: Zeroizing::default(),
            memory: Default::default(),
            windows: Default::default(),
        })
    }

    fn configure(&mut self, personal: bool, app: &str) {
        self.cfg = self.prefs.runtime();
        self.cfg.learning_enabled = personal && self.prefs.learn_words;
        self.memory = memory::Memory::open(
            preferences::home(),
            self.cfg.learning_enabled,
            if personal && self.prefs.remember_apps {
                app
            } else {
                ""
            },
        );
    }
    fn compose(&mut self, fsm: &mut SessionFsm, cfg: &FsmConfig, cycle: bool) -> Result<()> {
        let (cycle_index, allow_hint) = fsm.prepare_compose_request(cycle, cfg);
        let full = self.prefs.no_windows
            || self.cfg.input_scheme != "full_pinyin"
            || fsm.is_matrix_active()
            || !fsm.pinned_spans().is_empty();
        let (cut, prefix) = self.windows.select(fsm, cycle || full);
        let req = ComposeRequest {
            version: VERSION,
            request: 1,
            session: 1,
            raw: fsm.tail()[cut..].into(),
            full_raw: fsm.raw().into(),
            seg_start: fsm.seg_start() + cut,
            confirmed: format!("{}{prefix}", fsm.confirmed()),
            scheme: Some(self.cfg.input_scheme.clone()),
            cycle_index,
            allow_hint,
            client_config_version: 0,
            context_before_cursor: (!self.prefix.is_empty()).then(|| self.prefix.to_string()),
            want_matrix: fsm.want_matrix(),
            pinned_spans: fsm.pinned_spans().iter().map(matrix::pin).collect(),
            app: None,
            trace_context: None,
        };
        let want_matrix = req.want_matrix;
        let mut out = self.client.compose(req)?;
        // 只拼接候选，不改动状态机中的原始输入和用户确认边界。
        if cut != 0 {
            for cand in &mut out.candidates {
                cand.start = fsm.seg_start();
                cand.text.insert_str(0, prefix);
                if let Some(canonical) = cand.canonical_text.as_mut() {
                    canonical.insert_str(0, prefix);
                }
                if cand.underline_bytes > 0 {
                    cand.underline_bytes += prefix.len();
                }
                cand.preedit.insert_str(0, &fsm.tail()[..cut]);
            }
            if let Some(prev) = out.prev_syllable_cut.as_mut() {
                *prev += cut;
            }
        }
        let display = out.display_preedit.as_deref().unwrap_or("");
        if !full
            && !cycle
            && !out.is_partial
            && out.sentence_count > 0
            && let Some(top) = out.candidates.first()
            && top.end == fsm.raw().len()
        {
            self.windows.advance(fsm, cut, display, &top.text);
        }
        if cut != 0
            && let Some(shown) = out.display_preedit.as_mut()
        {
            shown.insert_str(0, &fsm.tail()[..cut]);
        }
        let mut candidates: Vec<_> = out
            .candidates
            .into_iter()
            .map(|c| FsmCandidate {
                canonical_text: c.canonical_text.unwrap_or_else(|| c.text.clone()),
                text: c.text,
                preedit: c.preedit,
                comment: c.comment,
                source: c.source,
                learned_pinyin_key: c.learned_pinyin_key.unwrap_or_default(),
                learned_word: c.learned_word.unwrap_or_default(),
                start: c.start,
                end: c.end,
                underline_bytes: if self.prefs.no_underline {
                    0
                } else {
                    c.underline_bytes
                },
                ..Default::default()
            })
            .collect();
        self.memory.rank(
            &mut candidates,
            fsm.raw().len(),
            !cycle && !fsm.is_matrix_active() && cut == 0 && fsm.pinned_spans().is_empty(),
        );
        fsm.apply_compose_response(
            out.display_preedit,
            out.prev_syllable_cut,
            candidates,
            out.sentence_count,
            out.hint_eligible,
            out.hint_delay_ms as i32,
            cycle,
            cfg,
        );
        if want_matrix {
            if let Some(m) = out.matrix.filter(|m| !m.char_columns.is_empty()) {
                fsm.apply_matrix_payload(matrix::payload(m));
            } else {
                fsm.matrix_collapse();
            }
        }
        Ok(())
    }
}

// 可打印键按 ASCII 传输，非打印键占用控制区。零表示只清空会话。
fn key(code: u8) -> Option<FsmKeyEvent> {
    use otoha_session::session_fsm::{FSM_MOD_CTRL, FSM_MOD_SHIFT};
    if code == 0xac {
        return Some(FsmKeyEvent::new(Key::BackSpace, 0, FSM_MOD_SHIFT, 0));
    }
    if (0xa0..=0xa8).contains(&code) {
        let k = [
            Key::Left,
            Key::Right,
            Key::BackSpace,
            Key::Delete,
            Key::Home,
            Key::End,
            Key::Down,
            Key::Up,
            Key::Ascii,
        ][(code - 0xa0) as usize];
        return Some(FsmKeyEvent::new(
            k,
            if code == 0xa8 { b'.' } else { 0 },
            FSM_MOD_CTRL,
            0,
        ));
    }
    if code == 0xa9 || code == 0xaa {
        return Some(FsmKeyEvent::new(
            if code == 0xa9 { Key::Tab } else { Key::Return },
            0,
            FSM_MOD_SHIFT,
            0,
        ));
    }
    let k = match code {
        1 => Key::Left,
        2 => Key::Right,
        3 => Key::Up,
        4 => Key::Down,
        5 => Key::PageUp,
        6 => Key::PageDown,
        7 => Key::Delete,
        8 => Key::BackSpace,
        9 => Key::Tab,
        10 => Key::Home,
        11 => Key::End,
        13 => Key::Return,
        27 => Key::Escape,
        32 => Key::Space,
        33..=126 => Key::Ascii,
        _ => return None,
    };
    Some(FsmKeyEvent::new(
        k,
        if k == Key::Ascii { code } else { 0 },
        0,
        0,
    ))
}

fn preedit(s: &SessionFsm) -> (String, usize) {
    let (tail, pos, _) = otoha_session::text::compute_preedit_display_and_cursor(
        s.tail().as_bytes(),
        s.display_preedit().as_bytes(),
        s.cursor().saturating_sub(s.seg_start()),
    );
    (
        format!("{}{}", s.confirmed(), String::from_utf8_lossy(tail)),
        s.confirmed().len() + pos,
    )
}
// 一个回复只有一个写入者。长度按字节计，文本为三个带长度的 UTF-16LE 字段。
fn frame(s: &SessionFsm, consumed: bool, external: bool) -> Result<Zeroizing<Vec<u8>>> {
    let mut panel = Zeroizing::new(String::new());
    let mut preedit = Zeroizing::new(String::new());
    if !external && s.is_composing() {
        let (formatted, cursor) = self::preedit(s);
        let (left, right) = formatted.split_at(cursor);
        preedit.push_str(left);
        preedit.push('│');
        preedit.push_str(right);
        for (i, c) in s
            .candidates()
            .iter()
            .skip(s.current_page() * s.page_size())
            .take(s.page_size())
            .enumerate()
        {
            if i != 0 {
                panel.push('\n');
            }
            panel.push(if i == s.page_offset() { '▶' } else { '　' });
            panel.push(char::from(b'1' + i as u8));
            panel.push(' ');
            panel.push_str(&c.text);
        }
    }
    let flags = u8::from(consumed)
        | (u8::from(external && s.is_composing()) << 1)
        | (u8::from(s.is_matrix_active()) << 2);
    let mut buf = Zeroizing::new(vec![0, 0, flags]);
    for text in [&s.last_commit().commit_text, &*preedit, &*panel] {
        let len = u16::try_from(text.encode_utf16().count())?;
        buf.extend(len.to_le_bytes());
        buf.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
    }
    ensure!(buf.len() <= 32768, "输出超长");
    let n = (buf.len() - 2) as u16;
    buf[..2].copy_from_slice(&n.to_le_bytes());
    Ok(buf)
}

fn fsm_config(engine: &Engine, external: bool) -> FsmConfig {
    FsmConfig {
        tools_calculator: engine.cfg.tools_enabled.any_eq_tool_enabled(),
        tools_unicode: engine.cfg.tools_enabled.unicode,
        select_char_brackets: engine.cfg.select_char_brackets,
        smart_number_punct: engine.cfg.smart_number_punct,
        punct_auto_commit: engine.cfg.punct_auto_commit,
        punct_auto_commit_mask: engine
            .cfg
            .punct_auto_commit_keys
            .iter()
            .filter_map(|key| key.bytes().next())
            .fold(0, |mask, b| mask | auto_commit_punct_bit(b)),
        cycle_key: match engine.cfg.sentence_cycle_key.as_str() {
            "grave" => FsmCycleKey::Grave,
            "off" => FsmCycleKey::Off,
            _ => FsmCycleKey::Tab,
        },
        comma_period_paging: engine.prefs.comma_paging,
        brace_punct_mode: engine.prefs.brace.min(2),
        page_size: if external { engine.prefs.size() } else { 5 },
        scheme_uses_semicolon: engine.semicolon,
        ..Default::default()
    }
}

fn serve(
    mut engine: Engine,
    mut input: impl Read + Send + 'static,
    mut output: impl Write,
    mut publish: Option<impl FnMut(&SessionFsm, [i32; 4], bool, &Preferences, bool)>,
) -> Result<()> {
    let mut session = SessionFsm::new();
    session.ascii_punct = engine.prefs.ascii_punct;
    let external = publish.is_some();
    // 只向支持成功上屏回执的新版系统前端开放学习。离线试打与旧进程不写入。
    let personal = external && std::env::args_os().any(|a| a == "--personal");
    let mut app = Zeroizing::new(Vec::new());
    if personal {
        let mut n = [0];
        input.read_exact(&mut n)?;
        app.resize(n[0] as usize, 0);
        input.read_exact(&mut app)?;
    }
    let app = std::str::from_utf8(&app).unwrap_or_default();
    engine.configure(personal, app);
    session.set_matrix_config(matrix::config(&engine.cfg, external));
    let mut cfg = fsm_config(&engine, external);
    let preferences = std::env::args_os().any(|a| a == "--preferences");
    output.write_all(if external {
        b"OTS3"
    } else if preferences {
        b"OTS2"
    } else {
        b"OTS1"
    })?;
    // 使用独立的能力位与命令行协商，旧 DLL 的固定窗口协议始终禁用。
    let sentence = personal && preferences && std::env::args_os().any(|a| a == "--sentence-v1");
    if preferences {
        let mut flags = u8::from(sentence) << 4;
        if personal {
            flags |= u8::from(engine.prefs.learn_words) << 1;
            flags |= u8::from(engine.prefs.remember_apps) << 2;
            flags |= u8::from(engine.memory.initial == Some(true)) << 3;
        }
        output.write_all(&[flags])?;
    }
    output.flush()?;
    // 阻塞读单独进行，使闲置的会话也能擦除学习索引、旧候选和待确认选择。
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let mut buf = [0u8; 17];
        let start = if external { 0 } else { 16 };
        while input.read_exact(&mut buf[start..]).is_ok() {
            let mut prefix = Zeroizing::new(String::new());
            if buf[16] == 0xfe {
                let mut header = [0; 2];
                if !sentence
                    || input.read_exact(&mut header).is_err()
                    || !header[0].is_ascii_lowercase()
                    || !(1..=64).contains(&header[1])
                {
                    break;
                }
                buf[16] = header[0];
                let mut bytes = Zeroizing::new([0u8; 128]);
                let data = &mut bytes[..header[1] as usize * 2];
                if input.read_exact(data).is_err() {
                    break;
                }
                let units = Zeroizing::new(
                    data.as_chunks::<2>()
                        .0
                        .iter()
                        .map(|b| u16::from_le_bytes(*b))
                        .collect::<Vec<_>>(),
                );
                if let Ok(text) = String::from_utf16(&units) {
                    prefix = Zeroizing::new(text);
                }
            }
            if tx.send((buf, prefix)).is_err() {
                break;
            }
        }
    });
    let mut caret = [0; 4];
    let mut prepared: Option<u8> = None;
    loop {
        let packet = if engine.memory.watching() {
            match rx.recv_timeout(std::time::Duration::from_millis(100)) {
                Ok(v) => Some(v),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => None,
                Err(_) => break,
            }
        } else if let Ok(v) = rx.recv() {
            Some(v)
        } else {
            break;
        };
        let cleared = engine.memory.invalidate_if_cleared();
        if cleared {
            engine.client.invalidate_learning();
            engine.windows.clear();
            let raw = Zeroizing::new(session.raw().to_owned());
            session.clear_privacy_and_quotes();
            // 只重放原始编码，不沿用旧候选、锁定片段、矩阵或学习排序。
            for b in raw.bytes() {
                if let Some(ev) = key(b) {
                    session.on_key(ev, &cfg);
                }
            }
            if session.is_composing() {
                engine.compose(&mut session, &cfg, false)?;
            }
            if let Some(draw) = publish.as_mut() {
                draw(&session, caret, true, &engine.prefs, false);
            }
        }
        let Some((packet, prefix)) = packet else {
            continue;
        };
        for (v, b) in caret.iter_mut().zip(packet[..16].as_chunks::<4>().0) {
            *v = i32::from_le_bytes(*b);
        }
        let k = packet[16];

        // 单向回执和模式通知不产生候选帧，不能推进鼠标帧号。
        if personal && (0xb0..=0xb2).contains(&k) {
            if k == 0xb0 {
                engine.memory.accept();
            } else {
                engine.memory.set_mode(k == 0xb2);
            }
            continue;
        }
        if !session.is_composing()
            && k != 0
            && prepared.is_none()
            && let Some(snapshot) = engine.client.begin(personal)?
        {
            engine.prefs = snapshot.prefs;
            engine.syllables = snapshot.syllables;
            engine.semicolon = snapshot.semicolon;
            engine.prefix_limit = snapshot.prefix_limit;
            engine.configure(personal, app);
            cfg = fsm_config(&engine, external);
            session.ascii_punct = engine.prefs.ascii_punct;
            session.set_matrix_config(matrix::config(&engine.cfg, external));
        }
        if k == 0xb3 {
            ensure!(
                sentence && !session.is_composing() && prepared.is_none(),
                "无效前文协商"
            );
            let limit = if engine.prefs.sentence_prefix {
                engine.prefix_limit
            } else {
                0
            };
            output.write_all(&[limit])?;
            output.flush()?;
            prepared = Some(limit);
            continue;
        }
        let limit = prepared.take().unwrap_or(0);
        if !prefix.is_empty() {
            ensure!(
                sentence
                    && !session.is_composing()
                    && prefix.encode_utf16().count() <= limit as usize,
                "未授权前文"
            );
            engine.prefix = prefix;
        }
        if engine.cfg.learning_enabled && !session.is_composing() && k.is_ascii_lowercase() {
            engine.memory.refresh();
        }
        let action = match k {
            0x81..=0x90 if cleared => Default::default(),
            // 工具模式的数字键用于输入数值，点击必须直接选中对应候选。
            0x81..=0x89 if session.is_composing() && !session.is_matrix_active() => session
                .select_candidate(
                    session.current_page() * session.page_size() + (k - 0x81) as usize,
                    "",
                    false,
                ),
            #[cfg(windows)]
            0x90 if session.is_matrix_active() => panel::apply_click(&mut session, &cfg),
            0xab if session.is_composing() => {
                session.matrix_collapse();
                session.on_key(key(13).unwrap(), &cfg)
            }
            // 编码达到上限仍允许翻页、退格与提交。
            33..=126
                if session.raw().len() >= 256
                    && (k.is_ascii_lowercase()
                        || matches!(k, b'\'' | b';')
                        || session.raw().starts_with('=')
                        || session.raw().starts_with("u+")) =>
            {
                session.on_key(FsmKeyEvent::new(Key::Other, 0, 0, 0), &cfg)
            }
            _ => {
                if let Some(ev) = key(k) {
                    session.on_key(ev, &cfg)
                } else {
                    session.clear_privacy_and_quotes();
                    Default::default()
                }
            }
        };
        if action.has_forget
            && let Some(c) = session.candidates().get(action.forget_candidate_idx)
            && engine.memory.forget(c)
        {
            session.on_forget_succeeded();
            engine.compose(&mut session, &cfg, false)?;
        } else if action.need_compose {
            engine.compose(&mut session, &cfg, action.is_cycle_or_hint)?;
        }
        engine
            .memory
            .stage(session.last_commit(), k, &engine.syllables);
        let consumed = action.consumed;
        if !session.is_composing() {
            engine.windows.clear();
            engine.prefix = Zeroizing::default();
            engine.client.end()?;
        }
        if let Some(draw) = publish.as_mut() {
            draw(&session, caret, k == 0, &engine.prefs, true);
        }
        let mut bytes = frame(&session, consumed, external)?;
        if personal {
            bytes[2] |= 0x80
                | (u8::from(engine.prefs.learn_words) << 3)
                | (u8::from(engine.prefs.remember_apps) << 4);
        }
        output.write_all(&bytes)?;
        output.flush()?;
    }
    Ok(())
}

#[cfg(not(windows))]
type PanelCallback = fn(&SessionFsm, [i32; 4], bool, &Preferences, bool);

fn main() -> Result<()> {
    #[cfg(windows)]
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--worker")) {
        return pipe::run();
    }
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--studio")) {
        return studio::serve();
    }
    #[cfg(windows)]
    let popup = if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--panel")) {
        Some(panel::start()?)
    } else {
        None
    };
    #[cfg(not(windows))]
    let popup: Option<PanelCallback> = None;
    let path = std::env::current_exe()?.with_file_name("model.omp");
    // 仅在打包时预展开同目录的归档。拒绝复用目标，防止混入旧模型的文件。
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--stage-model")) {
        let dest = std::env::args_os()
            .nth(2)
            .ok_or_else(|| anyhow::anyhow!("请传入新建的模型目录名"))?;
        std::fs::create_dir(&dest)?;
        otoha_inference::omp_archive::extract_omp_to_dir(&path, Path::new(&dest))?;
        otoha_inference::inference::LoadedPack::load(Path::new(&dest))?;
        return Ok(());
    }
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--check")) {
        models::load(&path)?;
        return Ok(());
    }
    let engine = Engine::load()?;
    serve(engine, io::stdin(), io::stdout().lock(), popup)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_and_empty_frame() {
        assert!(key(0).is_none() && key(255).is_none());
        assert_eq!(key(8).unwrap().key, Key::BackSpace);
        assert_eq!(key(b'n').unwrap().ascii_ch, b'n');
        assert_eq!(key(32).unwrap().key, Key::Space);
        assert_eq!(
            &**frame(&SessionFsm::new(), false, false).unwrap(),
            &[7, 0, 0, 0, 0, 0, 0, 0, 0]
        );
    }

    #[test]
    fn privacy_reset_clears_preedit_and_commit() {
        let mut fsm = SessionFsm::new();
        for k in [b'n', b'i', 13, b'h'] {
            fsm.on_key(key(k).unwrap(), &FsmConfig::default());
        }
        assert!(fsm.is_composing());
        fsm.clear_privacy_and_quotes();
        assert_eq!(frame(&fsm, false, false).unwrap().len(), 9);
    }
}
