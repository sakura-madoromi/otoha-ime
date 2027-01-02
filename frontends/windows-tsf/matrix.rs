//! 核心载荷转换为会话层的词块与单字列，保留原始编码范围。
use otoha_inference::protocol;
use otoha_session::matrix_state as session;

pub fn payload(m: protocol::ComposeMatrixPayload) -> session::ComposeMatrixPayload {
    session::ComposeMatrixPayload {
        word_row_count: m.word_row_count,
        initial_focus: m.initial_focus,
        word_chunks: m
            .word_chunks
            .into_iter()
            .map(|w| session::MatrixWordChunk {
                col_start: w.col_start,
                col_end: w.col_end,
                rel_start: w.rel_start,
                rel_end: w.rel_end,
                current_text: w.current_text,
                min_margin: w.min_margin,
                pinned: w.pinned,
                explicit_pin: w.explicit_pin,
                alt_words: w.alt_words,
            })
            .collect(),
        char_columns: m
            .char_columns
            .into_iter()
            .map(|c| session::MatrixCharColumn {
                col_idx: c.col_idx,
                rel_start: c.rel_start,
                rel_end: c.rel_end,
                current_char: c.current_char,
                margin: c.margin,
                pinned: c.pinned,
                alt_chars: c.alt_chars,
            })
            .collect(),
    }
}

pub fn pin(p: &session::PinnedChunkSpan) -> protocol::PinnedChunkSpan {
    protocol::PinnedChunkSpan {
        rel_start: p.rel_start,
        rel_end: p.rel_end,
        text: p.text.clone(),
        explicit_pin: p.explicit_pin,
    }
}

pub fn config(cfg: &otoha_inference::config::RuntimeConfig, external: bool) -> session::MatrixConfig {
    use session::{MatrixRepredictMode as Mode, MatrixTriggerKey as Key};
    session::MatrixConfig {
        chunk_grid_enabled: external && cfg.chunk_grid_enabled,
        chunk_grid_trigger_key: match cfg.chunk_grid_trigger_key.as_str() {
            "tab" => Key::Tab,
            "shift_tab" => Key::ShiftTab,
            "down" => Key::Down,
            "off" => Key::Off,
            _ => Key::CtrlDown,
        },
        chunk_repredict_mode: match cfg.chunk_repredict_mode {
            otoha_inference::config::ChunkRepredictMode::Explicit => Mode::Explicit,
            otoha_inference::config::ChunkRepredictMode::LockLeftAuto => Mode::LockLeftAuto,
        },
        ..Default::default()
    }
}
