//! 二维多粒度词组修订矩阵构建器（仅在 `req.want_matrix == true` 时按需执行，常规单行打字零开销）。
//!
//! 职责：
//! 1. 由 Top-1 假说逐音节生成 `M` 个 `MatrixCharColumn`（融合其余 Beam 假说、自学习单字提示、
//!    双拼同槽多音节与 11-bit 模糊音并集的 OLEX 单字，严格排除 `current_char`）；
//! 2. 固定每个 `PinnedChunkSpan` 为独立词块，剩余未锁音节用 OLEX 词频 DP 划分为 `1..=4` 字自然词块
//!    `MatrixWordChunk`（多字词块收集最多 3 个不同于 `current_text` 的多字替换备选词）；
//! 3. 计算推荐初始游标落点 `initial_focus = (zone, col_idx, row_in_zone)`：优先落于最低
//!    `min_margin` 的未锁定词块的首个多字备选词（Zone 1），若无多字备选则落于该块最低 `margin`
//!    音节列的首个单字备选（Zone 2）。
//!
//! 许可证：GPL-3.0-or-later

use crate::{
    config::RuntimeConfig,
    engine::{
        lexicon::LexiconQueryEngine,
        pinyin::{FUZZY_MASK_11, ParsedSyllable, V21PhoneticIndex},
    },
    learning::{LearningIndex, types::unix_now_secs},
    package::rules::LexiconRulesOverlay,
    protocol::{
        ComposeMatrixPayload, Hypothesis, MatrixCharColumn, MatrixWordChunk, PinnedChunkSpan,
    },
};
use std::collections::{HashMap, HashSet};

/// 每个音节列在单字分裂区保留的最大替换备选单字数（供前端单列独立滚动）。
const MAX_ALT_CHARS_PER_COL: usize = 64;
/// 每个多字词块在词组备选区保留的最大替换备选词数。
const MAX_ALT_WORDS_PER_CHUNK: usize = 3;
/// OLEX 自然词块 DP 允许的最大词块字数。
const MAX_CHUNK_CHARS: usize = 4;
/// 缺乏逐字 margin 时使用的默认高置信度差值。
const DEFAULT_HIGH_MARGIN: f32 = 10.0;

/// 矩阵构建输入视图（全部引用，零热路径不必要拷贝）。
pub struct MatrixBuildInput<'a> {
    pub hypotheses: &'a [Hypothesis],
    pub paths: &'a [Vec<ParsedSyllable>],
    pub char_margins: &'a [f32],
    pub seg_start: usize,
    pub pinned_spans: &'a [PinnedChunkSpan],
    pub user_bitmap: u16,
    pub phonetic: Option<&'a V21PhoneticIndex>,
    pub manifest_syllables: &'a [String],
    /// 可选：按 `(rel_start, rel_end)` 记录双拼同一双键槽位对应的全部合法全拼音节。
    pub shuangpin_slot_syls: Option<&'a HashMap<(usize, usize), Vec<String>>>,
}

#[derive(Clone)]
struct SpanRange {
    col_start: usize,
    col_end: usize,
    pinned: bool,
    explicit_pin: bool,
    pin_text: Option<String>,
}

/// 将 `hypotheses[h_idx]` 与 `paths[h_idx]` 中每个音节片段对齐为 `(rel_start, rel_end, ch)`。
fn collect_hyp_segments<'a>(
    hyp: &'a Hypothesis,
    path: &'a [ParsedSyllable],
    seg_start: usize,
) -> Vec<(usize, usize, char, &'a ParsedSyllable)> {
    let chars: Vec<char> = hyp.text.chars().collect();
    let n = chars.len().min(path.len());
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let rs = path[i].start.saturating_sub(seg_start);
        let re = path[i].end.saturating_sub(seg_start);
        out.push((rs, re, chars[i], &path[i]));
    }
    out
}

/// 将单个音节展开为（主音节 + 双拼同槽音节 + 11-bit 模糊音）的去重词库音节 ID 集合。
#[allow(clippy::too_many_arguments)]
fn collect_column_lex_ids(
    primary: &ParsedSyllable,
    rel_span: (usize, usize),
    extra_beam_syls: &[&str],
    user_bitmap: u16,
    phonetic: Option<&V21PhoneticIndex>,
    manifest_syllables: &[String],
    model_id_of: Option<&HashMap<&str, usize>>,
    shuangpin_slot_syls: Option<&HashMap<(usize, usize), Vec<String>>>,
    lex: LexiconQueryEngine<'_>,
) -> Vec<u16> {
    let mut seen: HashSet<u16> = HashSet::new();
    let mut out: Vec<u16> = Vec::new();
    let mut seed_syls: Vec<&str> = Vec::new();

    if primary.lex_id != 0 && seen.insert(primary.lex_id) {
        out.push(primary.lex_id);
    }
    seed_syls.push(primary.pinyin.as_str());

    for &s in extra_beam_syls {
        seed_syls.push(s);
        if let Some(id) = lex.base().syllable_id(s)
            && id != 0
            && seen.insert(id)
        {
            out.push(id);
        }
    }

    if let Some(map) = shuangpin_slot_syls
        && let Some(slot_syls) = map.get(&rel_span)
    {
        for s in slot_syls {
            seed_syls.push(s.as_str());
            if let Some(id) = lex.base().syllable_id(s)
                && id != 0
                && seen.insert(id)
            {
                out.push(id);
            }
        }
    }

    let fuzzy_mask = user_bitmap & FUZZY_MASK_11;
    if fuzzy_mask != 0
        && let (Some(ph), Some(id_map)) = (phonetic, model_id_of)
    {
        for s in seed_syls {
            if let Some(&mid) = id_map.get(s) {
                for fid in ph.expand_fuzzy_syllables(mid, fuzzy_mask) {
                    if let Some(fsyl) = manifest_syllables.get(fid)
                        && let Some(lid) = lex.base().syllable_id(fsyl)
                        && lid != 0
                        && seen.insert(lid)
                    {
                        out.push(lid);
                    }
                }
            }
        }
    }

    out
}

#[inline]
fn display_text(text: &str, cfg: &RuntimeConfig, lex: LexiconQueryEngine<'_>) -> String {
    if cfg.traditional_chinese {
        lex.convert_s2t(text, 0)
    } else {
        text.to_owned()
    }
}

/// 将 `pinned_spans` 映射为不重叠、有序的列区间列表（严格对齐 `rel_start..rel_end` 字节边界）。
fn map_pins_to_columns(
    cols: &[MatrixCharColumn],
    pinned_spans: &[PinnedChunkSpan],
) -> Vec<SpanRange> {
    let mut cleaned: Vec<&PinnedChunkSpan> = pinned_spans
        .iter()
        .filter(|p| !p.text.is_empty() && p.rel_start < p.rel_end)
        .collect();
    cleaned.sort_by_key(|p| (p.rel_start, p.rel_end, !p.explicit_pin));

    let mut out: Vec<SpanRange> = Vec::new();
    for pin in cleaned {
        let Some(cs) = cols
            .iter()
            .position(|c| c.rel_start == pin.rel_start)
            .or_else(|| cols.iter().position(|c| c.rel_end > pin.rel_start && c.rel_start < pin.rel_end))
        else {
            continue;
        };
        let Some(ce_inclusive) = cols
            .iter()
            .rposition(|c| c.rel_end == pin.rel_end)
            .or_else(|| cols.iter().rposition(|c| c.rel_start < pin.rel_end && c.rel_end > pin.rel_start))
        else {
            continue;
        };
        if ce_inclusive < cs {
            continue;
        }
        let ce = ce_inclusive + 1;
        if let Some(last) = out.last_mut() {
            if cs == last.col_start && ce == last.col_end {
                if pin.explicit_pin || !last.explicit_pin {
                    last.explicit_pin = pin.explicit_pin;
                    last.pin_text = Some(pin.text.clone());
                }
                continue;
            }
            if cs < last.col_end {
                continue;
            }
        }
        out.push(SpanRange {
            col_start: cs,
            col_end: ce,
            pinned: true,
            explicit_pin: pin.explicit_pin,
            pin_text: Some(pin.text.clone()),
        });
    }
    out
}

/// 在未锁定区间 `[gap_s..gap_e)` 上用 OLEX 词频 DP 划分 `1..=4` 字自然词块。
fn partition_gap_by_lexicon_dp(
    gap_s: usize,
    gap_e: usize,
    path0: &[ParsedSyllable],
    chars0: &[char],
    lex: LexiconQueryEngine<'_>,
    learning: Option<&LearningIndex>,
    now_ts: i64,
) -> Vec<SpanRange> {
    let n = gap_e.saturating_sub(gap_s);
    if n == 0 {
        return Vec::new();
    }
    let mut dp = vec![f64::NEG_INFINITY; n + 1];
    let mut back = vec![1usize; n + 1];
    dp[0] = 0.0;

    for i in 0..n {
        if !dp[i].is_finite() {
            continue;
        }
        let max_len = MAX_CHUNK_CHARS.min(n - i);
        for len in 1..=max_len {
            let cs = gap_s + i;
            let ce = cs + len;
            let step_score = if len == 1 {
                let lid = path0[cs].lex_id;
                let base = if lid != 0 {
                    lex.top_single_log_prob(lid).unwrap_or(-12.0)
                } else {
                    -12.0
                };
                base - 0.5
            } else {
                let ids: Vec<u16> = path0[cs..ce].iter().map(|s| s.lex_id).collect();
                let word: String = chars0[cs..ce].iter().collect();
                let in_lex = ids.iter().all(|&id| id != 0) && lex.has_phrase(&ids, &word);
                let in_learning = learning.is_some_and(|idx| {
                    let key = path0[cs..ce]
                        .iter()
                        .map(|s| s.pinyin.as_str())
                        .collect::<Vec<_>>()
                        .join(" ");
                    idx.lookup_exact_active(&key, now_ts)
                        .iter()
                        .any(|r| r.word == word)
                });
                if !in_lex && !in_learning {
                    continue;
                }
                let base = if in_lex {
                    lex.top_phrase_log_prob(&ids).unwrap_or(-9.0)
                } else {
                    -8.0
                };
                // 对真实命中的多字词给予温和长度奖励，保持成语/常见词组完整成块
                base + 2.2 * (len as f64 - 1.0) + if in_learning { 1.5 } else { 0.0 }
            };
            let cand = dp[i] + step_score;
            if cand > dp[i + len] {
                dp[i + len] = cand;
                back[i + len] = len;
            }
        }
    }

    let mut rev = Vec::new();
    let mut cur = n;
    while cur > 0 {
        let len = back[cur].max(1).min(cur);
        let cs = gap_s + (cur - len);
        let ce = gap_s + cur;
        rev.push(SpanRange {
            col_start: cs,
            col_end: ce,
            pinned: false,
            explicit_pin: false,
            pin_text: None,
        });
        cur -= len;
    }
    rev.reverse();
    rev
}

/// 生成二维多粒度修订矩阵载荷。
pub fn build_compose_matrix(
    input: &MatrixBuildInput<'_>,
    lex: LexiconQueryEngine<'_>,
    learning: Option<&LearningIndex>,
    rules: &LexiconRulesOverlay,
    cfg: &RuntimeConfig,
) -> ComposeMatrixPayload {
    let (Some(hyp0), Some(path0)) = (input.hypotheses.first(), input.paths.first()) else {
        return ComposeMatrixPayload::default();
    };
    let chars0: Vec<char> = hyp0.text.chars().collect();
    let m = chars0.len().min(path0.len());
    if m == 0 {
        return ComposeMatrixPayload::default();
    }

    let now_ts = unix_now_secs();
    let model_id_of: Option<HashMap<&str, usize>> =
        if (input.user_bitmap & FUZZY_MASK_11) != 0 && input.phonetic.is_some() {
            Some(
                input
                    .manifest_syllables
                    .iter()
                    .enumerate()
                    .map(|(i, s)| (s.as_str(), i))
                    .collect(),
            )
        } else {
            None
        };
    let other_hyps: Vec<Vec<(usize, usize, char, &ParsedSyllable)>> = input
        .hypotheses
        .iter()
        .zip(input.paths.iter())
        .skip(1)
        .map(|(h, p)| collect_hyp_segments(h, p, input.seg_start))
        .collect();

    // 1. 构造 M 个音节窄列及每个单字列的去重替换备选单字
    let mut char_columns: Vec<MatrixCharColumn> = Vec::with_capacity(m);
    for col_idx in 0..m {
        let seg = &path0[col_idx];
        let rel_start = seg.start.saturating_sub(input.seg_start);
        let rel_end = seg.end.saturating_sub(input.seg_start);
        let cur_raw = chars0[col_idx].to_string();
        let cur_disp = display_text(&cur_raw, cfg, lex);
        let margin = input
            .char_margins
            .get(col_idx)
            .copied()
            .filter(|v| v.is_finite())
            .unwrap_or(DEFAULT_HIGH_MARGIN);
        let pinned = false;

        let mut alt_chars: Vec<String> = Vec::with_capacity(16);
        let mut seen_disp: HashSet<String> = HashSet::new();
        seen_disp.insert(cur_disp.clone());
        let mut extra_beam_syls: Vec<&str> = Vec::new();

        // 1a. 其余 Beam 假说在完全一致的字节区间上的不同单字（保留神经上下文排序）
        for oh in &other_hyps {
            for &(rs, re, ch, oseg) in oh {
                if rs == rel_start && re == rel_end {
                    extra_beam_syls.push(oseg.pinyin.as_str());
                    let cand_raw = ch.to_string();
                    let cand_disp = display_text(&cand_raw, cfg, lex);
                    if cand_disp != cur_disp
                        && seen_disp.insert(cand_disp.clone())
                        && alt_chars.len() < MAX_ALT_CHARS_PER_COL
                    {
                        alt_chars.push(cand_disp);
                    }
                }
            }
        }

        // 1b. OLEX 单字并集（主音节 + Beam 备选音节 + 双拼同槽音节 + 11-bit 模糊音）
        let lex_ids = collect_column_lex_ids(
            seg,
            (rel_start, rel_end),
            &extra_beam_syls,
            input.user_bitmap,
            input.phonetic,
            input.manifest_syllables,
            model_id_of.as_ref(),
            input.shuangpin_slot_syls,
            lex,
        );
        let mut olex_hits: Vec<(f64, String)> = Vec::new();
        for lid in lex_ids {
            let syl_str = lex.syllable_str(lid).to_owned();
            for entry in lex.query_single_chars(lid, MAX_ALT_CHARS_PER_COL) {
                if !rules.is_blocked(std::slice::from_ref(&syl_str), &entry.text) {
                    olex_hits.push((entry.score, entry.text));
                }
            }
        }
        olex_hits.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        for (_, ch_raw) in olex_hits {
            let cand_disp = display_text(&ch_raw, cfg, lex);
            if cand_disp != cur_disp && seen_disp.insert(cand_disp.clone()) {
                alt_chars.push(cand_disp);
                if alt_chars.len() >= MAX_ALT_CHARS_PER_COL {
                    break;
                }
            }
        }

        char_columns.push(MatrixCharColumn {
            col_idx,
            rel_start,
            rel_end,
            current_char: cur_disp,
            margin,
            pinned,
            alt_chars,
        });
    }

    // 2. 固定锁定词块，并用 OLEX 词频 DP 划分剩余未锁区间为 1..=4 字自然词块
    let pin_ranges = map_pins_to_columns(&char_columns, input.pinned_spans);
    for pr in &pin_ranges {
        for col in &mut char_columns[pr.col_start..pr.col_end] {
            col.pinned = true;
        }
    }
    let mut chunk_ranges: Vec<SpanRange> = Vec::new();
    let mut cursor = 0usize;
    for pr in pin_ranges {
        if pr.col_start > cursor {
            chunk_ranges.extend(partition_gap_by_lexicon_dp(
                cursor,
                pr.col_start,
                path0,
                &chars0,
                lex,
                learning,
                now_ts,
            ));
        }
        cursor = pr.col_end;
        chunk_ranges.push(pr);
    }
    if cursor < m {
        chunk_ranges.extend(partition_gap_by_lexicon_dp(
            cursor, m, path0, &chars0, lex, learning, now_ts,
        ));
    }

    // 3. 为每个词块组装 current_text、min_margin 与最多 3 个不同于 current_text 的多字替换备选词
    let mut word_chunks: Vec<MatrixWordChunk> = Vec::with_capacity(chunk_ranges.len());
    for sr in chunk_ranges {
        let rel_start = char_columns[sr.col_start].rel_start;
        let rel_end = char_columns[sr.col_end - 1].rel_end;
        let cur_raw = match sr.pin_text {
            Some(pt) if pt.chars().count() == sr.col_end - sr.col_start => pt,
            _ => chars0[sr.col_start..sr.col_end].iter().collect(),
        };
        let cur_disp = display_text(&cur_raw, cfg, lex);
        let min_margin = char_columns[sr.col_start..sr.col_end]
            .iter()
            .map(|c| c.margin)
            .fold(DEFAULT_HIGH_MARGIN, f32::min);
        let chunk_len = sr.col_end - sr.col_start;
        let mut alt_words: Vec<String> = Vec::new();

        // 仅多字词块提供词组备选行；单字词块的替换项统一落在单字分裂区（避免跨区重复与确保 CharZone 落点）
        if chunk_len >= 2 {
            let mut seen_words: HashSet<String> = HashSet::new();
            seen_words.insert(cur_disp.clone());

            // 3a. 其余 Beam 假说覆盖同一 (rel_start, rel_end) 字节跨度的词形
            for oh in &other_hyps {
                let mut start_i = None;
                let mut end_i = None;
                for (idx, &(rs, re, _, _)) in oh.iter().enumerate() {
                    if rs == rel_start {
                        start_i = Some(idx);
                    }
                    if re == rel_end {
                        end_i = Some(idx + 1);
                        break;
                    }
                }
                if let (Some(si), Some(ei)) = (start_i, end_i)
                    && si < ei
                {
                    let w_raw: String = oh[si..ei].iter().map(|x| x.2).collect();
                    let w_disp = display_text(&w_raw, cfg, lex);
                    if w_disp != cur_disp
                        && seen_words.insert(w_disp.clone())
                        && alt_words.len() < MAX_ALT_WORDS_PER_CHUNK
                    {
                        alt_words.push(w_disp);
                    }
                }
            }

            // 3b. 自学习活跃词条
            let chunk_syls: Vec<String> = path0[sr.col_start..sr.col_end]
                .iter()
                .map(|s| s.pinyin.clone())
                .collect();
            if alt_words.len() < MAX_ALT_WORDS_PER_CHUNK
                && let Some(idx) = learning
            {
                let pinyin_key = chunk_syls.join(" ");
                for rec in idx.lookup_exact_active(&pinyin_key, now_ts) {
                    let w_disp = display_text(&rec.word, cfg, lex);
                    if w_disp != cur_disp && seen_words.insert(w_disp.clone()) {
                        alt_words.push(w_disp);
                        if alt_words.len() >= MAX_ALT_WORDS_PER_CHUNK {
                            break;
                        }
                    }
                }
            }

            // 3c. OLEX 多字词库（按权重降序；若仍不足 3 项且存在双拼同槽/模糊音则做有界扩展）
            if alt_words.len() < MAX_ALT_WORDS_PER_CHUNK {
                let primary_ids: Vec<u16> = path0[sr.col_start..sr.col_end]
                    .iter()
                    .map(|s| s.lex_id)
                    .collect();
                let mut olex_words: Vec<(u32, String)> = Vec::new();
                if primary_ids.iter().all(|&id| id != 0) {
                    for (entry, weight) in lex.query_phrases_with_weight(&primary_ids, 12) {
                        if !rules.is_blocked(&chunk_syls, &entry.text) {
                            olex_words.push((weight, entry.text));
                        }
                    }
                }

                // 若主音节链召回不足 3 个替换词，尝试受限单列模糊/双拼同槽替换（最多 8 个音节组合防膨胀）
                if olex_words.len() < 6
                    && (input.shuangpin_slot_syls.is_some()
                        || (input.user_bitmap & FUZZY_MASK_11) != 0)
                {
                    let mut combos_tried = 0usize;
                    'outer: for pos in 0..chunk_len {
                        let col_i = sr.col_start + pos;
                        let col_ids = collect_column_lex_ids(
                            &path0[col_i],
                            (char_columns[col_i].rel_start, char_columns[col_i].rel_end),
                            &[],
                            input.user_bitmap,
                            input.phonetic,
                            input.manifest_syllables,
                            model_id_of.as_ref(),
                            input.shuangpin_slot_syls,
                            lex,
                        );
                        for alt_lid in col_ids {
                            if alt_lid == primary_ids[pos] {
                                continue;
                            }
                            let mut var_ids = primary_ids.clone();
                            var_ids[pos] = alt_lid;
                            if var_ids.iter().all(|&id| id != 0) {
                                let var_syls: Vec<String> = var_ids
                                    .iter()
                                    .map(|&id| lex.syllable_str(id).to_owned())
                                    .collect();
                                for (entry, weight) in lex.query_phrases_with_weight(&var_ids, 4) {
                                    if !rules.is_blocked(&var_syls, &entry.text) {
                                        olex_words.push((weight, entry.text));
                                    }
                                }
                                combos_tried += 1;
                                if combos_tried >= 8 {
                                    break 'outer;
                                }
                            }
                        }
                    }
                }

                olex_words.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
                for (_, w_raw) in olex_words {
                    let w_disp = display_text(&w_raw, cfg, lex);
                    if w_disp != cur_disp && seen_words.insert(w_disp.clone()) {
                        alt_words.push(w_disp);
                        if alt_words.len() >= MAX_ALT_WORDS_PER_CHUNK {
                            break;
                        }
                    }
                }
            }
        }

        word_chunks.push(MatrixWordChunk {
            col_start: sr.col_start,
            col_end: sr.col_end,
            rel_start,
            rel_end,
            current_text: cur_disp,
            min_margin,
            pinned: sr.pinned,
            explicit_pin: sr.explicit_pin,
            alt_words,
        });
    }

    let word_row_count = word_chunks
        .iter()
        .map(|c| c.alt_words.len())
        .max()
        .unwrap_or(0)
        .min(MAX_ALT_WORDS_PER_CHUNK);

    // 4. 计算推荐初始游标落点：
    //    - 首次展开（无任何锁定跨度）：直达最低 min_margin 词块的首个多字备选词（Zone 1），否则该块最低 margin 单字列（Zone 2）；
    //    - 已锁定/重预测后或全部词块均已锁定：落于 HeaderRow0（Zone 0），确保用户看到整句已对后直接按 Space 安全上屏，不误选备选词。
    let initial_focus = if word_chunks.is_empty() {
        (0, 0, 0)
    } else {
        let lowest_unlocked = word_chunks
            .iter()
            .filter(|c| !c.pinned)
            .min_by(|a, b| {
                a.min_margin
                    .total_cmp(&b.min_margin)
                    .then_with(|| a.col_start.cmp(&b.col_start))
            });
        let has_pins = !input.pinned_spans.is_empty() || word_chunks.iter().any(|c| c.pinned);
        match lowest_unlocked {
            Some(target_chunk) if !has_pins => {
                if !target_chunk.alt_words.is_empty() {
                    (1u8, target_chunk.col_start, 0usize)
                } else {
                    let min_col = char_columns[target_chunk.col_start..target_chunk.col_end]
                        .iter()
                        .min_by(|a, b| {
                            a.margin
                                .total_cmp(&b.margin)
                                .then_with(|| a.col_idx.cmp(&b.col_idx))
                        })
                        .map(|c| c.col_idx)
                        .unwrap_or(target_chunk.col_start);
                    (2u8, min_col, 0usize)
                }
            }
            Some(target_chunk) => (0u8, target_chunk.col_start, 0usize),
            None => (0u8, word_chunks[0].col_start, 0usize),
        }
    };

    ComposeMatrixPayload {
        word_row_count,
        word_chunks,
        char_columns,
        initial_focus,
    }
}
