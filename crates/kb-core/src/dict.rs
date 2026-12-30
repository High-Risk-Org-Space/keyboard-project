//! Compiled `KBDT` v1 dictionary: Chinese trie, Jianpin index, bigrams, and English lexicon.

use std::collections::HashMap;
use std::io::{Cursor, Read};

use crate::pinyin::syllable_initial;
use crate::types::CoreError;

const MAGIC: &[u8; 4] = b"KBDT";
const FORMAT_VERSION: u32 = 1;

/// A Chinese lexicon entry.
#[derive(Debug, Clone, PartialEq)]
pub struct WordEntry {
    /// The Chinese word or phrase.
    pub word: String,
    /// Space-separated lowercase syllables.
    pub pinyin: String, // space-separated lowercase syllables, e.g. "zhong guo"
    /// Frequency weight.
    pub freq: f32, // log10 frequency or unigram weight (higher = more common)
}

#[derive(Debug, Clone, Default)]
struct TrieNode {
    children: Vec<(u8, u32)>,
    entries: Vec<u32>,
}

/// Compact binary trie + N-gram + English lexicon dictionary.
#[derive(Debug, Clone, Default)]
pub struct Dictionary {
    zh_entries: Vec<WordEntry>,
    trie_nodes: Vec<TrieNode>,
    /// Maps Jianpin initial keys (e.g. "zg" and "zhg") to sorted `zh_entries` indices.
    jianpin_index: HashMap<String, Vec<u32>>,
    /// Bigram log-probability/boost scores: (prev_word, next_word) -> score.
    bigrams: HashMap<(String, String), f32>,
    /// Next-word prediction index: prev -> [(next, score)] sorted desc.
    /// Derived from `bigrams` in finalize/from_bytes; not serialized.
    next_index: HashMap<String, Vec<(String, f32)>>,
    /// Sorted English words (lowercase_or_display, freq) for binary-search prefix completion.
    en_words: Vec<(String, f32)>,
}

impl Dictionary {
    /// Create an empty dictionary.
    pub fn new() -> Self {
        Self {
            zh_entries: Vec::new(),
            trie_nodes: vec![TrieNode::default()],
            jianpin_index: HashMap::new(),
            bigrams: HashMap::new(),
            next_index: HashMap::new(),
            en_words: Vec::new(),
        }
    }

    /// Insert a Chinese word with space-separated pinyin (e.g. `"zhong guo"`).
    pub fn insert_zh(&mut self, word: impl Into<String>, pinyin: impl Into<String>, freq: f32) {
        if self.trie_nodes.is_empty() {
            self.trie_nodes.push(TrieNode::default());
        }
        let word = word.into();
        let pinyin = pinyin.into().trim().to_ascii_lowercase();
        if word.is_empty() || pinyin.is_empty() {
            return;
        }
        let idx = self.zh_entries.len() as u32;
        self.zh_entries.push(WordEntry {
            word,
            pinyin: pinyin.clone(),
            freq,
        });

        // Insert into byte trie
        let mut node_idx = 0usize;
        for &b in pinyin.as_bytes() {
            let next = if let Some(&(_, child)) = self.trie_nodes[node_idx]
                .children
                .iter()
                .find(|&&(c, _)| c == b)
            {
                child as usize
            } else {
                let new_idx = self.trie_nodes.len() as u32;
                self.trie_nodes.push(TrieNode::default());
                self.trie_nodes[node_idx].children.push((b, new_idx));
                self.trie_nodes[node_idx].children.sort_by_key(|&(c, _)| c);
                new_idx as usize
            };
            node_idx = next;
        }
        self.trie_nodes[node_idx].entries.push(idx);

        // Index Jianpin keys (both single-letter initials e.g. "zg" and full initials e.g. "zhg")
        let syls: Vec<&str> = pinyin.split(' ').filter(|s| !s.is_empty()).collect();
        if !syls.is_empty() {
            let short_jp: String = syls.iter().filter_map(|s| s.chars().next()).collect();
            let full_jp: String = syls.iter().map(|s| syllable_initial(s)).collect();
            self.jianpin_index
                .entry(short_jp.clone())
                .or_default()
                .push(idx);
            if full_jp != short_jp {
                self.jianpin_index.entry(full_jp).or_default().push(idx);
            }
        }
    }

    /// Record a word-to-word bigram score (`prev` followed by `next`).
    pub fn insert_bigram(&mut self, prev: impl Into<String>, next: impl Into<String>, score: f32) {
        self.bigrams.insert((prev.into(), next.into()), score);
    }

    /// Add an English word with a frequency weight.
    pub fn insert_en(&mut self, word: impl Into<String>, freq: f32) {
        self.en_words.push((word.into(), freq));
    }

    /// Sort internal indices by frequency / lexicographical order after bulk insertion.
    pub fn finalize(&mut self) {
        let entries = &self.zh_entries;
        for node in &mut self.trie_nodes {
            node.entries.sort_by(|&a, &b| {
                entries[b as usize]
                    .freq
                    .partial_cmp(&entries[a as usize].freq)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
        }
        for list in self.jianpin_index.values_mut() {
            list.sort_by(|&a, &b| {
                entries[b as usize]
                    .freq
                    .partial_cmp(&entries[a as usize].freq)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            list.truncate(32);
        }
        self.rebuild_next_index();
        self.en_words.sort_by_key(|a| a.0.to_ascii_lowercase());
        self.en_words
            .dedup_by(|a, b| a.0.eq_ignore_ascii_case(&b.0));
    }

    /// Exact lookup of a space-separated pinyin key in the trie.
    pub fn lookup_exact(&self, pinyin: &str) -> Vec<&WordEntry> {
        if self.trie_nodes.is_empty() {
            return Vec::new();
        }
        let mut node_idx = 0usize;
        for &b in pinyin.as_bytes() {
            let children = &self.trie_nodes[node_idx].children;
            match children.binary_search_by_key(&b, |&(c, _)| c) {
                Ok(pos) => node_idx = children[pos].1 as usize,
                Err(_) => return Vec::new(),
            }
        }
        self.trie_nodes[node_idx]
            .entries
            .iter()
            .map(|&idx| &self.zh_entries[idx as usize])
            .collect()
    }

    /// Lookup Jianpin initials key (e.g. `"zg"` or `"zhg"`).
    pub fn lookup_jianpin(&self, initials: &str) -> Vec<&WordEntry> {
        match self.jianpin_index.get(initials) {
            Some(indices) => indices
                .iter()
                .map(|&i| &self.zh_entries[i as usize])
                .collect(),
            None => Vec::new(),
        }
    }

    /// Lookup bigram transition score for `(prev_word, next_word)`.
    pub fn bigram_score(&self, prev: &str, next: &str) -> f32 {
        // Note: temporary Strings avoided if we ever switch to &str key, but for <100 lookups/keystroke this is <5µs.
        self.bigrams
            .get(&(prev.to_string(), next.to_string()))
            .copied()
            .unwrap_or(0.0)
    }

    /// Prefix search in the English lexicon (case-insensitive), sorted by frequency descending.
    pub fn lookup_en_prefix(&self, prefix: &str, limit: usize) -> Vec<(&str, f32)> {
        if prefix.is_empty() || self.en_words.is_empty() {
            return Vec::new();
        }
        let lower_prefix = prefix.to_ascii_lowercase();
        let start = self
            .en_words
            .partition_point(|(w, _)| w.to_ascii_lowercase() < lower_prefix);

        let mut matches = Vec::new();
        for (w, freq) in &self.en_words[start..] {
            if w.to_ascii_lowercase().starts_with(&lower_prefix) {
                matches.push((w.as_str(), *freq));
            } else {
                break;
            }
        }
        matches.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        matches.truncate(limit);
        matches
    }

    fn rebuild_next_index(&mut self) {
        self.next_index.clear();
        for ((prev, next), score) in &self.bigrams {
            self.next_index
                .entry(prev.clone())
                .or_default()
                .push((next.clone(), *score));
        }
        for list in self.next_index.values_mut() {
            list.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
            list.truncate(16);
        }
    }

    /// Predicted next words after `prev`, most likely first (ZH and EN
    /// share the bigram table; keys never collide across scripts).
    pub fn predict_next(&self, prev: &str, limit: usize) -> Vec<String> {
        if limit == 0 {
            return Vec::new();
        }
        match self.next_index.get(prev) {
            Some(list) => list.iter().take(limit).map(|(w, _)| w.clone()).collect(),
            None => Vec::new(),
        }
    }

    /// Number of Chinese entries.
    pub fn zh_len(&self) -> usize {
        self.zh_entries.len()
    }

    /// Number of English words.
    pub fn en_len(&self) -> usize {
        self.en_words.len()
    }

    /// Number of bigram pairs.
    pub fn bigram_len(&self) -> usize {
        self.bigrams.len()
    }

    /// Serialize the dictionary into the compact `KBDT` v1 binary format.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut buf = Vec::with_capacity(64 * 1024);
        buf.extend_from_slice(MAGIC);
        buf.extend_from_slice(&FORMAT_VERSION.to_le_bytes());

        // 1. ZH entries
        write_u32(&mut buf, self.zh_entries.len() as u32);
        for e in &self.zh_entries {
            write_str(&mut buf, &e.word);
            write_str(&mut buf, &e.pinyin);
            buf.extend_from_slice(&e.freq.to_le_bytes());
        }

        // 2. Trie nodes
        write_u32(&mut buf, self.trie_nodes.len() as u32);
        for node in &self.trie_nodes {
            write_u32(&mut buf, node.children.len() as u32);
            for &(b, child_idx) in &node.children {
                buf.push(b);
                write_u32(&mut buf, child_idx);
            }
            write_u32(&mut buf, node.entries.len() as u32);
            for &idx in &node.entries {
                write_u32(&mut buf, idx);
            }
        }

        // 3. Jianpin index
        write_u32(&mut buf, self.jianpin_index.len() as u32);
        for (k, v) in &self.jianpin_index {
            write_str(&mut buf, k);
            write_u32(&mut buf, v.len() as u32);
            for &idx in v {
                write_u32(&mut buf, idx);
            }
        }

        // 4. Bigrams
        write_u32(&mut buf, self.bigrams.len() as u32);
        for ((prev, next), score) in &self.bigrams {
            write_str(&mut buf, prev);
            write_str(&mut buf, next);
            buf.extend_from_slice(&score.to_le_bytes());
        }

        // 5. EN words
        write_u32(&mut buf, self.en_words.len() as u32);
        for (w, freq) in &self.en_words {
            write_str(&mut buf, w);
            buf.extend_from_slice(&freq.to_le_bytes());
        }

        buf
    }

    /// Deserialize a dictionary from `KBDT` v1 binary bytes.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, CoreError> {
        let mut cur = Cursor::new(bytes);
        let mut magic = [0u8; 4];
        cur.read_exact(&mut magic)
            .map_err(|_| CoreError::InvalidFormat("truncated magic".into()))?;
        if &magic != MAGIC {
            return Err(CoreError::InvalidFormat("bad KBDT magic".into()));
        }
        let ver = read_u32(&mut cur)?;
        if ver != FORMAT_VERSION {
            return Err(CoreError::InvalidFormat(format!(
                "unsupported KBDT version {ver}"
            )));
        }

        let zh_count = read_u32(&mut cur)? as usize;
        let mut zh_entries = Vec::with_capacity(bounded_cap(zh_count, &cur));
        for _ in 0..zh_count {
            let word = read_str(&mut cur)?;
            let pinyin = read_str(&mut cur)?;
            let freq = read_f32(&mut cur)?;
            zh_entries.push(WordEntry { word, pinyin, freq });
        }

        let node_count = read_u32(&mut cur)? as usize;
        let mut trie_nodes = Vec::with_capacity(bounded_cap(node_count, &cur));
        for _ in 0..node_count {
            let child_count = read_u32(&mut cur)? as usize;
            let mut children = Vec::with_capacity(bounded_cap(child_count, &cur));
            for _ in 0..child_count {
                let mut b = [0u8; 1];
                cur.read_exact(&mut b)
                    .map_err(|_| CoreError::InvalidFormat("truncated trie child".into()))?;
                let child_idx = read_u32(&mut cur)?;
                children.push((b[0], child_idx));
            }
            let entry_count = read_u32(&mut cur)? as usize;
            let mut entries = Vec::with_capacity(bounded_cap(entry_count, &cur));
            for _ in 0..entry_count {
                entries.push(read_u32(&mut cur)?);
            }
            trie_nodes.push(TrieNode { children, entries });
        }

        let jp_count = read_u32(&mut cur)? as usize;
        let mut jianpin_index = HashMap::with_capacity(bounded_cap(jp_count, &cur));
        for _ in 0..jp_count {
            let key = read_str(&mut cur)?;
            let len = read_u32(&mut cur)? as usize;
            let mut indices = Vec::with_capacity(bounded_cap(len, &cur));
            for _ in 0..len {
                indices.push(read_u32(&mut cur)?);
            }
            jianpin_index.insert(key, indices);
        }

        let bg_count = read_u32(&mut cur)? as usize;
        let mut bigrams = HashMap::with_capacity(bounded_cap(bg_count, &cur));
        for _ in 0..bg_count {
            let prev = read_str(&mut cur)?;
            let next = read_str(&mut cur)?;
            let score = read_f32(&mut cur)?;
            bigrams.insert((prev, next), score);
        }

        let en_count = read_u32(&mut cur)? as usize;
        let mut en_words = Vec::with_capacity(bounded_cap(en_count, &cur));
        for _ in 0..en_count {
            let word = read_str(&mut cur)?;
            let freq = read_f32(&mut cur)?;
            en_words.push((word, freq));
        }

        // Reject structurally invalid indices so later lookups can never panic.
        let bad = |what: &str| CoreError::InvalidFormat(format!("{what} index out of range"));
        if trie_nodes.is_empty() {
            return Err(CoreError::InvalidFormat("empty trie".into()));
        }
        for node in &trie_nodes {
            if node
                .children
                .iter()
                .any(|&(_, c)| c as usize >= trie_nodes.len())
            {
                return Err(bad("trie child"));
            }
            if node.entries.iter().any(|&e| e as usize >= zh_entries.len()) {
                return Err(bad("trie entry"));
            }
        }
        if jianpin_index
            .values()
            .any(|v| v.iter().any(|&e| e as usize >= zh_entries.len()))
        {
            return Err(bad("jianpin entry"));
        }

        let mut dict = Self {
            zh_entries,
            trie_nodes,
            jianpin_index,
            bigrams,
            next_index: HashMap::new(),
            en_words,
        };
        dict.rebuild_next_index();
        Ok(dict)
    }
}

fn write_u32(buf: &mut Vec<u8>, v: u32) {
    buf.extend_from_slice(&v.to_le_bytes());
}

fn write_str(buf: &mut Vec<u8>, s: &str) {
    let bytes = s.as_bytes();
    write_u32(buf, bytes.len() as u32);
    buf.extend_from_slice(bytes);
}

fn read_u32(cur: &mut Cursor<&[u8]>) -> Result<u32, CoreError> {
    let mut b = [0u8; 4];
    cur.read_exact(&mut b)
        .map_err(|_| CoreError::InvalidFormat("unexpected EOF reading u32".into()))?;
    Ok(u32::from_le_bytes(b))
}

fn read_f32(cur: &mut Cursor<&[u8]>) -> Result<f32, CoreError> {
    let mut b = [0u8; 4];
    cur.read_exact(&mut b)
        .map_err(|_| CoreError::InvalidFormat("unexpected EOF reading f32".into()))?;
    Ok(f32::from_le_bytes(b))
}

/// Upper bound for pre-allocation: every serialized element takes at least one
/// byte, so a corrupt count can never reserve more than the bytes remaining.
fn bounded_cap(count: usize, cur: &Cursor<&[u8]>) -> usize {
    let remaining = cur.get_ref().len().saturating_sub(cur.position() as usize);
    count.min(remaining)
}

fn read_str(cur: &mut Cursor<&[u8]>) -> Result<String, CoreError> {
    let len = read_u32(cur)? as usize;
    if len > cur.get_ref().len().saturating_sub(cur.position() as usize) {
        return Err(CoreError::InvalidFormat(
            "unexpected EOF reading string".into(),
        ));
    }
    let mut b = vec![0u8; len];
    cur.read_exact(&mut b)
        .map_err(|_| CoreError::InvalidFormat("unexpected EOF reading string".into()))?;
    String::from_utf8(b).map_err(|_| CoreError::InvalidFormat("invalid UTF-8 in dict".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Dictionary {
        let mut d = Dictionary::new();
        d.insert_zh("你好", "ni hao", 10.0);
        d.insert_bigram("你好", "世界", 2.0);
        d.insert_en("apple", 5.0);
        d.insert_en("apply", 7.0);
        d.insert_en("Apricot", 3.0);
        d.insert_en("banana", 9.0);
        d.finalize();
        d
    }

    fn invalid_msg(r: Result<Dictionary, CoreError>) -> String {
        match r {
            Err(CoreError::InvalidFormat(m)) => m,
            Err(e) => panic!("unexpected error: {e}"),
            Ok(_) => panic!("expected error"),
        }
    }

    #[test]
    fn from_bytes_rejects_bad_magic() {
        let mut bytes = sample().to_bytes();
        bytes[0] = b'X';
        assert!(invalid_msg(Dictionary::from_bytes(&bytes)).contains("magic"));
    }

    #[test]
    fn from_bytes_rejects_wrong_version() {
        let mut bytes = sample().to_bytes();
        bytes[4..8].copy_from_slice(&(FORMAT_VERSION + 1).to_le_bytes());
        assert!(invalid_msg(Dictionary::from_bytes(&bytes)).contains("version"));
    }

    #[test]
    fn from_bytes_rejects_empty_and_truncated_input() {
        assert!(Dictionary::from_bytes(&[]).is_err());
        assert!(Dictionary::from_bytes(b"KB").is_err());
        let bytes = sample().to_bytes();
        // Every strict prefix must fail cleanly (no panic).
        for cut in 0..bytes.len() {
            assert!(
                Dictionary::from_bytes(&bytes[..cut]).is_err(),
                "prefix of {cut}/{} bytes unexpectedly parsed",
                bytes.len()
            );
        }
        assert!(Dictionary::from_bytes(&bytes).is_ok());
    }

    #[test]
    fn from_bytes_survives_huge_counts_without_allocating() {
        // Valid header followed by an absurd ZH entry count and nothing else.
        let mut bytes = b"KBDT".to_vec();
        bytes.extend_from_slice(&FORMAT_VERSION.to_le_bytes());
        bytes.extend_from_slice(&u32::MAX.to_le_bytes());
        assert!(Dictionary::from_bytes(&bytes).is_err());
        // Absurd string length inside an otherwise valid-looking entry.
        let mut bytes = b"KBDT".to_vec();
        bytes.extend_from_slice(&FORMAT_VERSION.to_le_bytes());
        bytes.extend_from_slice(&1u32.to_le_bytes());
        bytes.extend_from_slice(&u32::MAX.to_le_bytes());
        assert!(Dictionary::from_bytes(&bytes).is_err());
    }

    #[test]
    fn from_bytes_rejects_out_of_range_indices() {
        // Hand-build: 0 ZH entries, one trie node whose child points at node 7.
        let mut b = b"KBDT".to_vec();
        for v in [FORMAT_VERSION, 0, 1, 1] {
            b.extend_from_slice(&v.to_le_bytes());
        }
        b.push(b'a');
        b.extend_from_slice(&7u32.to_le_bytes());
        for v in [0u32, 0, 0, 0] {
            b.extend_from_slice(&v.to_le_bytes());
        }
        assert!(invalid_msg(Dictionary::from_bytes(&b)).contains("out of range"));

        // One node with an entry index but no ZH entries.
        let mut b = b"KBDT".to_vec();
        for v in [FORMAT_VERSION, 0, 1, 0, 1, 3, 0, 0, 0] {
            b.extend_from_slice(&v.to_le_bytes());
        }
        assert!(invalid_msg(Dictionary::from_bytes(&b)).contains("out of range"));

        // Zero trie nodes is not a usable dictionary.
        let mut b = b"KBDT".to_vec();
        for v in [FORMAT_VERSION, 0, 0, 0, 0, 0] {
            b.extend_from_slice(&v.to_le_bytes());
        }
        assert!(Dictionary::from_bytes(&b).is_err());
    }

    #[test]
    fn roundtrip_preserves_contents() {
        let d = Dictionary::from_bytes(&sample().to_bytes()).unwrap();
        assert_eq!(d.lookup_exact("ni hao")[0].word, "你好");
        assert!(d.bigram_score("你好", "世界") > 0.0);
        assert_eq!(d.lookup_en_prefix("ban", 5).len(), 1);
    }

    #[test]
    fn en_prefix_respects_limit_order_and_case() {
        let d = sample();
        let all = d.lookup_en_prefix("ap", 10);
        let words: Vec<&str> = all.iter().map(|(w, _)| *w).collect();
        assert_eq!(words, ["apply", "apple", "Apricot"]);

        let one = d.lookup_en_prefix("ap", 1);
        assert_eq!(one.len(), 1);
        assert_eq!(one[0].0, "apply");
        assert!(d.lookup_en_prefix("ap", 0).is_empty());

        // Case-insensitive prefix.
        assert_eq!(d.lookup_en_prefix("AP", 10).len(), 3);
        assert!(d.lookup_en_prefix("", 10).is_empty());
        assert!(d.lookup_en_prefix("zzz", 10).is_empty());
    }
    #[test]
    fn lookup_exact_orders_by_frequency_and_normalizes_input() {
        let mut d = Dictionary::new();
        assert!(d.lookup_exact("ni").is_empty());
        d.insert_zh("泥", "ni", 1.0);
        d.insert_zh("你", "  NI ", 9.0);
        d.insert_zh("拟", "ni", 5.0);
        d.insert_zh("", "ni", 5.0);
        d.insert_zh("空", "   ", 5.0);
        d.finalize();
        let words: Vec<&str> = d
            .lookup_exact("ni")
            .iter()
            .map(|e| e.word.as_str())
            .collect();
        assert_eq!(words, ["你", "拟", "泥"]);
        assert_eq!(d.zh_len(), 3);
        assert!(d.lookup_exact("n").is_empty(), "prefix is not an exact hit");
        assert!(d.lookup_exact("nii").is_empty());
        assert!(d.lookup_exact("").is_empty());
    }

    #[test]
    fn jianpin_indexes_short_and_full_initials_capped_at_32() {
        let mut d = Dictionary::new();
        d.insert_zh("中国", "zhong guo", 3.0);
        assert_eq!(d.lookup_jianpin("zg")[0].word, "中国");
        assert_eq!(d.lookup_jianpin("zhg")[0].word, "中国");
        assert!(d.lookup_jianpin("xx").is_empty());

        let mut big = Dictionary::new();
        for i in 0..40 {
            big.insert_zh(format!("词{i}"), "ni hao", i as f32);
        }
        big.finalize();
        let hits = big.lookup_jianpin("nh");
        assert_eq!(hits.len(), 32);
        assert_eq!(hits[0].word, "词39");
    }

    #[test]
    fn bigram_score_defaults_to_zero_and_counts() {
        let d = sample();
        assert_eq!(d.bigram_score("你好", "不存在"), 0.0);
        assert_eq!(d.bigram_score("世界", "你好"), 0.0, "direction matters");
        assert_eq!(d.bigram_len(), 1);
        assert_eq!(d.en_len(), 4);
    }

    #[test]
    fn finalize_dedups_english_case_insensitively() {
        let mut d = Dictionary::new();
        d.insert_en("Hello", 1.0);
        d.insert_en("hello", 2.0);
        d.insert_en("help", 3.0);
        d.finalize();
        assert_eq!(d.en_len(), 2);
        assert!(d.lookup_en_prefix("", 5).is_empty());
        assert!(Dictionary::new().lookup_en_prefix("a", 5).is_empty());
    }

    #[test]
    fn from_bytes_never_panics_on_truncated_or_corrupted_input() {
        let good = sample().to_bytes();
        // Every strict prefix must be handled without panicking.
        for n in 0..good.len() {
            let _ = Dictionary::from_bytes(&good[..n]);
        }
        // Flip each byte in turn (including length fields): Ok or Err, never a panic/abort.
        for i in 0..good.len() {
            let mut b = good.clone();
            b[i] ^= 0xFF;
            let _ = Dictionary::from_bytes(&b);
        }
    }
}
