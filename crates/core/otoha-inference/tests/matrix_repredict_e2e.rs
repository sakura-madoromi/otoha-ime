//! 二维多粒度词组修订矩阵构建、「锁左刷右」约束解码与 DAG 编码器缓存端到端测试。
//!
//! - 前 3 项使用内存构造的轻量 OLEX v1 合成词库，零外部文件依赖，在任意环境 100% 确定性执行；
//! - 末项在本地存在 `otoha-v2.1-flash-1230-w4dec-i8`（或 `OTOHA_TEST_OMP_MODEL`）时自动执行真实模型
//!   约束重预测、左侧零漂移、OOV 安全回退与编码器缓存命中耗时校验。
//!
//! 许可证：GPL-3.0-or-later

use otoha_inference::{
    composer::{
        ComposeLruCache, EmptyUserPhrases, SessionComposeState,
        matrix::{MatrixBuildInput, build_compose_matrix},
        run_compose_with_extensions,
    },
    config::RuntimeConfig,
    inference::LoadedPack,
    lexicon::{Lexicon, LexiconQueryEngine, pack_phrase_key},
    package::rules::LexiconRulesOverlay,
    pinyin::{ParsedSyllable, PinyinEngine, load_custom_double_pinyin},
    protocol::{ComposeRequest, Hypothesis, PinnedChunkSpan},
};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs,
    path::PathBuf,
    time::Instant,
};

/// 构造最小合法 OLEX v1 词库文件用于无外部依赖的矩阵单元测试。
fn build_synthetic_lexicon(
    tag: &str,
    syllables: &[&str],
    singles: &[(&str, &str, u32)],
    phrases: &[(&[&str], &str, u32)],
) -> (Lexicon, PathBuf) {
    let mut pool = Vec::<u8>::new();
    let mut intern = |s: &str| -> (u32, u16) {
        let off = pool.len() as u32;
        pool.extend_from_slice(s.as_bytes());
        (off, s.len() as u16)
    };

    let mut syl_to_id: HashMap<&str, u16> = HashMap::new();
    let mut sec_syl = Vec::<u8>::new();
    // slot 0 reserved
    sec_syl.extend_from_slice(&0u32.to_le_bytes());
    sec_syl.extend_from_slice(&0u32.to_le_bytes());
    for (idx, &syl) in syllables.iter().enumerate() {
        let id = (idx + 1) as u16;
        syl_to_id.insert(syl, id);
        let (off, len) = intern(syl);
        sec_syl.extend_from_slice(&off.to_le_bytes());
        sec_syl.extend_from_slice(&(len as u32).to_le_bytes());
    }

    let mut singles_by_id: Vec<Vec<(&str, u32)>> = vec![Vec::new(); syllables.len() + 1];
    for &(syl, ch, w) in singles {
        if let Some(&id) = syl_to_id.get(syl) {
            singles_by_id[id as usize].push((ch, w));
        }
    }
    let mut sec_single_idx = Vec::<u8>::new();
    let mut sec_single_chars = Vec::<u8>::new();
    // slot 0
    sec_single_idx.extend_from_slice(&0u32.to_le_bytes());
    sec_single_idx.extend_from_slice(&0u32.to_le_bytes());
    let mut cur_single = 0u32;
    let mut total_singles = 0u32;
    for items in singles_by_id.iter_mut().skip(1) {
        items.sort_by_key(|x| std::cmp::Reverse(x.1));
        sec_single_idx.extend_from_slice(&cur_single.to_le_bytes());
        sec_single_idx.extend_from_slice(&(items.len() as u32).to_le_bytes());
        for &(ch, w) in items.iter() {
            let (off, len) = intern(ch);
            sec_single_chars.extend_from_slice(&off.to_le_bytes());
            sec_single_chars.extend_from_slice(&len.to_le_bytes());
            sec_single_chars.extend_from_slice(&0u16.to_le_bytes());
            sec_single_chars.extend_from_slice(&w.to_le_bytes());
            cur_single += 1;
            total_singles += 1;
        }
    }

    let mut phrase_recs: Vec<(u64, u32, u16, u32)> = Vec::new();
    for &(syls, word, w) in phrases {
        let ids: Vec<u16> = syls.iter().map(|s| syl_to_id[s]).collect();
        let key = pack_phrase_key(&ids).expect("valid 2..=4 phrase key");
        let (off, len) = intern(word);
        phrase_recs.push((key, off, len, w));
    }
    phrase_recs.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| b.3.cmp(&a.3)));
    let mut sec_phrases = Vec::<u8>::new();
    for &(key, off, len, w) in &phrase_recs {
        sec_phrases.extend_from_slice(&key.to_le_bytes());
        sec_phrases.extend_from_slice(&off.to_le_bytes());
        sec_phrases.extend_from_slice(&len.to_le_bytes());
        sec_phrases.extend_from_slice(&0u16.to_le_bytes());
        sec_phrases.extend_from_slice(&w.to_le_bytes());
    }

    let sec_s2t = Vec::<u8>::new();
    let sec_emoji = Vec::<u8>::new();
    let sec_abbr = Vec::<u8>::new();

    const HEADER_SIZE: usize = 64;
    const DIR_ENTRY_SIZE: usize = 24;
    let sections: Vec<(u32, u32, &[u8])> = vec![
        (1, (syllables.len() + 1) as u32, &sec_syl),
        (2, (syllables.len() + 1) as u32, &sec_single_idx),
        (3, total_singles, &sec_single_chars),
        (4, phrase_recs.len() as u32, &sec_phrases),
        (5, 0, &sec_s2t),
        (6, 0, &sec_emoji),
        (7, pool.len() as u32, &pool),
        (8, 0, &sec_abbr),
    ];

    let mut body = Vec::<u8>::new();
    let mut cur_off = (HEADER_SIZE + sections.len() * DIR_ENTRY_SIZE) as u64;
    let mut dir = Vec::<u8>::new();
    let mut data_buf = Vec::<u8>::new();
    for &(kind, item_count, bytes) in &sections {
        dir.extend_from_slice(&kind.to_le_bytes());
        dir.extend_from_slice(&cur_off.to_le_bytes());
        dir.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
        dir.extend_from_slice(&item_count.to_le_bytes());
        cur_off += bytes.len() as u64;
        data_buf.extend_from_slice(bytes);
    }
    body.extend_from_slice(&dir);
    body.extend_from_slice(&data_buf);

    let digest = Sha256::digest(&body);
    let mut file_bytes = Vec::<u8>::with_capacity(HEADER_SIZE + body.len());
    file_bytes.extend_from_slice(b"OLEX");
    file_bytes.extend_from_slice(&1u32.to_le_bytes()); // version
    file_bytes.extend_from_slice(&0u32.to_le_bytes()); // flags
    file_bytes.extend_from_slice(&(syllables.len() as u32).to_le_bytes());
    file_bytes.extend_from_slice(&(sections.len() as u32).to_le_bytes());
    file_bytes.extend_from_slice(&[0u8; 12]); // reserved
    file_bytes.extend_from_slice(&digest);
    file_bytes.extend_from_slice(&body);

    let path = std::env::temp_dir().join(format!(
        "otoha-matrix-test-{tag}-{}-{}.olex",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::write(&path, &file_bytes).unwrap();
    let lex = Lexicon::open(&path).expect("synthetic OLEX v1 must load");
    (lex, path)
}

fn mk_path(lex: &Lexicon, items: &[(&str, usize, usize)]) -> Vec<ParsedSyllable> {
    items
        .iter()
        .map(|&(py, s, e)| ParsedSyllable {
            pinyin: py.to_owned(),
            lex_id: lex.syllable_id(py).unwrap_or(0),
            start: s,
            end: e,
        })
        .collect()
}

fn demo_lexicon(tag: &str) -> (Lexicon, PathBuf) {
    let syls = &["wo", "qu", "zhao", "wang", "ming", "kai", "hui", "fan", "fang", "zi", "zhi"];
    let singles = &[
        ("wo", "我", 1000),
        ("wo", "握", 300),
        ("wo", "卧", 200),
        ("qu", "去", 1000),
        ("qu", "取", 400),
        ("zhao", "找", 900),
        ("zhao", "照", 500),
        ("zhao", "招", 400),
        ("zhao", "赵", 300),
        ("wang", "网", 800),
        ("wang", "王", 700),
        ("wang", "往", 600),
        ("wang", "亡", 200),
        ("ming", "名", 800),
        ("ming", "明", 750),
        ("ming", "鸣", 300),
        ("ming", "命", 250),
        ("kai", "开", 950),
        ("kai", "揩", 100),
        ("hui", "会", 950),
        ("hui", "回", 600),
        ("hui", "汇", 400),
        ("hui", "绘", 300),
        ("fan", "翻", 500),
        ("fang", "放", 900),
        ("fang", "房", 700),
        ("zi", "资", 500),
        ("zhi", "知", 900),
    ];
    let phrases: &[(&[&str], &str, u32)] = &[
        (&["wo", "qu"], "我去", 600),
        (&["wo", "qu"], "握拳", 300),
        (&["wo", "qu"], "我取", 200),
        (&["wang", "ming"], "网名", 700),
        (&["wang", "ming"], "王明", 650),
        (&["wang", "ming"], "亡命", 500),
        (&["wang", "ming"], "往明", 200),
        (&["wang", "ming"], "汪明", 100),
        (&["kai", "hui"], "开会", 1000),
        (&["kai", "hui"], "开回", 400),
        (&["kai", "hui"], "开汇", 300),
        (&["kai", "hui"], "开惠", 200),
    ];
    build_synthetic_lexicon(tag, syls, singles, phrases)
}

#[test]
fn matrix_quanpin_alignment_dedup_and_wordzone_focus() {
    let (lex, path) = demo_lexicon("qp");
    let rules = LexiconRulesOverlay::default();
    let cfg = RuntimeConfig::default();
    let lex_q = LexiconQueryEngine::from_lexicon(&lex);

    // wo(0..2) qu(2..4) zhao(4..8) wang(8..12) ming(12..16) kai(16..19) hui(19..22)
    let path0 = mk_path(
        &lex,
        &[
            ("wo", 0, 2),
            ("qu", 2, 4),
            ("zhao", 4, 8),
            ("wang", 8, 12),
            ("ming", 12, 16),
            ("kai", 16, 19),
            ("hui", 19, 22),
        ],
    );
    let hyps = vec![
        Hypothesis {
            text: "我去找网名开会".into(),
            score: -1.0,
            path_index: 0,
        },
        Hypothesis {
            text: "我去照王明开会".into(),
            score: -1.4,
            path_index: 1,
        },
    ];
    // 故意让 "网名" (col 3..5) 的 min_margin 最低（0.12）
    let margins = [2.5, 2.2, 1.8, 0.12, 0.45, 3.0, 2.8];
    let payload = build_compose_matrix(
        &MatrixBuildInput {
            hypotheses: &hyps,
            paths: &[path0.clone(), path0],
            char_margins: &margins,
            seg_start: 0,
            pinned_spans: &[],
            user_bitmap: 0,
            phonetic: None,
            manifest_syllables: &[],
            shuangpin_slot_syls: None,
        },
        lex_q,
        None,
        &rules,
        &cfg,
    );

    assert_eq!(payload.char_columns.len(), 7);
    assert_eq!(payload.char_columns[2].rel_start, 4);
    assert_eq!(payload.char_columns[2].rel_end, 8);
    assert_eq!(payload.char_columns[2].current_char, "找");
    assert_eq!(payload.char_columns[3].rel_start, 8);
    assert_eq!(payload.char_columns[3].rel_end, 12);

    // 验证词块划分包含 ["我去", "找", "网名", "开会"]
    let chunk_texts: Vec<&str> = payload
        .word_chunks
        .iter()
        .map(|c| c.current_text.as_str())
        .collect();
    assert_eq!(chunk_texts, vec!["我去", "找", "网名", "开会"]);
    assert!(payload.word_row_count <= 3);
    assert!(payload.word_row_count >= 1);

    // Row 0 严格不得出现在 alt_words 与 alt_chars 中，且无重复
    for chunk in &payload.word_chunks {
        assert!(!chunk.alt_words.contains(&chunk.current_text));
        assert!(chunk.alt_words.len() <= 3);
        let uniq: std::collections::HashSet<&String> = chunk.alt_words.iter().collect();
        assert_eq!(uniq.len(), chunk.alt_words.len());
    }
    for col in &payload.char_columns {
        assert!(!col.alt_chars.contains(&col.current_char));
        let uniq: std::collections::HashSet<&String> = col.alt_chars.iter().collect();
        assert_eq!(uniq.len(), col.alt_chars.len());
    }
    // Beam 次优假说 "王明" 与 "照" 应排在最前
    let wm = payload
        .word_chunks
        .iter()
        .find(|c| c.current_text == "网名")
        .unwrap();
    assert_eq!(wm.alt_words.first().map(String::as_str), Some("王明"));
    assert_eq!(payload.char_columns[2].alt_chars.first().map(String::as_str), Some("照"));

    // 初始落点应直达最低 min_margin 词块 "网名" 的 WordZone (zone=1, col_start=3, row=0)
    assert_eq!(payload.initial_focus, (1, 3, 0));

    let _ = fs::remove_file(&path);
}

#[test]
fn matrix_charzone_fallback_and_single_char_pin_split() {
    let (lex, path) = demo_lexicon("split");
    let rules = LexiconRulesOverlay::default();
    let cfg = RuntimeConfig::default();
    let lex_q = LexiconQueryEngine::from_lexicon(&lex);

    let path0 = mk_path(
        &lex,
        &[
            ("wo", 0, 2),
            ("qu", 2, 4),
            ("zhao", 4, 8),
            ("wang", 8, 12),
            ("ming", 12, 16),
            ("kai", 16, 19),
            ("hui", 19, 22),
        ],
    );
    let hyps = vec![Hypothesis {
        text: "我去王明开会".replace("我去王", "我去找王"),
        score: -1.0,
        path_index: 0,
    }];
    // 1. 让单字块 "找" (col 2) 的 margin 最低（0.05），验证回退落入 CharZone (zone=2, col=2, row=0)
    let margins = [2.0, 2.0, 0.05, 0.9, 0.9, 2.0, 2.0];
    let p1 = build_compose_matrix(
        &MatrixBuildInput {
            hypotheses: &hyps,
            paths: std::slice::from_ref(&path0),
            char_margins: &margins,
            seg_start: 0,
            pinned_spans: &[],
            user_bitmap: 0,
            phonetic: None,
            manifest_syllables: &[],
            shuangpin_slot_syls: None,
        },
        lex_q,
        None,
        &rules,
        &cfg,
    );
    assert_eq!(p1.initial_focus, (2, 2, 0));

    // 2. 在 "王明" (8..16) 中仅锁死单字 "王" (8..12)，验证自动裂解为 ["王"(pinned), "明"(unlocked)]
    let pins = vec![PinnedChunkSpan {
        rel_start: 8,
        rel_end: 12,
        text: "王".into(),
        explicit_pin: true,
    }];
    let p2 = build_compose_matrix(
        &MatrixBuildInput {
            hypotheses: &hyps,
            paths: std::slice::from_ref(&path0),
            char_margins: &margins,
            seg_start: 0,
            pinned_spans: &pins,
            user_bitmap: 0,
            phonetic: None,
            manifest_syllables: &[],
            shuangpin_slot_syls: None,
        },
        lex_q,
        None,
        &rules,
        &cfg,
    );
    let chunks: Vec<(&str, bool, bool)> = p2
        .word_chunks
        .iter()
        .map(|c| (c.current_text.as_str(), c.pinned, c.explicit_pin))
        .collect();
    assert_eq!(
        chunks,
        vec![
            ("我去", false, false),
            ("找", false, false),
            ("王", true, true),
            ("明", false, false),
            ("开会", false, false),
        ]
    );
    assert!(p2.char_columns[3].pinned);
    assert!(!p2.char_columns[4].pinned);
    // 已有锁定跨度时重预测返回焦点应落于 HeaderRow0，避免用户确认后按 Space 误换右侧备选词
    assert_eq!(p2.initial_focus, (0, 2, 0));

    let _ = fs::remove_file(&path);
}

#[test]
fn matrix_shuangpin_same_slot_and_fuzzy_union() {
    let (lex, path) = demo_lexicon("sp");
    let rules = LexiconRulesOverlay::default();
    let cfg = RuntimeConfig::default();
    let lex_q = LexiconQueryEngine::from_lexicon(&lex);

    // 模拟双拼定长 2 字节槽位：0..2="fn" (可展开为 fan/fang), 2..4="zi"
    let path0 = mk_path(&lex, &[("fan", 0, 2), ("zi", 2, 4)]);
    let hyps = vec![Hypothesis {
        text: "翻资".into(),
        score: -1.0,
        path_index: 0,
    }];
    let mut slot_map: HashMap<(usize, usize), Vec<String>> = HashMap::new();
    slot_map.insert((0, 2), vec!["fan".into(), "fang".into()]);

    let manifest_syls = vec![
        "<pad>".into(),
        "<unk>".into(),
        "fan".into(),
        "fang".into(),
        "zi".into(),
        "zhi".into(),
    ];
    let legal_by_id = vec![
        vec![],
        vec![],
        vec![4],
        vec![5],
        vec![6],
        vec![7],
    ];
    let phonetic = otoha_inference::pinyin::V21PhoneticIndex::build(&manifest_syls, 6, &legal_by_id);
    let fuzzy_mask = (1u16 << 6) | (1u16 << 0); // BIT_AN_ANG | BIT_Z_ZH

    let payload = build_compose_matrix(
        &MatrixBuildInput {
            hypotheses: &hyps,
            paths: &[path0],
            char_margins: &[0.2, 0.3],
            seg_start: 0,
            pinned_spans: &[],
            user_bitmap: fuzzy_mask,
            phonetic: Some(&phonetic),
            manifest_syllables: &manifest_syls,
            shuangpin_slot_syls: Some(&slot_map),
        },
        lex_q,
        None,
        &rules,
        &cfg,
    );
    // 第 0 列应覆盖同槽音节 "fang" -> "放"/"房"
    assert_eq!(payload.char_columns[0].rel_start, 0);
    assert_eq!(payload.char_columns[0].rel_end, 2);
    assert!(payload.char_columns[0].alt_chars.contains(&"放".to_owned()));
    assert!(payload.char_columns[0].alt_chars.contains(&"房".to_owned()));
    assert!(!payload.char_columns[0].alt_chars.contains(&"翻".to_owned()));

    // 第 1 列应通过 BIT_Z_ZH 模糊音展开出 "知"
    assert!(payload.char_columns[1].alt_chars.contains(&"知".to_owned()));
    assert!(!payload.char_columns[1].alt_chars.contains(&"资".to_owned()));

    let _ = fs::remove_file(&path);
}

fn find_local_v21_model() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("OTOHA_TEST_OMP_MODEL").filter(|v| !v.is_empty()) {
        let pb = PathBuf::from(p);
        if pb.is_dir() {
            return Some(pb);
        }
    }
    let home = std::env::var_os("HOME")?;
    let p = PathBuf::from(home).join(".local/share/otoha/models/otoha-v2.1-flash-1230-w4dec-i8");
    if p.is_dir() && p.join("COMPLETE").is_file() {
        Some(p)
    } else {
        None
    }
}

#[test]
fn matrix_live_model_lock_left_refresh_right_and_encoder_cache_hit() {
    let Some(model_dir) = find_local_v21_model() else {
        eprintln!("跳过真实模型测试：未发现本地 otoha-v2.1-flash-1230-w4dec-i8");
        return;
    };
    let mut pack = LoadedPack::load(&model_dir).expect("加载本地 V2.1 模型包失败");
    if !pack.model.is_v21_dag() {
        eprintln!("跳过真实模型测试：当前模型不是 V2.1 DAG 架构");
        return;
    }
    let pinyin = PinyinEngine::build(
        &pack.lexicon,
        load_custom_double_pinyin(&PathBuf::from("/nonexistent-otoha-custom-keymap.json")),
    );
    let cfg = RuntimeConfig {
        input_scheme: "full_pinyin".into(),
        ..Default::default()
    };
    pack.model.apply_runtime_config(&cfg);

    let mut lru = ComposeLruCache::new(16);
    let mut sessions: HashMap<u64, SessionComposeState> = HashMap::new();
    let empty_phrases = EmptyUserPhrases;
    let raw = "woquzhaowangmingkaihui";

    let mk_req = |want_matrix: bool, pinned_spans: Vec<PinnedChunkSpan>| ComposeRequest {
        version: otoha_inference::protocol::VERSION,
        session: 7,
        request: 1,
        full_raw: raw.into(),
        seg_start: 0,
        raw: raw.into(),
        confirmed: String::new(),
        cycle_index: 0,
        expand_beam: false,
        scheme: Some("full_pinyin".into()),
        context_before_cursor: None,
        client_config_version: 0,
        app: None,
        allow_hint: false,
        trace_context: None,
        want_matrix,
        pinned_spans,
    };

    // 1. 常规请求 want_matrix=false：必须返回 matrix=None，零矩阵构建开销
    let t_cold = Instant::now();
    let out_plain = run_compose_with_extensions(
        &mk_req(false, vec![]),
        &cfg,
        false,
        &mut pack.model,
        &pack.lexicon,
        &pinyin,
        &pack.rules,
        &pack.policy,
        &empty_phrases,
        None,
        None,
        None,
        &mut lru,
        &mut sessions,
        t_cold,
        &|| false,
    );
    let cold_ms = t_cold.elapsed().as_secs_f64() * 1000.0;
    assert!(out_plain.matrix.is_none());
    assert!(!out_plain.candidates.is_empty());
    let (hits0, misses0) = pack.model.dag_encoder_cache_stats();
    assert_eq!(misses0, 1);

    // 2. 展开二维矩阵 want_matrix=true：命中会话级缓存（含 char_margins），不返回陈旧 matrix=None
    let out_mat = run_compose_with_extensions(
        &mk_req(true, vec![]),
        &cfg,
        false,
        &mut pack.model,
        &pack.lexicon,
        &pinyin,
        &pack.rules,
        &pack.policy,
        &empty_phrases,
        None,
        None,
        None,
        &mut lru,
        &mut sessions,
        Instant::now(),
        &|| false,
    );
    let mat = out_mat.matrix.expect("want_matrix=true 必须返回矩阵");
    assert!(!mat.char_columns.is_empty());
    assert!(!mat.word_chunks.is_empty());
    for chunk in &mat.word_chunks {
        assert!(!chunk.alt_words.contains(&chunk.current_text));
        assert!(chunk.alt_words.len() <= 3);
    }
    for col in &mat.char_columns {
        assert!(!col.alt_chars.contains(&col.current_char));
    }

    // 3. 锁左刷右约束重预测：选择前两个词块并锁死左侧，验证 100% 命中 Encoder 缓存且左侧零漂移
    let pick_chunk = mat.word_chunks.iter().find(|c| !c.alt_words.is_empty()).unwrap_or(&mat.word_chunks[0]);
    let chosen_text = pick_chunk
        .alt_words
        .first()
        .cloned()
        .unwrap_or_else(|| pick_chunk.current_text.clone());
    let mut pins: Vec<PinnedChunkSpan> = Vec::new();
    let mut expected_prefix = String::new();
    for ch in &mat.word_chunks {
        if ch.col_start < pick_chunk.col_start {
            pins.push(PinnedChunkSpan {
                rel_start: ch.rel_start,
                rel_end: ch.rel_end,
                text: ch.current_text.clone(),
                explicit_pin: false,
            });
            expected_prefix.push_str(&ch.current_text);
        } else if ch.col_start == pick_chunk.col_start {
            pins.push(PinnedChunkSpan {
                rel_start: ch.rel_start,
                rel_end: ch.rel_end,
                text: chosen_text.clone(),
                explicit_pin: true,
            });
            expected_prefix.push_str(&chosen_text);
            break;
        }
    }

    let t_re = Instant::now();
    let out_re = run_compose_with_extensions(
        &mk_req(true, pins),
        &cfg,
        false,
        &mut pack.model,
        &pack.lexicon,
        &pinyin,
        &pack.rules,
        &pack.policy,
        &empty_phrases,
        None,
        None,
        None,
        &mut lru,
        &mut sessions,
        t_re,
        &|| false,
    );
    let repredict_ms = t_re.elapsed().as_secs_f64() * 1000.0;
    let (hits1, misses1) = pack.model.dag_encoder_cache_stats();
    assert!(
        hits1 > hits0 && misses1 == misses0,
        "锁左刷右必须命中 Encoder 缓存 (before={hits0}/{misses0}, after={hits1}/{misses1})"
    );
    let mat_re = out_re.matrix.expect("重预测后仍须返回新矩阵");
    let full_re_text: String = mat_re
        .word_chunks
        .iter()
        .map(|c| c.current_text.as_str())
        .collect();
    assert!(
        full_re_text.starts_with(&expected_prefix),
        "锁左刷右左侧发生漂移: expected prefix={expected_prefix}, got={full_re_text}"
    );
    eprintln!(
        "real V2.1 matrix timings: cold={cold_ms:.2}ms, constrained_enc_hit={repredict_ms:.2}ms, top1={full_re_text}"
    );

    // 4. 极端词表外字符回退安全校验：绝不崩溃且完整保留锁定文本
    let oov_pins = vec![PinnedChunkSpan {
        rel_start: 0,
        rel_end: 2,
        text: "𠮷".into(),
        explicit_pin: true,
    }];
    let out_oov = run_compose_with_extensions(
        &mk_req(true, oov_pins),
        &cfg,
        false,
        &mut pack.model,
        &pack.lexicon,
        &pinyin,
        &pack.rules,
        &pack.policy,
        &empty_phrases,
        None,
        None,
        None,
        &mut lru,
        &mut sessions,
        Instant::now(),
        &|| false,
    );
    let mat_oov = out_oov.matrix.expect("OOV 回退也须返回完整矩阵");
    assert_eq!(mat_oov.word_chunks[0].current_text, "𠮷");
    assert!(mat_oov.word_chunks[0].pinned);
}

#[test]
fn matrix_partial_overlap_and_length_mismatch_pin_consistency() {
    let (lex, path) = demo_lexicon("pin_partial");
    let rules = LexiconRulesOverlay::default();
    let cfg = RuntimeConfig::default();
    let lex_q = LexiconQueryEngine::from_lexicon(&lex);

    // path: [0..2 wo, 2..6 qu, 6..10 zhao]
    let path0 = mk_path(&lex, &[("wo", 0, 2), ("qu", 2, 6), ("zhao", 6, 10)]);
    let hyps = vec![Hypothesis {
        text: "我去找".into(),
        score: -1.0,
        path_index: 0,
    }];
    // pin 0..4 部分覆盖 col 1 (2..6)，并故意传入字数不等的 text ("你好吗")
    let pins = vec![PinnedChunkSpan {
        rel_start: 0,
        rel_end: 4,
        text: "你好吗".into(),
        explicit_pin: true,
    }];
    let payload = build_compose_matrix(
        &MatrixBuildInput {
            hypotheses: &hyps,
            paths: &[path0],
            char_margins: &[0.2, 0.3, 0.9],
            seg_start: 0,
            pinned_spans: &pins,
            user_bitmap: 0,
            phonetic: None,
            manifest_syllables: &[],
            shuangpin_slot_syls: None,
        },
        lex_q,
        None,
        &rules,
        &cfg,
    );

    assert_eq!(payload.word_chunks.len(), 2);
    let c0 = &payload.word_chunks[0];
    assert!(c0.pinned);
    assert_eq!((c0.col_start, c0.col_end), (0, 2));
    // char_columns.pinned 必须与解析后的 pin_ranges 完全一致（含部分重叠列 col 1）
    assert!(payload.char_columns[0].pinned);
    assert!(payload.char_columns[1].pinned);
    assert!(!payload.char_columns[2].pinned);
    // pin.text 字数与列跨度不一致时，Row 0 词块文本须与 char_columns 保持一致
    let cols_text: String = payload.char_columns[c0.col_start..c0.col_end]
        .iter()
        .map(|c| c.current_char.as_str())
        .collect();
    assert_eq!(c0.current_text, cols_text);
    assert_eq!(c0.current_text, "我去");

    let _ = fs::remove_file(&path);
}

#[test]
fn matrix_shuangpin_apostrophe_absorbed_slot_lookup() {
    let (lex, path) = demo_lexicon("sp_apos");
    let rules = LexiconRulesOverlay::default();
    let cfg = RuntimeConfig::default();
    let lex_q = LexiconQueryEngine::from_lexicon(&lex);

    // 模拟双拼 "fn'zi"：前槽吸收分隔符 `'` 后 end 为 3 (0..3)
    let path0 = mk_path(&lex, &[("fan", 0, 3), ("zi", 3, 5)]);
    let hyps = vec![Hypothesis {
        text: "翻资".into(),
        score: -1.0,
        path_index: 0,
    }];
    let mut slot_map: HashMap<(usize, usize), Vec<String>> = HashMap::new();
    slot_map.insert((0, 3), vec!["fan".into(), "fang".into()]);

    let payload = build_compose_matrix(
        &MatrixBuildInput {
            hypotheses: &hyps,
            paths: &[path0],
            char_margins: &[0.2, 0.3],
            seg_start: 0,
            pinned_spans: &[],
            user_bitmap: 0,
            phonetic: None,
            manifest_syllables: &[],
            shuangpin_slot_syls: Some(&slot_map),
        },
        lex_q,
        None,
        &rules,
        &cfg,
    );
    assert!(payload.char_columns[0].alt_chars.contains(&"放".to_owned()));
    assert!(payload.char_columns[0].alt_chars.contains(&"房".to_owned()));

    let _ = fs::remove_file(&path);
}
