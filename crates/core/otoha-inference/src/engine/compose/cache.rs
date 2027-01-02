//! 组句会话级缓存与推理 LRU 缓存。
//!
//! 许可证：GPL-3.0-or-later

use crate::{
    engine::pinyin::ParsedSyllable,
    protocol::Hypothesis,
};
use std::{
    collections::{HashMap, VecDeque},
    hash::{Hash, Hasher},
};
use zeroize::Zeroize;

/// 单次完整音节推理后的会话级缓存项（用于未完音节续写、退格复用与超时退让）。
pub(super) struct CompleteCacheEntry {
    pub(super) seg_start: usize,
    pub(super) seg_raw: String,
    pub(super) scheme: String,
    pub(super) confirmed: String,
    pub(super) ctx_hash: u64,
    pub(super) paths: Vec<Vec<ParsedSyllable>>,
    pub(super) hypotheses: Vec<Hypothesis>,
    pub(super) char_margins: Vec<Vec<f32>>,
}

/// 每个输入上下文的轻量组句会话状态（仅存内存，隐私态或失焦时立刻清零擦除）。
#[derive(Default)]
pub struct SessionComposeState {
    complete_history: VecDeque<CompleteCacheEntry>,
    pub(super) full_raw: String,
    pub(super) full_scheme: String,
    pub(super) full_ctx_hash: u64,
    pub(super) full_hypotheses: Vec<Hypothesis>,
}

impl CompleteCacheEntry {
    fn zeroize_sensitive(&mut self) {
        self.seg_raw.zeroize();
        self.scheme.zeroize();
        self.confirmed.zeroize();
        for path in &mut self.paths {
            for syl in path {
                syl.pinyin.zeroize();
            }
        }
        for h in &mut self.hypotheses {
            h.text.zeroize();
        }
    }
}

impl Drop for SessionComposeState {
    fn drop(&mut self) {
        self.clear_zeroize();
    }
}

impl SessionComposeState {
    const CAP: usize = 16;

    pub fn clear_zeroize(&mut self) {
        self.full_raw.zeroize();
        self.full_raw.clear();
        self.full_scheme.zeroize();
        self.full_scheme.clear();
        self.full_ctx_hash = 0;
        for h in &mut self.full_hypotheses {
            h.text.zeroize();
        }
        self.full_hypotheses.clear();
        while let Some(mut e) = self.complete_history.pop_back() {
            e.zeroize_sensitive();
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn record_complete(
        &mut self,
        seg_start: usize,
        seg_raw: &str,
        scheme: &str,
        confirmed: &str,
        ctx_hash: u64,
        paths: Vec<Vec<ParsedSyllable>>,
        hypotheses: Vec<Hypothesis>,
    ) {
        self.record_complete_with_margins(
            seg_start,
            seg_raw,
            scheme,
            confirmed,
            ctx_hash,
            paths,
            hypotheses,
            Vec::new(),
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn record_complete_with_margins(
        &mut self,
        seg_start: usize,
        seg_raw: &str,
        scheme: &str,
        confirmed: &str,
        ctx_hash: u64,
        paths: Vec<Vec<ParsedSyllable>>,
        hypotheses: Vec<Hypothesis>,
        char_margins: Vec<Vec<f32>>,
    ) {
        if let Some(pos) = self.complete_history.iter().position(|e| {
            e.seg_start == seg_start
                && e.seg_raw == seg_raw
                && e.scheme == scheme
                && e.confirmed == confirmed
                && e.ctx_hash == ctx_hash
        }) && let Some(mut old) = self.complete_history.remove(pos)
        {
            old.zeroize_sensitive();
        }
        while self.complete_history.len() >= Self::CAP {
            if let Some(mut old) = self.complete_history.pop_back() {
                old.zeroize_sensitive();
            }
        }
        self.complete_history.push_front(CompleteCacheEntry {
            seg_start,
            seg_raw: seg_raw.to_owned(),
            scheme: scheme.to_owned(),
            confirmed: confirmed.to_owned(),
            ctx_hash,
            paths,
            hypotheses,
            char_margins,
        });
    }

    pub(super) fn find_complete_exact(
        &self,
        seg_start: usize,
        seg_raw: &str,
        scheme: &str,
        confirmed: &str,
        ctx_hash: u64,
    ) -> Option<&CompleteCacheEntry> {
        self.complete_history.iter().find(|e| {
            e.seg_start == seg_start
                && e.seg_raw == seg_raw
                && e.scheme == scheme
                && e.confirmed == confirmed
                && e.ctx_hash == ctx_hash
        })
    }

    pub(super) fn find_complete_longest_prefix(
        &self,
        seg_start: usize,
        seg_raw: &str,
        scheme: &str,
        confirmed: &str,
        ctx_hash: u64,
    ) -> Option<&CompleteCacheEntry> {
        let mut best: Option<&CompleteCacheEntry> = None;
        for e in &self.complete_history {
            if e.seg_start != seg_start
                || e.scheme != scheme
                || e.confirmed != confirmed
                || e.ctx_hash != ctx_hash
                || e.seg_raw.is_empty()
            {
                continue;
            }
            if e.seg_raw.len() < seg_raw.len()
                && seg_raw.starts_with(&e.seg_raw)
                && best.is_none_or(|b| e.seg_raw.len() > b.seg_raw.len())
            {
                best = Some(e);
            }
        }
        best
    }
}

/// 跨会话推理 LRU 缓存键（包含习惯势能指纹、前文规范指纹、音节序列与可选前缀）。
pub type PredictCacheKey = (u64, u64, Vec<String>, Option<String>);
type DagCacheKey = (u64, u64, String, String);

struct LruSlot {
    key: PredictCacheKey,
    value: Vec<Hypothesis>,
    last_used: u64,
}

/// V2.1 DAG 全局 LRU 缓存值（切分起止字节以相对 `seg_start = 0` 归一化存储）。
#[derive(Clone)]
pub(super) struct DagLruValue {
    pub(super) hypotheses: Vec<Hypothesis>,
    pub(super) rel_paths: Vec<Vec<ParsedSyllable>>,
    pub(super) char_margins: Vec<Vec<f32>>,
    pub(super) dag_tier: Option<&'static str>,
    pub(super) dag_nodes: usize,
}

struct DagLruSlot {
    key: DagCacheKey,
    value: DagLruValue,
    last_used: u64,
}

fn hash_dag_key(flags_fp: u64, ctx_hash: u64, scheme: &str, raw_lower: &str) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    flags_fp.hash(&mut h);
    ctx_hash.hash(&mut h);
    scheme.hash(&mut h);
    raw_lower.hash(&mut h);
    h.finish()
}

/// 计算缓存键 64 位摘要，支持查表阶段零堆分配直查。
fn hash_predict_key(
    bias_fingerprint: u64,
    ctx_hash: u64,
    pinyin: &[String],
    prefix: Option<&str>,
) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    bias_fingerprint.hash(&mut h);
    ctx_hash.hash(&mut h);
    pinyin.len().hash(&mut h);
    for s in pinyin {
        s.hash(&mut h);
    }
    prefix.hash(&mut h);
    h.finish()
}

pub struct ComposeLruCache {
    cap: usize,
    tick: u64,
    entries: HashMap<u64, LruSlot>,
    dag_entries: HashMap<u64, DagLruSlot>,
}

impl ComposeLruCache {
    pub fn new(cap: usize) -> Self {
        Self {
            cap,
            tick: 0,
            entries: HashMap::with_capacity(cap),
            dag_entries: HashMap::with_capacity(cap),
        }
    }

    fn zeroize_slot(mut slot: LruSlot) {
        for s in &mut slot.key.2 {
            s.zeroize();
        }
        if let Some(p) = &mut slot.key.3 {
            p.zeroize();
        }
        for h in &mut slot.value {
            h.text.zeroize();
        }
    }

    fn zeroize_dag_slot(mut slot: DagLruSlot) {
        slot.key.2.zeroize();
        slot.key.3.zeroize();
        for h in &mut slot.value.hypotheses {
            h.text.zeroize();
        }
        for path in &mut slot.value.rel_paths {
            for syl in path {
                syl.pinyin.zeroize();
            }
        }
    }

    pub fn get(
        &mut self,
        bias_fingerprint: u64,
        ctx_hash: u64,
        pinyin: &[String],
        prefix: Option<&str>,
    ) -> Option<Vec<Hypothesis>> {
        let key_hash = hash_predict_key(bias_fingerprint, ctx_hash, pinyin, prefix);
        let slot = self.entries.get_mut(&key_hash)?;
        if slot.key.0 != bias_fingerprint
            || slot.key.1 != ctx_hash
            || slot.key.2.as_slice() != pinyin
            || slot.key.3.as_deref() != prefix
        {
            return None;
        }
        self.tick = self.tick.wrapping_add(1);
        slot.last_used = self.tick;
        Some(slot.value.clone())
    }

    pub fn insert(&mut self, key: PredictCacheKey, value: Vec<Hypothesis>) {
        if self.cap == 0 {
            return;
        }
        let key_hash = hash_predict_key(key.0, key.1, &key.2, key.3.as_deref());
        if let Some(old) = self.entries.remove(&key_hash) {
            Self::zeroize_slot(old);
        }
        while self.entries.len() >= self.cap {
            if let Some((&evict_k, _)) = self.entries.iter().min_by_key(|(_, s)| s.last_used)
                && let Some(old) = self.entries.remove(&evict_k)
            {
                Self::zeroize_slot(old);
            } else {
                break;
            }
        }
        self.tick = self.tick.wrapping_add(1);
        self.entries.insert(
            key_hash,
            LruSlot {
                key,
                value,
                last_used: self.tick,
            },
        );
    }

    pub(super) fn get_dag(
        &mut self,
        flags_fp: u64,
        ctx_hash: u64,
        scheme: &str,
        raw_lower: &str,
    ) -> Option<DagLruValue> {
        let key_hash = hash_dag_key(flags_fp, ctx_hash, scheme, raw_lower);
        let slot = self.dag_entries.get_mut(&key_hash)?;
        if slot.key.0 != flags_fp
            || slot.key.1 != ctx_hash
            || slot.key.2 != scheme
            || slot.key.3 != raw_lower
        {
            return None;
        }
        self.tick = self.tick.wrapping_add(1);
        slot.last_used = self.tick;
        Some(slot.value.clone())
    }

    pub(super) fn insert_dag(
        &mut self,
        flags_fp: u64,
        ctx_hash: u64,
        scheme: &str,
        raw_lower: &str,
        value: DagLruValue,
    ) {
        if self.cap == 0 {
            return;
        }
        let key_hash = hash_dag_key(flags_fp, ctx_hash, scheme, raw_lower);
        if let Some(old) = self.dag_entries.remove(&key_hash) {
            Self::zeroize_dag_slot(old);
        }
        while self.dag_entries.len() >= self.cap {
            if let Some((&evict_k, _)) =
                self.dag_entries.iter().min_by_key(|(_, s)| s.last_used)
                && let Some(old) = self.dag_entries.remove(&evict_k)
            {
                Self::zeroize_dag_slot(old);
            } else {
                break;
            }
        }
        self.tick = self.tick.wrapping_add(1);
        self.dag_entries.insert(
            key_hash,
            DagLruSlot {
                key: (flags_fp, ctx_hash, scheme.to_owned(), raw_lower.to_owned()),
                value,
                last_used: self.tick,
            },
        );
    }

    pub fn clear_zeroize(&mut self) {
        for (_, slot) in self.entries.drain() {
            Self::zeroize_slot(slot);
        }
        for (_, slot) in self.dag_entries.drain() {
            Self::zeroize_dag_slot(slot);
        }
    }
}

impl Drop for ComposeLruCache {
    fn drop(&mut self) {
        self.clear_zeroize();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn find_complete_longest_prefix_respects_confirmed_prefix() {
        let mut st = SessionComposeState::default();
        let hyp_a = vec![Hypothesis {
            text: "开发".into(),
            score: -1.0,
            path_index: 0,
        }];
        let hyp_b = vec![Hypothesis {
            text: "开放".into(),
            score: -1.0,
            path_index: 0,
        }];
        st.record_complete(4, "kaifa", "full_pinyin", "软件", 77, vec![], hyp_a);
        st.record_complete(4, "kai", "full_pinyin", "硬件", 77, vec![], hyp_b);

        // 更换已锁定前缀后，不能错命中旧前缀下更长的缓存项
        let hit_hw = st
            .find_complete_longest_prefix(4, "kaifang", "full_pinyin", "硬件", 77)
            .expect("同确认前缀应命中缓存");
        assert_eq!(hit_hw.confirmed, "硬件");
        assert_eq!(hit_hw.hypotheses[0].text, "开放");

        // 无匹配确认前缀时返回 None，避免跨前缀污染
        assert!(
            st.find_complete_longest_prefix(4, "kaifang", "full_pinyin", "固件", 77)
                .is_none()
        );
    }

    #[test]
    fn dag_lru_roundtrip_eviction_and_zeroize() {
        let mut lru = ComposeLruCache::new(2);
        let mk = |txt: &str| DagLruValue {
            hypotheses: vec![Hypothesis {
                text: txt.into(),
                score: -0.5,
                path_index: 0,
            }],
            rel_paths: vec![vec![ParsedSyllable {
                pinyin: "jin".into(),
                lex_id: 1,
                start: 0,
                end: 2,
            }]],
            dag_tier: Some("double_pinyin"),
            dag_nodes: 1,
            char_margins: Vec::new(),
        };
        lru.insert_dag(1, 100, "flypy", "jb", mk("今"));
        lru.insert_dag(1, 100, "flypy", "tm", mk("天"));
        assert_eq!(lru.get_dag(1, 100, "flypy", "jb").unwrap().hypotheses[0].text, "今");
        // flags_fp / ctx_hash / scheme 不同均不得串命中
        assert!(lru.get_dag(2, 100, "flypy", "jb").is_none());
        assert!(lru.get_dag(1, 101, "flypy", "jb").is_none());
        assert!(lru.get_dag(1, 100, "zrm", "jb").is_none());
        // 触发淘汰最久未用的 "tm"
        lru.insert_dag(1, 100, "flypy", "qi", mk("气"));
        assert!(lru.get_dag(1, 100, "flypy", "tm").is_none());
        assert!(lru.get_dag(1, 100, "flypy", "jb").is_some());
        assert!(lru.get_dag(1, 100, "flypy", "qi").is_some());
        lru.clear_zeroize();
        assert!(lru.get_dag(1, 100, "flypy", "jb").is_none());
    }
}

