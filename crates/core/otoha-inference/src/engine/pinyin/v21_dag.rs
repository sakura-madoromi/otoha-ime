//! Otoha V2.1 拼音音系表、29 简拼前缀、12-bit 模糊音/1-edit 位图与 Syllable-Lattice DAG 构图器。
//!
//! 严格与上游 `otoha/v2_1/phonetics.py` 逐位对齐：
//! - 原始音节 ID：`0=<pad>`, `1=<unk>`, `2..base_n_syl-1` 为规范全拼音节；
//! - 29 个显式简拼前缀顺序追加在 `base_n_syl .. base_n_syl + 28`；
//! - 12-bit Bitmap：`bit 0..10` 为 11 组标准模糊音，`bit 11` 为全拼 1-edit 合法音节纠错（双拼恒为 0）；
//! - 节点边类型：`0=完整音节(EDGE_FULL)`, `1=简拼前缀(EDGE_ABBR)`, `2=非法串 1-edit 纠错边(EDGE_TYPO)`。
//!
//! 许可证：GPL-3.0-or-later

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// 29 个显式简拼前缀（a..z + zh/ch/sh）。
pub const ABBR_PREFIXES: [&str; 29] = [
    "a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m", "n", "o", "p", "q", "r",
    "s", "t", "u", "v", "w", "x", "y", "z", "zh", "ch", "sh",
];

/// 极罕见单/双字母叹词音节（推理期默认排除，避免劫持正常切分或简拼）。
pub const RARE_INTERJECTION_SYLS: [&str; 3] = ["m", "n", "ng"];

pub const EDGE_FULL: u8 = 0;
pub const EDGE_ABBR: u8 = 1;
pub const EDGE_TYPO: u8 = 2;
pub const NUM_EDGE_TYPES: usize = 3;

pub const BIT_Z_ZH: u32 = 0;
pub const BIT_C_CH: u32 = 1;
pub const BIT_S_SH: u32 = 2;
pub const BIT_L_N: u32 = 3;
pub const BIT_F_H: u32 = 4;
pub const BIT_R_L: u32 = 5;
pub const BIT_AN_ANG: u32 = 6;
pub const BIT_EN_ENG: u32 = 7;
pub const BIT_IN_ING: u32 = 8;
pub const BIT_IAN_IANG: u32 = 9;
pub const BIT_UAN_UANG: u32 = 10;
pub const BIT_TYPO_1EDIT: u32 = 11;
pub const NUM_BITMAP_BITS: usize = 12;
pub const FUZZY_MASK_11: u16 = (1u16 << 11) - 1;

const INITIAL_LIST: [&str; 23] = [
    "zh", "ch", "sh", "b", "p", "m", "f", "d", "t", "n", "l", "g", "k", "h", "j", "q", "x", "r",
    "z", "c", "s", "y", "w",
];

const INITIAL_FUZZY_PAIRS: [(u32, &str, &str); 6] = [
    (BIT_Z_ZH, "z", "zh"),
    (BIT_C_CH, "c", "ch"),
    (BIT_S_SH, "s", "sh"),
    (BIT_L_N, "l", "n"),
    (BIT_F_H, "f", "h"),
    (BIT_R_L, "r", "l"),
];

const FINAL_FUZZY_PAIRS: [(u32, &str, &str); 5] = [
    (BIT_AN_ANG, "an", "ang"),
    (BIT_EN_ENG, "en", "eng"),
    (BIT_IN_ING, "in", "ing"),
    (BIT_IAN_IANG, "ian", "iang"),
    (BIT_UAN_UANG, "uan", "uang"),
];

#[inline]
fn qwerty_neighbors(ch: u8) -> &'static [u8] {
    match ch {
        b'q' => b"wa",
        b'w' => b"qase",
        b'e' => b"wsdr",
        b'r' => b"edft",
        b't' => b"rfgy",
        b'y' => b"tghu",
        b'u' => b"yhji",
        b'i' => b"ujko",
        b'o' => b"iklp",
        b'p' => b"ol",
        b'a' => b"qwsz",
        b's' => b"qwedxza",
        b'd' => b"wersfcx",
        b'f' => b"ertdgvc",
        b'g' => b"rtyfhvb",
        b'h' => b"tyugjbn",
        b'j' => b"yuihknm",
        b'k' => b"uiojlm",
        b'l' => b"iopk",
        b'z' => b"asx",
        b'x' => b"zsdc",
        b'c' => b"xdfv",
        b'v' => b"cfgb",
        b'b' => b"vghn",
        b'n' => b"bhjm",
        b'm' => b"njk",
        _ => b"",
    }
}

/// 将标准全拼音节拆分为 `(声母, 韵母)`，零声母音节返回 `("", syllable)`（与 `phonetics.py` 严格一致）。
pub fn split_v21_initial_final(syllable: &str) -> (&str, &str) {
    for &ini in &INITIAL_LIST {
        if let Some(rest) = syllable.strip_prefix(ini)
            && !rest.is_empty()
        {
            return (ini, rest);
        }
    }
    ("", syllable)
}

#[inline]
fn is_rare_interjection(s: &str) -> bool {
    RARE_INTERJECTION_SYLS.contains(&s)
}

/// 推理期 DAG 构图命中的档位标签。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DagBuildTier {
    Full,
    TailAbbr,
    FullAbbr,
    Chain,
    DoublePinyin,
    DoublePinyinTailAbbr,
    None,
}

impl DagBuildTier {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::TailAbbr => "tail_abbr",
            Self::FullAbbr => "full_abbr",
            Self::Chain => "chain",
            Self::DoublePinyin => "double_pinyin",
            Self::DoublePinyinTailAbbr => "double_pinyin_tail_abbr",
            Self::None => "none",
        }
    }
}

/// 双拼输入拆分后的单个音节槽位（完整双键 `is_abbr=false` 或末尾奇数未完单键 `is_abbr=true`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DoublePinyinSlot {
    pub start: usize,
    pub end: usize,
    pub candidates: Vec<String>,
    pub is_abbr: bool,
}

/// 单个样本的剪枝后音节 DAG 扁平表示。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DagGraph {
    pub raw: String,
    pub node_ids: Vec<u16>,
    pub starts: Vec<u16>,
    pub ends: Vec<u16>,
    /// 可选的节点标准全拼跨度长度（供双拼模式向编码器 `span_len_emb` 提供训练一致的 1–6 字符跨度，
    /// 同时保持 `starts`/`ends` 为原始输入字节偏移不破坏预编辑与局部选字切分；为空时退回 `ends[i] - starts[i]`）。
    pub span_lens: Vec<u8>,
    pub edge_types: Vec<u8>,
    pub topo_depth: Vec<u16>,
    pub raw_len: usize,
    pub tier: DagBuildTier,
    /// 当前 DAG 是否已对全部模糊音节点完成同跨度并行展开（预算未截断时为 true）。
    pub fuzzy_parallel_expanded: bool,
}

impl DagGraph {
    #[inline]
    pub fn len(&self) -> usize {
        self.node_ids.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.node_ids.is_empty()
    }

    /// 返回节点 `idx` 喂给编码器 `span_len_emb` 的字符跨度（双拼优先取标准全拼长度，全拼/单链取 `ends - starts`）。
    #[inline]
    pub fn node_span_len(&self, idx: usize) -> usize {
        self.span_lens
            .get(idx)
            .map(|&v| v as usize)
            .unwrap_or_else(|| self.ends[idx].saturating_sub(self.starts[idx]) as usize)
    }
}

/// 单节点在给定 `user_bitmap` 与 `edge_type` 下的合法字列表与可选逐字 typo 惩罚表。
#[derive(Debug, Clone)]
pub struct ResolvedNodeLegal {
    pub token_ids: Vec<usize>,
    /// 若存在通过 1-edit 合法邻音扩入的额外候选字，与 `token_ids` 等长，正常/模糊字为 `0.0`，扩入邻音字为 `typo_penalty`。
    pub token_penalties: Option<Vec<f32>>,
}

/// V2.1 音系索引与确定性 DAG 构图器（随 V2.1 模型一次性构建并常驻只读）。
pub struct V21PhoneticIndex {
    pub base_n_syl: usize,
    pub abbr_start_id: usize,
    pub num_syllables: usize,
    pub syllables: Vec<String>,
    pub syl_to_id: HashMap<String, u16>,
    pub abbr_to_id: HashMap<String, u16>,
    pub active_abbr_prefixes: HashSet<String>,
    pub syl_initial_str: Vec<String>,
    pub syl_final_str: Vec<String>,
    pub syl_applicable_bits: Vec<i32>,
    pub legal_typo_neighbors: Vec<Vec<u16>>,
    pub invalid_1edit_to_syls: HashMap<String, Vec<u16>>,
    has_legal_chars: Vec<bool>,
}

impl V21PhoneticIndex {
    /// 基于清单 `syllables`、`base_n_syl` 与 `legal_by_id` 确定性构建全部音系索引表。
    pub fn build(syllables: &[String], base_n_syl: usize, legal_by_id: &[Vec<usize>]) -> Self {
        let num_syllables = syllables.len();
        let abbr_start_id = base_n_syl;
        let has_legal_chars: Vec<bool> = (0..num_syllables)
            .map(|sid| legal_by_id.get(sid).is_some_and(|v| !v.is_empty()))
            .collect();

        let mut syl_to_id = HashMap::with_capacity(base_n_syl);
        for (i, s) in syllables.iter().take(base_n_syl).enumerate() {
            syl_to_id.insert(s.clone(), i as u16);
        }

        let mut abbr_to_id = HashMap::with_capacity(ABBR_PREFIXES.len());
        let mut active_abbr_prefixes = HashSet::with_capacity(ABBR_PREFIXES.len());
        for (idx, &prefix) in ABBR_PREFIXES.iter().enumerate() {
            let aid = abbr_start_id + idx;
            if aid < num_syllables {
                abbr_to_id.insert(prefix.to_owned(), aid as u16);
                if has_legal_chars[aid] {
                    active_abbr_prefixes.insert(prefix.to_owned());
                }
            }
        }

        let mut syl_initial_str = vec![String::new(); num_syllables];
        let mut syl_final_str = vec![String::new(); num_syllables];
        for sid in 2..base_n_syl {
            let (ini, fin) = split_v21_initial_final(&syllables[sid]);
            syl_initial_str[sid] = ini.to_owned();
            syl_final_str[sid] = fin.to_owned();
        }

        // 1. 预计算 11 组模糊音静态适用掩码
        let mut applicable_bits = vec![0i32; num_syllables];
        for sid in 2..base_n_syl {
            let ini = syl_initial_str[sid].as_str();
            let fin = syl_final_str[sid].as_str();
            for &(bit, a, b) in &INITIAL_FUZZY_PAIRS {
                let other_ini = if ini == a {
                    Some(b)
                } else if ini == b {
                    Some(a)
                } else {
                    None
                };
                if let Some(oi) = other_ini {
                    let cand_str = format!("{oi}{fin}");
                    if let Some(&cid) = syl_to_id.get(&cand_str) {
                        let cu = cid as usize;
                        if cu != sid && has_legal_chars[cu] {
                            applicable_bits[sid] |= 1i32 << bit;
                        }
                    }
                }
            }
            for &(bit, a, b) in &FINAL_FUZZY_PAIRS {
                let other_fin = if fin == a {
                    Some(b)
                } else if fin == b {
                    Some(a)
                } else {
                    None
                };
                if let Some(of) = other_fin {
                    let cand_str = format!("{ini}{of}");
                    if let Some(&cid) = syl_to_id.get(&cand_str) {
                        let cu = cid as usize;
                        if cu != sid && has_legal_chars[cu] {
                            applicable_bits[sid] |= 1i32 << bit;
                        }
                    }
                }
            }
        }

        // 2. 预计算全拼 QWERTY 1-edit 合法音节邻域与非法串 O(1) 修复字典
        let valid_full_strs: HashSet<&str> = (2..base_n_syl)
            .filter(|&sid| has_legal_chars[sid] && syllables[sid].is_ascii())
            .map(|sid| syllables[sid].as_str())
            .collect();

        let mut sym_nb: Vec<BTreeSet<u16>> = vec![BTreeSet::new(); num_syllables];
        let mut invalid_map: HashMap<String, HashMap<u16, u8>> = HashMap::new();

        let mut add_invalid = |bad_s: String, target_sid: u16, tier: u8| {
            let blen = bad_s.len();
            if !(3..=7).contains(&blen) || valid_full_strs.contains(bad_s.as_str()) {
                return;
            }
            let entry = invalid_map.entry(bad_s).or_default();
            let slot = entry.entry(target_sid).or_insert(tier);
            if tier < *slot {
                *slot = tier;
            }
        };

        for sid in 2..base_n_syl {
            let s = &syllables[sid];
            if !s.is_ascii()
                || !s.bytes().all(|b| b.is_ascii_alphabetic())
                || !has_legal_chars[sid]
                || is_rare_interjection(s)
            {
                continue;
            }
            let bytes = s.as_bytes();
            let n = bytes.len();
            let has_initial = !syl_initial_str[sid].is_empty();

            // (a) 单字符删除
            if n >= 2 {
                for i in 0..n {
                    let mut cand = String::with_capacity(n - 1);
                    cand.push_str(&s[..i]);
                    cand.push_str(&s[i + 1..]);
                    if cand.is_empty() {
                        continue;
                    }
                    if let Some(&cid) = syl_to_id.get(&cand) {
                        let cu = cid as usize;
                        if cu != sid
                            && has_legal_chars[cu]
                            && !(i == 0 && has_initial)
                            && !is_rare_interjection(&cand)
                        {
                            sym_nb[sid].insert(cid);
                        }
                    } else if cand.len() >= 3 && !valid_full_strs.contains(cand.as_str()) {
                        add_invalid(cand, sid as u16, 0);
                    }
                }
            }
            // (b) QWERTY 物理邻键替换
            for (i, &ch) in bytes.iter().enumerate() {
                for &nb_ch in qwerty_neighbors(ch) {
                    let mut buf = bytes.to_vec();
                    buf[i] = nb_ch;
                    let cand = String::from_utf8(buf).unwrap();
                    if let Some(&cid) = syl_to_id.get(&cand) {
                        let cu = cid as usize;
                        if cu != sid && has_legal_chars[cu] && !is_rare_interjection(&cand) {
                            sym_nb[sid].insert(cid);
                        }
                    } else if cand.len() >= 3 && !valid_full_strs.contains(cand.as_str()) {
                        add_invalid(cand, sid as u16, 1);
                    }
                }
            }
            // (c) 相邻字母换位
            if n >= 2 {
                for i in 0..n - 1 {
                    if bytes[i] == bytes[i + 1] {
                        continue;
                    }
                    let mut buf = bytes.to_vec();
                    buf.swap(i, i + 1);
                    let cand = String::from_utf8(buf).unwrap();
                    if let Some(&cid) = syl_to_id.get(&cand) {
                        let cu = cid as usize;
                        if cu != sid && has_legal_chars[cu] && !is_rare_interjection(&cand) {
                            sym_nb[sid].insert(cid);
                        }
                    } else if cand.len() >= 3 && !valid_full_strs.contains(cand.as_str()) {
                        add_invalid(cand, sid as u16, 0);
                    }
                }
            }
            // (d) 单字母连击重复
            if n >= 2 {
                for i in 0..n {
                    let mut cand = String::with_capacity(n + 1);
                    cand.push_str(&s[..=i]);
                    cand.push(bytes[i] as char);
                    cand.push_str(&s[i + 1..]);
                    add_invalid(cand, sid as u16, 0);
                }
            }
            // (d2) 相邻键误插（len >= 3）
            if n >= 3 {
                for (i, &ch) in bytes.iter().enumerate() {
                    for &nb_ch in qwerty_neighbors(ch) {
                        let mut c1 = String::with_capacity(n + 1);
                        c1.push_str(&s[..i]);
                        c1.push(nb_ch as char);
                        c1.push_str(&s[i..]);
                        add_invalid(c1, sid as u16, 2);

                        let mut c2 = String::with_capacity(n + 1);
                        c2.push_str(&s[..=i]);
                        c2.push(nb_ch as char);
                        c2.push_str(&s[i + 1..]);
                        add_invalid(c2, sid as u16, 2);
                    }
                }
            }
            // (e) 末尾追加 g/n
            for extra in ['g', 'n'] {
                let mut cand = String::with_capacity(n + 1);
                cand.push_str(s);
                cand.push(extra);
                if let Some(&cid) = syl_to_id.get(&cand) {
                    let cu = cid as usize;
                    if cu != sid && has_legal_chars[cu] && !is_rare_interjection(&cand) {
                        sym_nb[sid].insert(cid);
                    }
                }
            }
        }

        // 合法邻音对称化
        let snapshot: Vec<Vec<u16>> = sym_nb.iter().map(|s| s.iter().copied().collect()).collect();
        for (sid, nbs) in snapshot.iter().enumerate().take(base_n_syl).skip(2) {
            for &nb in nbs {
                sym_nb[nb as usize].insert(sid as u16);
            }
        }
        let mut legal_typo_neighbors = vec![Vec::new(); num_syllables];
        for sid in 2..base_n_syl {
            if !sym_nb[sid].is_empty() {
                legal_typo_neighbors[sid] = sym_nb[sid].iter().copied().collect();
                applicable_bits[sid] |= 1i32 << BIT_TYPO_1EDIT;
            }
        }

        let mut invalid_1edit_to_syls = HashMap::with_capacity(invalid_map.len());
        for (bad_s, vs) in invalid_map {
            if !(3..=7).contains(&bad_s.len()) {
                continue;
            }
            let mut items: Vec<(u8, isize, u16)> = vs
                .into_iter()
                .map(|(sid, tier)| {
                    let n_chars = legal_by_id.get(sid as usize).map_or(0, Vec::len) as isize;
                    (tier, -n_chars, sid)
                })
                .collect();
            items.sort_unstable();
            items.truncate(4);
            invalid_1edit_to_syls.insert(bad_s, items.into_iter().map(|x| x.2).collect());
        }

        Self {
            base_n_syl,
            abbr_start_id,
            num_syllables,
            syllables: syllables.to_vec(),
            syl_to_id,
            abbr_to_id,
            active_abbr_prefixes,
            syl_initial_str,
            syl_final_str,
            syl_applicable_bits: applicable_bits,
            legal_typo_neighbors,
            invalid_1edit_to_syls,
            has_legal_chars,
        }
    }

    #[inline]
    pub fn is_abbr_id(&self, syl_id: usize) -> bool {
        syl_id >= self.abbr_start_id && syl_id < self.num_syllables
    }

    #[inline]
    pub fn abbr_prefix(&self, syl_id: usize) -> Option<&str> {
        if self.is_abbr_id(syl_id) {
            ABBR_PREFIXES.get(syl_id - self.abbr_start_id).copied()
        } else {
            None
        }
    }

    #[inline]
    pub fn is_typo_expansion_allowed(&self, syl_id: usize, edge_type: u8) -> bool {
        edge_type != EDGE_TYPO && (2..self.base_n_syl).contains(&syl_id)
    }

    /// 按 11-bit 模糊音位图展开全部合法等价音节（含声母×韵母笛卡尔积）。
    pub fn expand_fuzzy_syllables(&self, syl_id: usize, fuzzy_bitmap: u16) -> Vec<usize> {
        let mask11 = fuzzy_bitmap & FUZZY_MASK_11;
        if mask11 == 0 || !(2..self.base_n_syl).contains(&syl_id) {
            return vec![syl_id];
        }
        let ini = self.syl_initial_str[syl_id].as_str();
        let fin = self.syl_final_str[syl_id].as_str();
        let mut inis: Vec<&str> = vec![ini];
        let mut fins: Vec<&str> = vec![fin];
        for &(bit, a, b) in &INITIAL_FUZZY_PAIRS {
            if ((mask11 >> bit) & 1) != 0 {
                if ini == a && !inis.contains(&b) {
                    inis.push(b);
                } else if ini == b && !inis.contains(&a) {
                    inis.push(a);
                }
            }
        }
        for &(bit, a, b) in &FINAL_FUZZY_PAIRS {
            if ((mask11 >> bit) & 1) != 0 {
                if fin == a && !fins.contains(&b) {
                    fins.push(b);
                } else if fin == b && !fins.contains(&a) {
                    fins.push(a);
                }
            }
        }
        let mut out = vec![syl_id];
        for &i_str in &inis {
            for &f_str in &fins {
                let cand = format!("{i_str}{f_str}");
                if let Some(&cid) = self.syl_to_id.get(&cand) {
                    let cu = cid as usize;
                    if self.has_legal_chars[cu] && !out.contains(&cu) {
                        out.push(cu);
                    }
                }
            }
        }
        out
    }

    /// 解析单个 DAG 节点的合法汉字集合及逐字 typo 惩罚（严格阻止 `EDGE_TYPO` 二次 2-edit 跳变）。
    pub fn resolve_node_legal(
        &self,
        syl_id: usize,
        edge_type: u8,
        user_bitmap: u16,
        legal_by_id: &[Vec<usize>],
        typo_logit_penalty: f32,
    ) -> ResolvedNodeLegal {
        let exp_syls = self.expand_fuzzy_syllables(syl_id, user_bitmap);
        let mut exact_set: BTreeSet<usize> = BTreeSet::new();
        for es in exp_syls {
            if let Some(cs) = legal_by_id.get(es) {
                for &tid in cs {
                    exact_set.insert(tid);
                }
            }
        }
        let typo_on = ((user_bitmap >> BIT_TYPO_1EDIT) & 1) != 0
            && self.is_typo_expansion_allowed(syl_id, edge_type);
        if !typo_on || self.legal_typo_neighbors[syl_id].is_empty() {
            return ResolvedNodeLegal {
                token_ids: exact_set.into_iter().collect(),
                token_penalties: None,
            };
        }

        let mut extra_set: BTreeSet<usize> = BTreeSet::new();
        for &nb in &self.legal_typo_neighbors[syl_id] {
            if let Some(cs) = legal_by_id.get(nb as usize) {
                for &tid in cs {
                    if !exact_set.contains(&tid) {
                        extra_set.insert(tid);
                    }
                }
            }
        }
        if extra_set.is_empty() {
            return ResolvedNodeLegal {
                token_ids: exact_set.into_iter().collect(),
                token_penalties: None,
            };
        }

        let mut token_ids = Vec::with_capacity(exact_set.len() + extra_set.len());
        let mut token_penalties = Vec::with_capacity(exact_set.len() + extra_set.len());
        // 与 PyTorch `legal_mask.nonzero()` 一致：按 token_id 升序排列，同时精确对齐逐字惩罚
        let mut exact_it = exact_set.into_iter().peekable();
        let mut extra_it = extra_set.into_iter().peekable();
        loop {
            match (exact_it.peek().copied(), extra_it.peek().copied()) {
                (Some(a), Some(b)) => {
                    if a <= b {
                        token_ids.push(a);
                        token_penalties.push(0.0);
                        exact_it.next();
                    } else {
                        token_ids.push(b);
                        token_penalties.push(typo_logit_penalty);
                        extra_it.next();
                    }
                }
                (Some(a), None) => {
                    token_ids.push(a);
                    token_penalties.push(0.0);
                    exact_it.next();
                }
                (None, Some(b)) => {
                    token_ids.push(b);
                    token_penalties.push(typo_logit_penalty);
                    extra_it.next();
                }
                (None, None) => break,
            }
        }
        ResolvedNodeLegal {
            token_ids,
            token_penalties: Some(token_penalties),
        }
    }

    /// 构造无分叉单链 DAG（标准评测 `infer` 与无歧义音节串专用，拓扑深度严格为 `0..L-1`）。
    pub fn build_chain_dag(&self, syl_ids: &[u16]) -> DagGraph {
        let n = syl_ids.len();
        let mut starts = Vec::with_capacity(n);
        let mut ends = Vec::with_capacity(n);
        let mut edge_types = Vec::with_capacity(n);
        let mut topo_depth = Vec::with_capacity(n);
        let mut raw = String::new();
        let mut cursor = 0usize;
        for (i, &sid) in syl_ids.iter().enumerate() {
            let su = sid as usize;
            let (seg, et) = if let Some(pref) = self.abbr_prefix(su) {
                (pref, EDGE_ABBR)
            } else if (2..self.base_n_syl).contains(&su) {
                (self.syllables[su].as_str(), EDGE_FULL)
            } else {
                ("a", EDGE_FULL)
            };
            raw.push_str(seg);
            starts.push(cursor as u16);
            cursor += seg.len();
            ends.push(cursor as u16);
            edge_types.push(et);
            topo_depth.push(i as u16);
        }
        DagGraph {
            raw,
            node_ids: syl_ids.to_vec(),
            starts,
            ends,
            span_lens: Vec::new(),
            edge_types,
            topo_depth,
            raw_len: cursor,
            tier: DagBuildTier::Chain,
            fuzzy_parallel_expanded: false,
        }
    }

    /// 由双拼逐槽候选音节直接构造音节 DAG：
    /// - 完整双键槽并联对应 `EDGE_FULL` 边（单码退化为单链，重码自动并联）；
    /// - 末尾奇数未完单键槽（`is_abbr=true`）映射为对应 `EDGE_ABBR` 简拼前缀边（如小鹤 `v/i/u -> zh/ch/sh`、`a -> a`）。
    pub fn build_double_pinyin_dag(
        &self,
        raw: &str,
        slots: &[DoublePinyinSlot],
    ) -> Option<DagGraph> {
        if slots.is_empty() {
            return None;
        }
        let mut node_ids = Vec::with_capacity(slots.len() + 4);
        let mut starts = Vec::with_capacity(slots.len() + 4);
        let mut ends = Vec::with_capacity(slots.len() + 4);
        let mut span_lens = Vec::with_capacity(slots.len() + 4);
        let mut edge_types = Vec::with_capacity(slots.len() + 4);
        let mut topo_depth = Vec::with_capacity(slots.len() + 4);
        let mut max_end = 0usize;
        let mut has_tail_abbr = false;
        for (depth, slot) in slots.iter().enumerate() {
            let mut added_here = 0usize;
            if slot.is_abbr {
                has_tail_abbr = true;
                for pref in &slot.candidates {
                    if let Some(&sid) = self.abbr_to_id.get(pref)
                        && self.has_legal_chars[sid as usize]
                    {
                        node_ids.push(sid);
                        starts.push(slot.start as u16);
                        ends.push(slot.end as u16);
                        span_lens.push(pref.len().clamp(1, 7) as u8);
                        edge_types.push(EDGE_ABBR);
                        topo_depth.push(depth as u16);
                        added_here += 1;
                    }
                }
            } else {
                for syl in &slot.candidates {
                    if let Some(&sid) = self.syl_to_id.get(syl)
                        && (2..self.base_n_syl).contains(&(sid as usize))
                        && self.has_legal_chars[sid as usize]
                    {
                        node_ids.push(sid);
                        starts.push(slot.start as u16);
                        ends.push(slot.end as u16);
                        span_lens.push(syl.len().clamp(1, 7) as u8);
                        edge_types.push(EDGE_FULL);
                        topo_depth.push(depth as u16);
                        added_here += 1;
                    }
                }
            }
            if added_here == 0 {
                return None;
            }
            max_end = max_end.max(slot.end);
        }
        // 双拼槽可能含分隔符 `'`，需让前一槽的 end 对齐到下一槽的 start 以保证 DAG 邻接连通
        // 统一将相邻槽之间的显式 `'` 吸收到前槽的 end 中（与全拼 `skip_apos` 语义一致）
        let slot_starts: Vec<u16> = slots.iter().map(|s| s.start as u16).collect();
        for idx in 0..node_ids.len() {
            let d = topo_depth[idx] as usize;
            if d + 1 < slot_starts.len() {
                ends[idx] = slot_starts[d + 1];
            } else {
                ends[idx] = max_end as u16;
            }
        }
        Some(DagGraph {
            raw: raw.to_owned(),
            node_ids,
            starts,
            ends,
            span_lens,
            edge_types,
            topo_depth,
            raw_len: max_end,
            tier: if has_tail_abbr {
                DagBuildTier::DoublePinyinTailAbbr
            } else {
                DagBuildTier::DoublePinyin
            },
            fuzzy_parallel_expanded: false,
        })
    }

    /// 在同 `[start, end)` 跨度上为 `EDGE_FULL` 节点展开 11-bit 模糊音并行等价边（与 Python `expand_dag_fuzzy_parallel` 严格一致）。
    ///
    /// 按“单轴翻转优先、双轴笛卡尔积次之”的确定性顺序在 `max_nodes` 预算内追加并行节点；
    /// 全部追加成功时将 `dag.fuzzy_parallel_expanded = true`（解码器可对每节点使用精确合法字集），
    /// 触顶截断时保持 `false` 退回并集合法字集。
    pub fn expand_dag_fuzzy_parallel(
        &self,
        dag: DagGraph,
        fuzzy_bitmap: u16,
        max_nodes: usize,
    ) -> DagGraph {
        let mask11 = fuzzy_bitmap & FUZZY_MASK_11;
        let n_base = dag.len();
        if mask11 == 0 || n_base == 0 {
            return dag;
        }
        let max_cap = max_nodes.max(n_base);
        let has_span_lens = dag.span_lens.len() == n_base;

        #[derive(Clone, Copy)]
        struct NodeRec {
            start: u16,
            end: u16,
            sid: u16,
            edge_type: u8,
            topo_depth: u16,
            span_len: u8,
        }

        let mut nodes: Vec<NodeRec> = Vec::with_capacity(max_cap.min(n_base * 2 + 8));
        let mut seen: HashSet<(u16, u16, u16, u8)> = HashSet::with_capacity(max_cap.min(n_base * 2 + 8));
        for i in 0..n_base {
            let rec = NodeRec {
                start: dag.starts[i],
                end: dag.ends[i],
                sid: dag.node_ids[i],
                edge_type: dag.edge_types[i],
                topo_depth: dag.topo_depth[i],
                span_len: if has_span_lens { dag.span_lens[i] } else { 0 },
            };
            seen.insert((rec.start, rec.end, rec.sid, rec.edge_type));
            nodes.push(rec);
        }

        let mut pass1: Vec<NodeRec> = Vec::new();
        let mut pass2: Vec<NodeRec> = Vec::new();
        let mut cand_seen = seen.clone();
        for base in nodes.iter().copied().take(n_base) {
            let sid = base.sid as usize;
            if base.edge_type != EDGE_FULL || !(2..self.base_n_syl).contains(&sid) {
                continue;
            }
            let ini0 = self.syl_initial_str[sid].as_str();
            let fin0 = self.syl_final_str[sid].as_str();
            for es in self.expand_fuzzy_syllables(sid, mask11) {
                if es == sid {
                    continue;
                }
                let es_u16 = es as u16;
                let key = (base.start, base.end, es_u16, EDGE_FULL);
                if !cand_seen.insert(key) {
                    continue;
                }
                let span_len = if has_span_lens {
                    self.syllables[es].len().min(7) as u8
                } else {
                    0
                };
                let rec = NodeRec {
                    start: base.start,
                    end: base.end,
                    sid: es_u16,
                    edge_type: EDGE_FULL,
                    topo_depth: base.topo_depth,
                    span_len,
                };
                if self.syl_initial_str[es].as_str() == ini0
                    || self.syl_final_str[es].as_str() == fin0
                {
                    pass1.push(rec);
                } else {
                    pass2.push(rec);
                }
            }
        }

        let mut fully_expanded = true;
        for rec in pass1.into_iter().chain(pass2) {
            if nodes.len() >= max_cap {
                fully_expanded = false;
                break;
            }
            nodes.push(rec);
        }

        nodes.sort_by_key(|r| (r.start, r.end, r.edge_type, r.sid));
        let mut node_ids = Vec::with_capacity(nodes.len());
        let mut starts = Vec::with_capacity(nodes.len());
        let mut ends = Vec::with_capacity(nodes.len());
        let mut span_lens = if has_span_lens {
            Vec::with_capacity(nodes.len())
        } else {
            Vec::new()
        };
        let mut edge_types = Vec::with_capacity(nodes.len());
        let mut topo_depth = Vec::with_capacity(nodes.len());
        for r in nodes {
            node_ids.push(r.sid);
            starts.push(r.start);
            ends.push(r.end);
            if has_span_lens {
                span_lens.push(r.span_len);
            }
            edge_types.push(r.edge_type);
            topo_depth.push(r.topo_depth);
        }

        DagGraph {
            raw: dag.raw,
            node_ids,
            starts,
            ends,
            span_lens,
            edge_types,
            topo_depth,
            raw_len: dag.raw_len,
            tier: dag.tier,
            fuzzy_parallel_expanded: fully_expanded,
        }
    }

    /// 从原始全拼/混拼字符串确定性构造剪枝后的音节 DAG（与 `V21PhoneticVocab.build_syllable_dag` 逐位一致）。
    pub fn build_syllable_dag(
        &self,
        raw: &str,
        allow_abbr: bool,
        allow_tail_abbr: bool,
        allow_typo_1edit: bool,
        max_nodes: usize,
        exclude_rare_interjections: bool,
    ) -> Option<DagGraph> {
        let raw_low = raw.to_ascii_lowercase();
        let clean = raw_low.trim();
        let n = clean.len();
        if n == 0 || !clean.is_ascii() {
            return None;
        }
        let bytes = clean.as_bytes();
        let skip_apos = |mut p: usize| -> usize {
            while p < n && bytes[p] == b'\'' {
                p += 1;
            }
            p
        };
        let start0 = skip_apos(0);
        if start0 >= n {
            return None;
        }

        // Edge tuple: (start, end, syl_id, edge_type)
        type Edge = (usize, usize, u16, u8);
        let mut edge_set: HashSet<Edge> = HashSet::new();

        let mut pos = start0;
        while pos < n {
            if bytes[pos] == b'\'' {
                pos += 1;
                continue;
            }
            let max_end = (pos + 6).min(n);
            for end in (pos + 1..=max_end).rev() {
                let seg = &clean[pos..end];
                if seg.as_bytes().contains(&b'\'') {
                    continue;
                }
                if exclude_rare_interjections && is_rare_interjection(seg) {
                    continue;
                }
                if let Some(&sid) = self.syl_to_id.get(seg)
                    && sid >= 2
                    && self.has_legal_chars[sid as usize]
                {
                    edge_set.insert((pos, skip_apos(end), sid, EDGE_FULL));
                }
            }

            if allow_abbr {
                let ch1 = &clean[pos..pos + 1];
                if self.active_abbr_prefixes.contains(ch1)
                    && let Some(&aid) = self.abbr_to_id.get(ch1)
                {
                    edge_set.insert((pos, skip_apos(pos + 1), aid, EDGE_ABBR));
                }
                if pos + 2 <= n {
                    let ch2 = &clean[pos..pos + 2];
                    if matches!(ch2, "zh" | "ch" | "sh")
                        && self.active_abbr_prefixes.contains(ch2)
                        && let Some(&aid) = self.abbr_to_id.get(ch2)
                    {
                        edge_set.insert((pos, skip_apos(pos + 2), aid, EDGE_ABBR));
                    }
                }
            }

            if allow_typo_1edit {
                let max_t_end = (pos + 7).min(n);
                for end in (pos + 3)..=max_t_end {
                    let seg = &clean[pos..end];
                    if seg.as_bytes().contains(&b'\'') || self.syl_to_id.contains_key(seg) {
                        continue;
                    }
                    if let Some(cands) = self.invalid_1edit_to_syls.get(seg) {
                        let e_norm = skip_apos(end);
                        for &csid in cands {
                            edge_set.insert((pos, e_norm, csid, EDGE_TYPO));
                        }
                    }
                }
            }
            pos += 1;
        }

        // 按需启用半截尾音：仅当非简拼边无法到达句尾 n 时补充末 1–2 字符尾音简拼边
        if !allow_abbr && allow_tail_abbr {
            let mut by_s_pre: Vec<Vec<usize>> = vec![Vec::new(); n + 1];
            for &(s, e, _, _) in &edge_set {
                by_s_pre[s].push(e);
            }
            let mut reach = vec![false; n + 1];
            reach[start0] = true;
            for p in start0..n {
                if reach[p] {
                    for &e_norm in &by_s_pre[p] {
                        reach[e_norm] = true;
                    }
                }
            }
            if !reach[n] {
                let mut tail_n = n;
                while tail_n > start0 && bytes[tail_n - 1] == b'\'' {
                    tail_n -= 1;
                }
                if tail_n > start0 {
                    let ch1 = &clean[tail_n - 1..tail_n];
                    if self.active_abbr_prefixes.contains(ch1)
                        && let Some(&aid) = self.abbr_to_id.get(ch1)
                    {
                        edge_set.insert((tail_n - 1, n, aid, EDGE_ABBR));
                    }
                }
                if tail_n >= start0 + 2 {
                    let ch2 = &clean[tail_n - 2..tail_n];
                    if matches!(ch2, "zh" | "ch" | "sh")
                        && self.active_abbr_prefixes.contains(ch2)
                        && let Some(&aid) = self.abbr_to_id.get(ch2)
                    {
                        edge_set.insert((tail_n - 2, n, aid, EDGE_ABBR));
                    }
                }
            }
        }

        if edge_set.is_empty() {
            return None;
        }

        // 按起点组织出边（排序保证后续确定性遍历）
        let mut by_start: Vec<Vec<Edge>> = vec![Vec::new(); n + 1];
        for item in edge_set {
            by_start[item.0].push(item);
        }
        for lst in &mut by_start {
            lst.sort_unstable_by_key(|&(s, e, sid, et)| (s, e, et, sid));
        }

        // 阶段 2：前后双向可达性剪枝
        let mut can_fwd = vec![false; n + 1];
        can_fwd[start0] = true;
        for p in start0..n {
            if !can_fwd[p] {
                continue;
            }
            for &(_, e_norm, _, _) in &by_start[p] {
                can_fwd[e_norm] = true;
            }
        }
        if !can_fwd[n] {
            return None;
        }

        let mut can_bwd = vec![false; n + 1];
        can_bwd[n] = true;
        for p in (start0..n).rev() {
            for &(_, e_norm, _, _) in &by_start[p] {
                if can_bwd[e_norm] {
                    can_bwd[p] = true;
                    break;
                }
            }
        }

        let mut kept: Vec<Edge> = Vec::new();
        for p in start0..n {
            if !(can_fwd[p] && can_bwd[p]) {
                continue;
            }
            for &item in &by_start[p] {
                if can_bwd[item.1] {
                    kept.push(item);
                }
            }
        }
        if kept.is_empty() {
            return None;
        }

        // 阶段 3：骨干保底 + 简拼配额 + 按位置轮转均摊裁剪
        if kept.len() > max_nodes {
            let mut selected: HashSet<Edge> = HashSet::new();
            let mut by_kept_s: Vec<Vec<Edge>> = vec![Vec::new(); n + 1];
            for &item in &kept {
                by_kept_s[item.0].push(item);
            }

            // 3a. 拓扑 DP 计算一条最优保底骨干路径（优先 FULL -> ABBR -> TYPO -> 少节点）
            let mut dp_cost: Vec<Option<(usize, usize, usize, usize)>> = vec![None; n + 1];
            let mut dp_prev: Vec<Option<(usize, Edge)>> = vec![None; n + 1];
            dp_cost[start0] = Some((0, 0, 0, 0));
            for p in start0..n {
                let Some(base) = dp_cost[p] else {
                    continue;
                };
                for &item in &by_kept_s[p] {
                    let (_, e, _, et) = item;
                    let tc = usize::from(et == EDGE_TYPO);
                    let ac = usize::from(et == EDGE_ABBR);
                    let cand = (base.0 + 1, base.1 + tc, base.2 + ac, base.3 + 1);
                    if dp_cost[e].is_none_or(|prev| cand < prev) {
                        dp_cost[e] = Some(cand);
                        dp_prev[e] = Some((p, item));
                    }
                }
            }
            let mut cur_p = n;
            while cur_p != start0 {
                let Some((prev_p, edge_item)) = dp_prev[cur_p] else {
                    break;
                };
                selected.insert(edge_item);
                cur_p = prev_p;
            }

            let eff_cap = max_nodes.max(selected.len());
            let mut anchor_pos: HashSet<usize> = HashSet::new();
            anchor_pos.insert(start0);
            anchor_pos.insert(n);
            for &(s, e, _, _) in &selected {
                anchor_pos.insert(s);
                anchor_pos.insert(e);
            }

            let round_robin_pick = |pool_by_s: &BTreeMap<usize, Vec<Edge>>,
                                    budget: usize,
                                    selected: &mut HashSet<Edge>,
                                    anchor_pos: &mut HashSet<usize>|
             -> usize {
                if budget == 0 || pool_by_s.is_empty() {
                    return 0;
                }
                let pos_keys: Vec<usize> = pool_by_s.keys().copied().collect();
                let mut depth = 0usize;
                let mut added = 0usize;
                while added < budget {
                    let active_lists: Vec<&Vec<Edge>> = pos_keys
                        .iter()
                        .filter_map(|k| {
                            let lst = &pool_by_s[k];
                            (depth < lst.len()).then_some(lst)
                        })
                        .collect();
                    if active_lists.is_empty() {
                        break;
                    }
                    let rem = budget - added;
                    if active_lists.len() <= rem {
                        for lst in active_lists {
                            let it = lst[depth];
                            if selected.insert(it) {
                                anchor_pos.insert(it.0);
                                anchor_pos.insert(it.1);
                                added += 1;
                            }
                        }
                    } else {
                        let m_act = active_lists.len();
                        for idx in 0..rem {
                            let pick_i = (idx * m_act) / rem;
                            let it = active_lists[pick_i][depth];
                            if selected.insert(it) {
                                anchor_pos.insert(it.0);
                                anchor_pos.insert(it.1);
                                added += 1;
                            }
                        }
                    }
                    depth += 1;
                }
                added
            };

            let fill_connected_budget = |filter_et: Option<u8>,
                                         budget: usize,
                                         kept: &[Edge],
                                         selected: &mut HashSet<Edge>,
                                         anchor_pos: &mut HashSet<usize>| {
                let mut rem_b = budget;
                if rem_b == 0 {
                    return;
                }
                // 优先 1：两端均在 anchor_pos 的单边
                let mut pool: BTreeMap<usize, Vec<Edge>> = BTreeMap::new();
                for &item in kept {
                    if selected.contains(&item) {
                        continue;
                    }
                    if let Some(fet) = filter_et
                        && item.3 != fet
                    {
                        continue;
                    }
                    if anchor_pos.contains(&item.0) && anchor_pos.contains(&item.1) {
                        pool.entry(item.0).or_default().push(item);
                    }
                }
                if !pool.is_empty() {
                    for lst in pool.values_mut() {
                        if filter_et == Some(EDGE_ABBR) {
                            lst.sort_unstable_by_key(|&(s, e, sid, _)| {
                                (std::cmp::Reverse(e - s), sid)
                            });
                        } else {
                            lst.sort_unstable_by_key(|&(s, e, sid, et)| {
                                (et, std::cmp::Reverse(e - s), sid)
                            });
                        }
                    }
                    rem_b = rem_b.saturating_sub(round_robin_pick(&pool, rem_b, selected, anchor_pos));
                }

                // 优先 2：剩余预算 >= 2 时成对补入两跳连通旁路 (u->m, m->v)
                if rem_b >= 2 {
                    let mut by_mid_in: HashMap<usize, Vec<Edge>> = HashMap::new();
                    let mut by_mid_out: HashMap<usize, Vec<Edge>> = HashMap::new();
                    for &item in kept {
                        if selected.contains(&item) {
                            continue;
                        }
                        if anchor_pos.contains(&item.0) && !anchor_pos.contains(&item.1) {
                            by_mid_in.entry(item.1).or_default().push(item);
                        } else if !anchor_pos.contains(&item.0) && anchor_pos.contains(&item.1) {
                            by_mid_out.entry(item.0).or_default().push(item);
                        }
                    }
                    let mut mids: Vec<usize> = by_mid_in
                        .keys()
                        .copied()
                        .filter(|m| by_mid_out.contains_key(m))
                        .collect();
                    mids.sort_unstable();
                    for mid in mids {
                        if rem_b < 2 {
                            break;
                        }
                        let ins = by_mid_in.get_mut(&mid).unwrap();
                        let outs = by_mid_out.get_mut(&mid).unwrap();
                        ins.sort_unstable_by_key(|&(s, e, sid, et)| {
                            (et, std::cmp::Reverse(e - s), sid)
                        });
                        outs.sort_unstable_by_key(|&(s, e, sid, et)| {
                            (et, std::cmp::Reverse(e - s), sid)
                        });
                        let e1 = ins[0];
                        let e2 = outs[0];
                        if let Some(fet) = filter_et
                            && e1.3 != fet
                            && e2.3 != fet
                        {
                            continue;
                        }
                        if !selected.contains(&e1) && !selected.contains(&e2) {
                            selected.insert(e1);
                            selected.insert(e2);
                            anchor_pos.insert(mid);
                            rem_b -= 2;
                        }
                    }
                }
            };

            // 3b. 简拼配额
            let rem_cap = eff_cap.saturating_sub(selected.len());
            if rem_cap > 0 {
                let abbr_total = kept
                    .iter()
                    .filter(|it| !selected.contains(it) && it.3 == EDGE_ABBR)
                    .count();
                if abbr_total > 0 {
                    let abbr_quota = abbr_total.min((rem_cap / 4).max(1));
                    fill_connected_budget(
                        Some(EDGE_ABBR),
                        abbr_quota,
                        &kept,
                        &mut selected,
                        &mut anchor_pos,
                    );
                }
            }

            // 3c. 2 轮轮转回填与悬空清理
            for _ in 0..2 {
                let rem_cap = eff_cap.saturating_sub(selected.len());
                if rem_cap > 0 {
                    fill_connected_budget(None, rem_cap, &kept, &mut selected, &mut anchor_pos);
                }
                let cur_kept: Vec<Edge> = kept
                    .iter()
                    .copied()
                    .filter(|it| selected.contains(it))
                    .collect();
                let mut by_s2: Vec<Vec<Edge>> = vec![Vec::new(); n + 1];
                for &it in &cur_kept {
                    by_s2[it.0].push(it);
                }
                let mut fwd2 = vec![false; n + 1];
                fwd2[start0] = true;
                for p in start0..n {
                    if fwd2[p] {
                        for &it in &by_s2[p] {
                            fwd2[it.1] = true;
                        }
                    }
                }
                let mut bwd2 = vec![false; n + 1];
                bwd2[n] = true;
                for p in (start0..n).rev() {
                    for &it in &by_s2[p] {
                        if bwd2[it.1] {
                            bwd2[p] = true;
                            break;
                        }
                    }
                }
                let pruned: HashSet<Edge> = cur_kept
                    .into_iter()
                    .filter(|it| fwd2[it.0] && bwd2[it.1])
                    .collect();
                if pruned.len() == selected.len() || pruned.len() >= eff_cap {
                    selected = pruned;
                    break;
                }
                selected = pruned;
                anchor_pos.clear();
                anchor_pos.insert(start0);
                anchor_pos.insert(n);
                for &(s, e, _, _) in &selected {
                    anchor_pos.insert(s);
                    anchor_pos.insert(e);
                }
            }

            kept.retain(|it| selected.contains(it));
            if kept.is_empty() {
                return None;
            }
        }

        // 阶段 4：按 `(start, end, edge_type, syl_id)` 拓扑排序并计算拓扑深度
        kept.sort_unstable_by_key(|&(s, e, sid, et)| (s, e, et, sid));
        let m = kept.len();
        let mut node_ids = Vec::with_capacity(m);
        let mut starts = Vec::with_capacity(m);
        let mut ends = Vec::with_capacity(m);
        let mut edge_types = Vec::with_capacity(m);
        let mut topo_depth = Vec::with_capacity(m);

        let mut min_depth_at_pos: Vec<Option<u16>> = vec![None; n + 1];
        min_depth_at_pos[start0] = Some(0);
        for &(s, e, sid, et) in &kept {
            node_ids.push(sid);
            starts.push(s as u16);
            ends.push(e as u16);
            edge_types.push(et);
            let d = min_depth_at_pos[s].unwrap_or(0);
            topo_depth.push(d);
            let next_d = d.saturating_add(1);
            if min_depth_at_pos[e].is_none_or(|prev| next_d < prev) {
                min_depth_at_pos[e] = Some(next_d);
            }
        }

        Some(DagGraph {
            raw: clean.to_owned(),
            node_ids,
            starts,
            ends,
            span_lens: Vec::new(),
            edge_types,
            topo_depth,
            raw_len: n,
            tier: DagBuildTier::Full,
            fuzzy_parallel_expanded: false,
        })
    }

    /// 无先知三档级联推理构图：完整全拼(+1-edit) -> 尾音简拼 -> 完整简混拼（与 `V21PhoneticVocab.build_inference_dag` 逐位一致）。
    pub fn build_inference_dag(
        &self,
        raw: &str,
        allow_typo_1edit: bool,
        max_nodes: usize,
    ) -> (Option<DagGraph>, DagBuildTier) {
        self.build_inference_dag_with_options(raw, true, true, allow_typo_1edit, max_nodes)
    }

    /// 可配置三档级联推理构图：按运行时配置开关决定是否允许尾音简拼（Tier 2）与全简混拼（Tier 3）。
    pub fn build_inference_dag_with_options(
        &self,
        raw: &str,
        allow_tail_abbr: bool,
        allow_full_abbr: bool,
        allow_typo_1edit: bool,
        max_nodes: usize,
    ) -> (Option<DagGraph>, DagBuildTier) {
        if let Some(mut dag) =
            self.build_syllable_dag(raw, false, false, allow_typo_1edit, max_nodes, true)
        {
            dag.tier = DagBuildTier::Full;
            return (Some(dag), DagBuildTier::Full);
        }
        if allow_tail_abbr
            && let Some(mut dag) =
                self.build_syllable_dag(raw, false, true, allow_typo_1edit, max_nodes, true)
        {
            dag.tier = DagBuildTier::TailAbbr;
            return (Some(dag), DagBuildTier::TailAbbr);
        }
        if allow_full_abbr
            && let Some(mut dag) =
                self.build_syllable_dag(raw, true, true, allow_typo_1edit, max_nodes, true)
        {
            dag.tier = DagBuildTier::FullAbbr;
            return (Some(dag), DagBuildTier::FullAbbr);
        }
        (None, DagBuildTier::None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_index() -> (V21PhoneticIndex, Vec<Vec<usize>>) {
        let base = vec![
            "<pad>", "<unk>", "a", "an", "ang", "ba", "ban", "bang", "chang", "chuan", "fa",
            "fang", "gan", "guo", "ha", "han", "ji", "jin", "li", "na", "ni", "shi", "si", "tian",
            "xi", "xian", "xiang", "zhang", "zhong", "zong",
        ];
        let base_n = base.len();
        let mut syls: Vec<String> = base.into_iter().map(ToOwned::to_owned).collect();
        for p in ABBR_PREFIXES {
            syls.push(format!("<ABBR:{p}>"));
        }
        let mut legal_by_id = vec![Vec::new(); syls.len()];
        for (sid, legal) in legal_by_id.iter_mut().enumerate().take(base_n).skip(2) {
            *legal = vec![sid * 10, sid * 10 + 1];
        }
        for (idx, &p) in ABBR_PREFIXES.iter().enumerate() {
            let aid = base_n + idx;
            let mut merged = BTreeSet::new();
            for sid in 2..base_n {
                if syls[sid].starts_with(p) {
                    for &t in &legal_by_id[sid] {
                        merged.insert(t);
                    }
                }
            }
            legal_by_id[aid] = merged.into_iter().collect();
        }
        let idx = V21PhoneticIndex::build(&syls, base_n, &legal_by_id);
        (idx, legal_by_id)
    }

    #[test]
    fn inference_dag_covers_ambiguity_tail_abbr_full_abbr_and_typo() {
        let (idx, legal) = sample_index();
        // 1. 切分歧义 xian -> [xi+an, xian]
        let (dag_opt, tier) = idx.build_inference_dag("xian", false, 96);
        assert_eq!(tier, DagBuildTier::Full);
        let dag = dag_opt.unwrap();
        let names: Vec<&str> = dag
            .node_ids
            .iter()
            .map(|&id| idx.syllables[id as usize].as_str())
            .collect();
        assert_eq!(names, vec!["xi", "xian", "an"]);
        assert_eq!(dag.topo_depth, vec![0, 0, 1]);

        // 2. 未完尾音 jintianx -> tail_abbr 挂 <ABBR:x>
        let (dag_opt, tier) = idx.build_inference_dag("jintianx", false, 96);
        assert_eq!(tier, DagBuildTier::TailAbbr);
        let dag = dag_opt.unwrap();
        assert_eq!(
            idx.syllables[*dag.node_ids.last().unwrap() as usize],
            "<ABBR:x>"
        );
        assert_eq!(*dag.edge_types.last().unwrap(), EDGE_ABBR);

        // 3. 完整简拼 zgzh -> full_abbr
        let (dag_opt, tier) = idx.build_inference_dag("zgzh", false, 96);
        assert_eq!(tier, DagBuildTier::FullAbbr);
        assert!(dag_opt.is_some());

        // 4. 非法串 1-edit zhonng -> zhong (EDGE_TYPO)
        let (dag_opt, tier) = idx.build_inference_dag("zhonng", true, 96);
        assert_eq!(tier, DagBuildTier::Full);
        let dag = dag_opt.unwrap();
        assert_eq!(dag.edge_types, vec![EDGE_TYPO]);
        assert_eq!(idx.syllables[dag.node_ids[0] as usize], "zhong");

        // 5. EDGE_TYPO 严禁二次展开 legal_typo_neighbors，而 EDGE_FULL 在 bit11 开启时可展开且带惩罚
        let zhong_id = idx.syl_to_id["zhong"] as usize;
        let res_typo_edge = idx.resolve_node_legal(zhong_id, EDGE_TYPO, 1 << BIT_TYPO_1EDIT, &legal, -2.5);
        assert_eq!(res_typo_edge.token_ids, legal[zhong_id]);
        assert!(res_typo_edge.token_penalties.is_none());

        let xian_id = idx.syl_to_id["xian"] as usize;
        let res_full_edge = idx.resolve_node_legal(xian_id, EDGE_FULL, 1 << BIT_TYPO_1EDIT, &legal, -2.5);
        assert!(res_full_edge.token_ids.len() > legal[xian_id].len());
        let pens = res_full_edge.token_penalties.unwrap();
        assert_eq!(pens.len(), res_full_edge.token_ids.len());
        assert!(pens.iter().any(|&p| (p - (-2.5)).abs() < 1e-6));
    }

    #[test]
    fn fuzzy_cartesian_expansion_matches_11bit_mask() {
        let (idx, _) = sample_index();
        let zhang_id = idx.syl_to_id["zhang"] as usize;
        let mask = (1u16 << BIT_Z_ZH) | (1u16 << BIT_AN_ANG);
        let exp = idx.expand_fuzzy_syllables(zhang_id, mask);
        let mut names: Vec<&str> = exp
            .into_iter()
            .map(|id| idx.syllables[id].as_str())
            .collect();
        names.sort_unstable();
        // sample_index 中只有 zhang（无 zhan/zang/zan），验证不产生无效音节
        assert_eq!(names, vec!["zhang"]);

        let ban_id = idx.syl_to_id["ban"] as usize;
        let exp2 = idx.expand_fuzzy_syllables(ban_id, 1u16 << BIT_AN_ANG);
        let mut names2: Vec<&str> = exp2
            .into_iter()
            .map(|id| idx.syllables[id].as_str())
            .collect();
        names2.sort_unstable();
        assert_eq!(names2, vec!["ban", "bang"]);
    }

    #[test]
    fn double_pinyin_dag_supports_odd_trailing_abbr_slot() {
        let (idx, _) = sample_index();
        let slots = vec![
            DoublePinyinSlot {
                start: 0,
                end: 2,
                candidates: vec!["fang".to_owned()],
                is_abbr: false,
            },
            DoublePinyinSlot {
                start: 2,
                end: 3,
                candidates: vec!["a".to_owned()],
                is_abbr: true,
            },
        ];
        let dag = idx.build_double_pinyin_dag("fha", &slots).unwrap();
        assert_eq!(dag.tier, DagBuildTier::DoublePinyinTailAbbr);
        assert_eq!(dag.edge_types, vec![EDGE_FULL, EDGE_ABBR]);
        assert_eq!(dag.starts, vec![0, 2]);
        assert_eq!(dag.ends, vec![2, 3]);
        assert_eq!(dag.node_span_len(0), 4); // "fang".len() == 4（而非双拼 2 键长度）
        assert_eq!(dag.node_span_len(1), 1); // "a".len() == 1
        assert_eq!(dag.topo_depth, vec![0, 1]);
        assert_eq!(idx.syllables[dag.node_ids[0] as usize], "fang");
        assert_eq!(idx.syllables[dag.node_ids[1] as usize], "<ABBR:a>");

        // 多前缀零声母尾键（如微软双拼固定 o -> ["a", "e", "o"]）应并联多条 EDGE_ABBR 边
        let multi_tail = vec![
            DoublePinyinSlot {
                start: 0,
                end: 2,
                candidates: vec!["jin".to_owned()],
                is_abbr: false,
            },
            DoublePinyinSlot {
                start: 2,
                end: 3,
                candidates: vec!["a".to_owned(), "sh".to_owned()],
                is_abbr: true,
            },
        ];
        let dag2 = idx.build_double_pinyin_dag("jbu", &multi_tail).unwrap();
        assert_eq!(dag2.tier, DagBuildTier::DoublePinyinTailAbbr);
        assert_eq!(dag2.edge_types, vec![EDGE_FULL, EDGE_ABBR, EDGE_ABBR]);
        assert_eq!(dag2.node_span_len(0), 3); // "jin".len() == 3
        assert_eq!(dag2.node_span_len(1), 1); // "a".len() == 1
        assert_eq!(dag2.node_span_len(2), 2); // "sh".len() == 2
        assert_eq!(dag2.topo_depth, vec![0, 1, 1]);
    }
}
