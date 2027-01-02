//! Explicit user snippets / custom phrases (Sogou/Baidu 自定义短语).
//!
//! Clipboard content is **never recorded** by this project. The only text
//! stored here is what the user explicitly adds as a snippet, and even that
//! is scrub-gated: anything [`crate::scrub`] flags is refused, so a snippet
//! cannot become a back-door credential store. Persistence, when configured,
//! is encrypted via [`crate::secure_store`].

use std::fs;
use std::path::Path;

use crate::scrub::contains_sensitive;
use crate::secure_store::{is_container, key_for_write, open, seal, write_atomic, KeyProvider};
use crate::types::CoreError;

/// Maximum snippet text length in chars.
pub const MAX_SNIPPET_CHARS: usize = 4_000;
/// Maximum trigger length in chars.
pub const MAX_TRIGGER_CHARS: usize = 32;

/// One explicitly-added snippet / custom phrase.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snippet {
    /// Stable identifier within the store.
    pub id: u64,
    /// Optional typed trigger; when the raw composition exactly matches it
    /// (case-insensitive) the snippet surfaces as the top candidate.
    pub trigger: Option<String>,
    /// Display label.
    pub label: String,
    /// Text committed when the snippet is selected.
    pub text: String,
    /// Pinned snippets are evicted last.
    pub pinned: bool,
    /// Ranking/eviction priority; higher wins.
    pub priority: i32,
}

/// Bounded store of explicit snippets.
#[derive(Debug, Clone)]
pub struct SnippetStore {
    capacity: usize,
    next_id: u64,
    items: Vec<Snippet>,
}

impl SnippetStore {
    /// Create a store holding at most `capacity` snippets (minimum 1).
    pub fn new(capacity: usize) -> Self {
        Self { capacity: capacity.max(1), next_id: 1, items: Vec::new() }
    }

    /// Add a snippet explicitly. This is the *only* way text enters the
    /// store; there is no capture path.
    ///
    /// Refuses empty/oversized text, malformed triggers, and anything the
    /// scrubber flags in trigger, label, or text. A trigger that already
    /// exists updates that snippet in place and returns its id.
    pub fn add(
        &mut self,
        trigger: Option<&str>,
        label: &str,
        text: &str,
    ) -> Result<u64, CoreError> {
        self.add_with(trigger, label, text, false, 0)
    }

    /// Like [`SnippetStore::add`] with pin/priority.
    pub fn add_with(
        &mut self,
        trigger: Option<&str>,
        label: &str,
        text: &str,
        pinned: bool,
        priority: i32,
    ) -> Result<u64, CoreError> {
        let trigger = normalize_trigger(trigger)?;
        let text = text.trim();
        if text.is_empty() {
            return Err(CoreError::InvalidFormat("snippet text is empty".into()));
        }
        if text.chars().count() > MAX_SNIPPET_CHARS {
            return Err(CoreError::InvalidFormat("snippet text too long".into()));
        }
        let label = if label.trim().is_empty() {
            text.lines().next().unwrap_or(text).chars().take(32).collect::<String>()
        } else {
            label.trim().to_string()
        };
        if contains_sensitive(text)
            || contains_sensitive(&label)
            || trigger.as_deref().is_some_and(contains_sensitive)
        {
            return Err(CoreError::InvalidFormat(
                "snippet refused: sensitive content is never stored".into(),
            ));
        }
        if let Some(t) = &trigger {
            if let Some(existing) = self
                .items
                .iter_mut()
                .find(|s| s.trigger.as_deref() == Some(t.as_str()))
            {
                existing.label = label;
                existing.text = text.to_string();
                existing.pinned |= pinned;
                existing.priority = existing.priority.max(priority);
                return Ok(existing.id);
            }
        }
        if self.items.len() >= self.capacity {
            // Evict lowest-priority unpinned (oldest first); refuse when
            // everything is pinned rather than dropping a pinned snippet.
            let victim = self
                .items
                .iter()
                .enumerate()
                .filter(|(_, s)| !s.pinned)
                .min_by_key(|(_, s)| (s.priority, std::cmp::Reverse(s.id)))
                .map(|(i, _)| i);
            match victim {
                Some(i) => {
                    self.items.remove(i);
                }
                None => {
                    return Err(CoreError::InvalidFormat(
                        "snippet store full and all snippets are pinned".into(),
                    ))
                }
            }
        }
        let id = self.next_id;
        self.next_id += 1;
        self.items.push(Snippet {
            id,
            trigger,
            label,
            text: text.to_string(),
            pinned,
            priority,
        });
        Ok(id)
    }

    /// All snippets: pinned first, then priority, then newest.
    pub fn list(&self) -> Vec<Snippet> {
        let mut out = self.items.clone();
        out.sort_by_key(|s| (!s.pinned, std::cmp::Reverse(s.priority), std::cmp::Reverse(s.id)));
        out
    }

    /// Remove by id; returns whether it existed.
    pub fn remove(&mut self, id: u64) -> bool {
        let before = self.items.len();
        self.items.retain(|s| s.id != id);
        self.items.len() != before
    }

    /// Case-insensitive substring search over trigger, label, and text.
    /// Empty query lists everything.
    pub fn search(&self, query: &str) -> Vec<Snippet> {
        let q = query.trim().to_ascii_lowercase();
        self.list()
            .into_iter()
            .filter(|s| {
                q.is_empty()
                    || s.label.to_ascii_lowercase().contains(&q)
                    || s.text.to_ascii_lowercase().contains(&q)
                    || s.trigger
                        .as_deref()
                        .is_some_and(|t| t.to_ascii_lowercase().contains(&q))
            })
            .collect()
    }

    /// Snippet whose trigger exactly matches `raw_input` (case-insensitive).
    pub fn match_trigger(&self, raw_input: &str) -> Option<&Snippet> {
        let raw = raw_input.to_ascii_lowercase();
        self.items
            .iter()
            .filter(|s| s.trigger.as_deref() == Some(raw.as_str()))
            .max_by_key(|s| (s.priority, s.id))
    }

    /// Number of stored snippets.
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// True when no snippets are stored.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    fn serialize(&self) -> String {
        self.items
            .iter()
            .map(|s| {
                [
                    s.id.to_string(),
                    escape(s.trigger.as_deref().unwrap_or("")),
                    escape(&s.label),
                    escape(&s.text),
                    if s.pinned { "1".into() } else { "0".into() },
                    s.priority.to_string(),
                ]
                .join("\t")
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn parse(content: &str, capacity: usize) -> Self {
        let mut store = Self::new(capacity);
        for line in content.lines() {
            let parts: Vec<&str> = line.split('\t').collect();
            let [id, trigger, label, text, pinned, priority] = parts.as_slice() else {
                continue;
            };
            let (Ok(id), Ok(priority)) = (id.parse::<u64>(), priority.parse::<i32>()) else {
                continue;
            };
            let trigger = unescape(trigger);
            let label = unescape(label);
            let text = unescape(text);
            // Purge anything sensitive that an older/other build may have
            // written; the scrub gate applies on load too.
            if contains_sensitive(&text)
                || contains_sensitive(&label)
                || (!trigger.is_empty() && contains_sensitive(&trigger))
            {
                continue;
            }
            if id == 0 || id == u64::MAX {
                continue;
            }
            store.next_id = store.next_id.max(id.saturating_add(1));
            store.items.push(Snippet {
                id,
                trigger: (!trigger.is_empty()).then_some(trigger),
                label,
                text,
                pinned: *pinned == "1",
                priority,
            });
        }
        store
    }

    /// Load encrypted snippets; missing/corrupt file means an empty store.
    pub fn load_with(path: &Path, capacity: usize, keys: &dyn KeyProvider) -> Self {
        let Ok(bytes) = fs::read(path) else {
            return Self::new(capacity);
        };
        if !is_container(&bytes) {
            return Self::new(capacity);
        }
        let Ok(candidates) = keys.existing_keys() else {
            return Self::new(capacity);
        };
        candidates
            .iter()
            .find_map(|k| open(k, &bytes).ok())
            .and_then(|pt| String::from_utf8(pt).ok())
            .map(|text| Self::parse(&text, capacity))
            .unwrap_or_else(|| Self::new(capacity))
    }

    /// Encrypt and atomically write all snippets.
    pub fn save_with(&self, path: &Path, keys: &dyn KeyProvider) -> Result<(), CoreError> {
        let ciphertext_exists = fs::read(path).map(|b| is_container(&b)).unwrap_or(false);
        let key = key_for_write(keys, ciphertext_exists)
            .map_err(|e| CoreError::Io(std::io::Error::other(e.to_string())))?;
        let sealed = seal(&key, self.serialize().as_bytes());
        write_atomic(path, &sealed)?;
        Ok(())
    }
}

fn normalize_trigger(trigger: Option<&str>) -> Result<Option<String>, CoreError> {
    let Some(t) = trigger.map(str::trim).filter(|t| !t.is_empty()) else {
        return Ok(None);
    };
    if t.chars().count() > MAX_TRIGGER_CHARS
        || !t.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | ';' | '\''))
    {
        return Err(CoreError::InvalidFormat(
            "snippet trigger must be 1-32 chars of [A-Za-z0-9_;-']".into(),
        ));
    }
    Ok(Some(t.to_ascii_lowercase()))
}

fn escape(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('\t', "\\t")
        .replace('\n', "\\n")
        .replace('\r', "\\r")
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('t') => out.push('\t'),
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('\\') => out.push('\\'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secure_store::StaticKey;

    #[test]
    fn explicit_add_search_remove_and_trigger_match() {
        let mut s = SnippetStore::new(10);
        let id = s.add(Some("addr"), "Home", "1 Example Street").unwrap();
        s.add(None, "Greeting", "你好，世界").unwrap();
        assert_eq!(s.len(), 2);
        assert_eq!(s.match_trigger("ADDR").unwrap().id, id);
        assert_eq!(s.search("example").len(), 1);
        assert_eq!(s.search("").len(), 2);
        // Same trigger updates in place.
        let id2 = s.add(Some("addr"), "Home", "2 Example Street").unwrap();
        assert_eq!(id, id2);
        assert_eq!(s.len(), 2);
        assert!(s.remove(id));
        assert!(!s.remove(id));
    }

    #[test]
    fn scrub_gate_refuses_secrets() {
        let mut s = SnippetStore::new(10);
        for bad in [
            "ghp_1234567890abcdefghijklmnopqrstuv",
            "password: hunter2hunter2",
            "4111 1111 1111 1111",
            "验证码 123456",
        ] {
            assert!(s.add(None, "x", bad).is_err(), "{bad}");
        }
        assert!(s.is_empty());
        assert!(s.add(Some("bad trigger!"), "x", "hello").is_err());
        assert!(s.add(None, "x", "   ").is_err());
    }

    #[test]
    fn parse_purges_sensitive_trigger_label_and_text() {
        let content = [
            "1\tok\tlabel\tsafe text\t0\t0",
            "2\tghp_1234567890abcdefghijklmnopqrstuv\tlabel\tsafe text\t0\t0",
            "3\ttrig\tpassword: hunter2hunter2\tsafe text\t0\t0",
            "4\ttrig\tlabel\t4111 1111 1111 1111\t0\t0",
        ]
        .join("\n");
        let s = SnippetStore::parse(&content, 10);
        assert_eq!(s.len(), 1);
        assert_eq!(s.list()[0].id, 1);
    }

    #[test]
    fn parse_skips_sentinel_and_max_ids_without_overflow() {
        let content = format!(
            "0\tz\tzero\tsafe text\t0\t0\n{}\tmax\tmax\tsafe text\t0\t0\n5\tok\tlabel\tsafe text\t0\t0",
            u64::MAX
        );
        let mut s = SnippetStore::parse(&content, 10);
        assert_eq!(s.len(), 1);
        assert_eq!(s.list()[0].id, 5);
        assert_eq!(s.add(None, "new", "more safe text").unwrap(), 6);
    }

    #[test]
    fn capacity_evicts_unpinned_low_priority() {
        let mut s = SnippetStore::new(2);
        s.add_with(None, "a", "aaa", true, 0).unwrap();
        s.add(None, "b", "bbb").unwrap();
        s.add(None, "c", "ccc").unwrap();
        let labels: Vec<String> = s.list().into_iter().map(|x| x.label).collect();
        assert!(labels.contains(&"a".to_string()));
        assert!(labels.contains(&"c".to_string()));
        assert!(!labels.contains(&"b".to_string()));
    }

    #[test]
    fn encrypted_roundtrip_with_escapes() {
        crate::secure_store::use_in_memory_keyring();
        let dir = std::env::temp_dir().join(format!("kb-snippets-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("snippets.kbl");
        let keys = StaticKey([9u8; 32]);
        let mut s = SnippetStore::new(10);
        s.add(Some("sig"), "Sign-off", "Best,\n\tLi \\o/").unwrap();
        s.save_with(&path, &keys).unwrap();
        assert!(is_container(&fs::read(&path).unwrap()));
        let loaded = SnippetStore::load_with(&path, 10, &keys);
        assert_eq!(loaded.list(), s.list());
        let _ = fs::remove_dir_all(&dir);
    }
}
