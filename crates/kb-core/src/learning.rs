//! On-device user-habit store (unigram + bigram counts) with a plain-text TSV file format.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::secure_store::{
    default_provider, is_container, key_for_write, open, seal, secure_remove, write_atomic,
    write_atomic_scrub, KeyProvider, MAGIC,
};
use crate::scrub::contains_sensitive;
use crate::types::CoreError;

/// File name of the encrypted learning file (replaces the plain-text `user.db`).
pub const LEARNING_FILE_NAME: &str = "user_learning.kbl";
/// Legacy plain-text file names migrated from.
const LEGACY_FILE_NAMES: [&str; 2] = ["user.db", "user_history.db"];

/// Whether `path` holds ciphertext. A missing (or too short) file is `Ok(false)`;
/// any other failure to look (permissions, lock, ...) is an error, never "absent",
/// so a caller cannot mint a key over a file it merely failed to read.
fn has_ciphertext(path: &Path) -> std::io::Result<bool> {
    use std::io::Read;
    let mut head = [0u8; MAGIC.len()];
    match fs::File::open(path).and_then(|mut f| f.read_exact(&mut head)) {
        Ok(()) => Ok(&head == MAGIC),
        Err(e)
            if matches!(
                e.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::UnexpectedEof
            ) =>
        {
            Ok(false)
        }
        Err(e) => Err(e),
    }
}

/// On-device user-habit learning store (unigram reading->word + bigram prev->word).
#[derive(Debug, Clone, Default)]
pub struct UserHistory {
    seq: u64,
    /// (pinyin, word) -> (count, last_seq)
    unigrams: HashMap<(String, String), (u32, u64)>,
    /// (prev_word, word) -> count
    bigrams: HashMap<(String, String), u32>,
    /// Set when the key source was unavailable at load: saving is a no-op.
    persistence_disabled: bool,
}

impl UserHistory {
    /// Create an empty history.
    pub fn new() -> Self {
        Self::default()
    }

    /// Record a committed selection. Scrub-gated: a sensitive reading or
    /// word is refused entirely, and a sensitive previous word is never
    /// stored as a bigram key.
    pub fn record(&mut self, reading: &str, word: &str, prev_word: Option<&str>) {
        if reading.is_empty() || word.is_empty() {
            return;
        }
        if contains_sensitive(reading) || contains_sensitive(word) {
            return;
        }
        self.seq += 1;
        let entry = self
            .unigrams
            .entry((reading.to_ascii_lowercase(), word.to_string()))
            .or_insert((0, 0));
        entry.0 = entry.0.saturating_add(1);
        entry.1 = self.seq;

        if let Some(prev) = prev_word {
            if !prev.is_empty() && !contains_sensitive(prev) {
                let bg = self
                    .bigrams
                    .entry((prev.to_string(), word.to_string()))
                    .or_insert(0);
                *bg = bg.saturating_add(1);
            }
        }
    }

    /// Return all user-learned words matching an exact space-separated reading, with boost scores.
    pub fn lookup_unigrams(&self, reading: &str) -> Vec<(&str, f64)> {
        let key_reading = reading.to_ascii_lowercase();
        let mut out = Vec::new();
        for ((r, w), &(count, last_seq)) in &self.unigrams {
            if r == &key_reading {
                let recency = 1.0 / (1.0 + (self.seq.saturating_sub(last_seq)) as f64 * 0.05);
                let score = 3.0 + (count as f64).ln_1p() * 1.5 + recency * 2.0;
                out.push((w.as_str(), score));
            }
        }
        out.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        out
    }

    /// Score boost for choosing `word` for `reading` (0.0 if never chosen); grows with count and recency.
    pub fn unigram_boost(&self, reading: &str, word: &str) -> f64 {
        if let Some(&(count, last_seq)) = self
            .unigrams
            .get(&(reading.to_ascii_lowercase(), word.to_string()))
        {
            let recency = 1.0 / (1.0 + (self.seq.saturating_sub(last_seq)) as f64 * 0.05);
            3.0 + (count as f64).ln_1p() * 1.5 + recency * 2.0
        } else {
            0.0
        }
    }

    /// Score boost for `word` following `prev_word` (0.0 if never seen).
    pub fn bigram_boost(&self, prev_word: &str, word: &str) -> f64 {
        if let Some(&count) = self.bigrams.get(&(prev_word.to_string(), word.to_string())) {
            (count as f64).ln_1p() * 1.2
        } else {
            0.0
        }
    }

    /// Resolve the on-disk location for a configured path.
    ///
    /// Returns `(encrypted_path, legacy_plaintext_candidates)`. A configured path
    /// with a `.db` extension (the old plain-text `user.db` / `user_history.db`)
    /// is treated as the legacy location and the encrypted file becomes
    /// [`LEARNING_FILE_NAME`] in the same directory. Any other path is used as the
    /// encrypted file itself; if it is [`LEARNING_FILE_NAME`], the well-known
    /// legacy names in the same directory are migrated from.
    pub fn resolve_paths(configured: &Path) -> (PathBuf, Vec<PathBuf>) {
        let is_legacy = configured.extension().is_some_and(|e| e == "db");
        if is_legacy {
            return (
                configured.with_file_name(LEARNING_FILE_NAME),
                vec![configured.to_path_buf()],
            );
        }
        let legacy = if configured
            .file_name()
            .is_some_and(|n| n == LEARNING_FILE_NAME)
        {
            LEGACY_FILE_NAMES
                .iter()
                .map(|n| configured.with_file_name(n))
                .collect()
        } else {
            Vec::new()
        };
        (configured.to_path_buf(), legacy)
    }

    /// Load history using the default key provider (OS keyring on Windows/macOS, else a key file).
    ///
    /// See [`UserHistory::load_with`].
    pub fn load_from_file(path: &Path) -> Result<Self, CoreError> {
        let (new_path, _) = Self::resolve_paths(path);
        Self::load_with(path, default_provider(&new_path).as_ref())
    }

    /// Write history using the default key provider.
    ///
    /// See [`UserHistory::save_with`].
    pub fn save_to_file(&self, path: &Path) -> Result<(), CoreError> {
        let (new_path, _) = Self::resolve_paths(path);
        self.save_with(path, default_provider(&new_path).as_ref())
    }

    /// Load history for the configured `path`, decrypting with `keys`.
    ///
    /// * Missing file: empty history.
    /// * Legacy plain-text file (and no encrypted file yet): parsed, re-written
    ///   encrypted, then the plaintext is overwritten and deleted.
    /// * Key source temporarily unavailable (locked keyring, unreadable key
    ///   file): nothing on disk is touched, a non-sensitive warning is printed
    ///   and an empty history is returned with persistence disabled for this
    ///   session ([`UserHistory::persistence_disabled`]); learning stays in memory.
    /// * Corrupt or tampered file, or one that no available key decrypts (every
    ///   key source is tried first): renamed to `<name>.bak`, warning printed,
    ///   empty history returned.
    ///
    /// Only genuine I/O failures reading the file are returned as errors.
    pub fn load_with(path: &Path, keys: &dyn KeyProvider) -> Result<Self, CoreError> {
        let (new_path, legacy) = Self::resolve_paths(path);

        if new_path.exists() {
            let bytes = fs::read(&new_path)?;
            if is_container(&bytes) {
                let Ok(candidates) = keys.existing_keys() else {
                    return Ok(Self::unavailable());
                };
                let opened = candidates.iter().find_map(|k| open(k, &bytes).ok());
                return match opened.and_then(|pt| String::from_utf8(pt).ok()) {
                    Some(text) => Ok(Self::parse(&text)),
                    None => {
                        Self::quarantine(&new_path);
                        Ok(Self::new())
                    }
                };
            }
            // Plain text sitting at the encrypted location (e.g. a custom path
            // used by an older build): migrate in place, scrubbing the plaintext.
            return Ok(match Self::parse_legacy(&bytes) {
                Some(mut h) => {
                    if !h.save_inner(path, keys, true) {
                        eprintln!(
                            "kb-core: warning: could not encrypt learning file; learning will not be saved this session"
                        );
                        h.persistence_disabled = true;
                    }
                    h
                }
                None => {
                    Self::quarantine(&new_path);
                    Self::new()
                }
            });
        }

        for old in legacy.iter().filter(|p| p.exists()) {
            let bytes = fs::read(old)?;
            match Self::parse_legacy(&bytes) {
                Some(mut h) => {
                    if h.save_inner(path, keys, false) {
                        secure_remove(old);
                    } else {
                        eprintln!("kb-core: warning: could not encrypt legacy learning file; learning will not be saved this session");
                        h.persistence_disabled = true;
                    }
                    return Ok(h);
                }
                None => Self::quarantine(old),
            }
        }
        Ok(Self::new())
    }

    /// Encrypt and atomically write history for the configured `path`.
    ///
    /// A no-op returning `Ok` when persistence is disabled for this session.
    /// Fails (writing nothing) if no key can be obtained. Any leftover legacy
    /// plaintext file for this path is securely removed after a successful write.
    pub fn save_with(&self, path: &Path, keys: &dyn KeyProvider) -> Result<(), CoreError> {
        if self.persistence_disabled {
            return Ok(());
        }
        self.write_encrypted(path, keys, false)
    }

    /// True when the key source was unavailable at load time, so saving is a
    /// no-op this session (existing data on disk is left untouched).
    pub fn persistence_disabled(&self) -> bool {
        self.persistence_disabled
    }

    fn unavailable() -> Self {
        eprintln!(
            "kb-core: warning: encryption key unavailable; learning will not be saved this session"
        );
        Self {
            persistence_disabled: true,
            ..Self::new()
        }
    }

    fn save_inner(&self, path: &Path, keys: &dyn KeyProvider, scrub: bool) -> bool {
        self.write_encrypted(path, keys, scrub).is_ok()
    }

    fn write_encrypted(
        &self,
        path: &Path,
        keys: &dyn KeyProvider,
        scrub: bool,
    ) -> Result<(), CoreError> {
        let (new_path, legacy) = Self::resolve_paths(path);
        let key = key_for_write(keys, has_ciphertext(&new_path)?)
            .map_err(|e| CoreError::Io(std::io::Error::other(e.to_string())))?;
        let sealed = seal(&key, self.serialize().as_bytes());
        if scrub {
            write_atomic_scrub(&new_path, &sealed)?;
        } else {
            write_atomic(&new_path, &sealed)?;
        }
        for old in legacy.iter().filter(|p| **p != new_path && p.exists()) {
            secure_remove(old);
        }
        Ok(())
    }

    fn quarantine(path: &Path) {
        let mut name = path.file_name().unwrap_or_default().to_os_string();
        name.push(".bak");
        let bak = path.with_file_name(name);
        let _ = fs::rename(path, &bak);
        eprintln!("kb-core: warning: learning file unreadable; moved to .bak and starting fresh");
    }

    /// Parse legacy plain text; `None` if it is not UTF-8 or has content but no valid line.
    fn parse_legacy(bytes: &[u8]) -> Option<Self> {
        let text = std::str::from_utf8(bytes).ok()?;
        let h = Self::parse(text);
        let empty = h.unigrams.is_empty() && h.bigrams.is_empty();
        (!empty || text.trim().is_empty()).then_some(h)
    }

    fn parse(content: &str) -> Self {
        let mut hist = Self::new();
        for line in content.lines() {
            let parts: Vec<&str> = line.split('\t').collect();
            match parts.as_slice() {
                ["U", r, w, cnt, seq] => {
                    if contains_sensitive(r) || contains_sensitive(w) {
                        continue;
                    }
                    if let (Ok(c), Ok(s)) = (cnt.parse::<u32>(), seq.parse::<u64>()) {
                        hist.seq = hist.seq.max(s);
                        hist.unigrams.insert((r.to_string(), w.to_string()), (c, s));
                    }
                }
                ["B", p, w, cnt] => {
                    if contains_sensitive(p) || contains_sensitive(w) {
                        continue;
                    }
                    if let Ok(c) = cnt.parse::<u32>() {
                        hist.bigrams.insert((p.to_string(), w.to_string()), c);
                    }
                }
                _ => {}
            }
        }
        hist
    }

    fn serialize(&self) -> String {
        let mut out = String::new();
        for ((r, w), (cnt, seq)) in &self.unigrams {
            let r_clean = r.replace(['\t', '\n'], " ");
            let w_clean = w.replace(['\t', '\n'], " ");
            out.push_str(&format!("U\t{r_clean}\t{w_clean}\t{cnt}\t{seq}\n"));
        }
        for ((p, w), cnt) in &self.bigrams {
            let p_clean = p.replace(['\t', '\n'], " ");
            let w_clean = w.replace(['\t', '\n'], " ");
            out.push_str(&format!("B\t{p_clean}\t{w_clean}\t{cnt}\n"));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn temp_dir(tag: &str) -> PathBuf {
        // Never touch a real OS keyring from tests.
        crate::secure_store::use_in_memory_keyring();
        let dir =
            std::env::temp_dir().join(format!("kb-core-learning-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn record_ignores_empty_and_boosts_selected() {
        let mut h = UserHistory::new();
        h.record("", "你", None);
        h.record("ni", "", None);
        assert!(h.lookup_unigrams("ni").is_empty());

        h.record("NI", "你", Some("我"));
        assert!(h.unigram_boost("ni", "你") > 0.0);
        assert_eq!(h.unigram_boost("ni", "尼"), 0.0);
        assert!(h.bigram_boost("我", "你") > 0.0);
        assert_eq!(h.bigram_boost("他", "你"), 0.0);
    }

    #[test]
    fn record_and_load_purge_sensitive_entries() {
        let mut h = UserHistory::new();
        h.record("mima", "密码是 abc12345", None);
        h.record("ghp_1234567890abcdefghijklmnopqrstuv", "你", None);
        assert!(h.lookup_unigrams("mima").is_empty());
        h.record("ni", "你", Some("4111 1111 1111 1111"));
        assert!(h.unigram_boost("ni", "你") > 0.0);
        assert_eq!(h.bigram_boost("4111 1111 1111 1111", "你"), 0.0);
        let parsed = UserHistory::parse(
            "U\tni\t你\t2\t5\nU\tmima\t密码是 abc12345\t1\t6\nB\t4111 1111 1111 1111\t你\t3\n",
        );
        assert_eq!(parsed.lookup_unigrams("ni").len(), 1);
        assert!(parsed.lookup_unigrams("mima").is_empty());
        assert_eq!(parsed.bigram_boost("4111 1111 1111 1111", "你"), 0.0);
    }

    #[test]
    fn save_load_roundtrip_in_temp_folder() {
        let dir = temp_dir("roundtrip");
        // Nested path: save must create missing parent folders.
        let path = dir.join("nested").join("user.tsv");

        let mut h = UserHistory::new();
        h.record("ni hao", "你好", None);
        h.record("ni hao", "你好", Some("说"));
        h.record("shi jie", "世界", Some("你好"));
        h.save_to_file(&path).unwrap();

        let loaded = UserHistory::load_from_file(&path).unwrap();
        for (r, w) in [("ni hao", "你好"), ("shi jie", "世界")] {
            assert!((loaded.unigram_boost(r, w) - h.unigram_boost(r, w)).abs() < 1e-9);
        }
        assert!(
            (loaded.bigram_boost("你好", "世界") - h.bigram_boost("你好", "世界")).abs() < 1e-9
        );
        assert!((loaded.bigram_boost("说", "你好") - h.bigram_boost("说", "你好")).abs() < 1e-9);
        assert_eq!(loaded.lookup_unigrams("ni hao").len(), 1);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_missing_file_is_empty_and_garbage_lines_skipped() {
        let dir = temp_dir("garbage");
        let missing = dir.join("none.tsv");
        assert!(UserHistory::load_from_file(&missing)
            .unwrap()
            .lookup_unigrams("ni")
            .is_empty());

        let path = dir.join("g.tsv");
        fs::write(
            &path,
            "junk\nU\tni\t你\tnotanumber\t1\nU\tni\t你\t2\t5\nB\ta\tb\t3\n",
        )
        .unwrap();
        let h = UserHistory::load_from_file(&path).unwrap();
        assert_eq!(h.lookup_unigrams("ni").len(), 1);
        assert!(h.bigram_boost("a", "b") > 0.0);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn repeated_selection_does_not_decrease_boost_and_orders_unigrams() {
        let mut h = UserHistory::new();
        h.record("ni", "你", None);
        let once = h.unigram_boost("ni", "你");
        h.record("ni", "你", None);
        h.record("ni", "你", None);
        assert!(h.unigram_boost("ni", "你") >= once);
        h.record("ni", "尼", None);
        let words: Vec<&str> = h.lookup_unigrams("ni").iter().map(|(w, _)| *w).collect();
        assert!(words.contains(&"你") && words.contains(&"尼"));
        assert!(h.unigram_boost("ni", "你") >= h.unigram_boost("ni", "尼"));
    }

    #[test]
    fn recency_breaks_ties_and_load_restores_sequence() {
        let mut h = UserHistory::new();
        h.record("ni", "你", None);
        h.record("ni", "尼", None);
        // Equal counts: the more recently chosen word ranks first.
        assert!(h.unigram_boost("ni", "尼") > h.unigram_boost("ni", "你"));
        assert_eq!(h.lookup_unigrams("ni")[0].0, "尼");

        let dir = temp_dir("seq");
        let path = dir.join("u.tsv");
        h.save_to_file(&path).unwrap();
        let mut loaded = UserHistory::load_from_file(&path).unwrap();
        // A new record after loading must be considered newer than all loaded ones.
        loaded.record("ni", "泥", None);
        assert_eq!(loaded.lookup_unigrams("ni")[0].0, "泥");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn tabs_and_newlines_are_sanitised_on_save() {
        let dir = temp_dir("sanitise");
        let path = dir.join("u.tsv");
        let mut h = UserHistory::new();
        h.record("ni", "a\tb\nc", None);
        h.save_to_file(&path).unwrap();
        let loaded = UserHistory::load_from_file(&path).unwrap();
        assert_eq!(loaded.lookup_unigrams("ni").len(), 1);
        assert_eq!(loaded.lookup_unigrams("ni")[0].0, "a b c");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn reading_is_case_insensitive_and_lookup_matches_boost() {
        let mut h = UserHistory::new();
        h.record("NI Hao", "你好", None);
        let hits = h.lookup_unigrams("ni hao");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].0, "你好");
        assert!((hits[0].1 - h.unigram_boost("NI HAO", "你好")).abs() < 1e-12);
        assert_eq!(h.unigram_boost("ni hao", "other"), 0.0);
        assert!(h.lookup_unigrams("ni").is_empty());
    }

    #[test]
    fn bigram_boost_requires_nonempty_prev_and_grows() {
        let mut h = UserHistory::new();
        h.record("hao", "好", Some(""));
        assert_eq!(h.bigram_boost("", "好"), 0.0);
        h.record("hao", "好", Some("你"));
        let one = h.bigram_boost("你", "好");
        assert!(one > 0.0);
        h.record("hao", "好", Some("你"));
        assert!(h.bigram_boost("你", "好") > one);
        assert_eq!(h.bigram_boost("好", "你"), 0.0);
    }

    use crate::secure_store::{KeyError, KeyFileProvider, KeyringProvider, StaticKey, KEY_LEN};

    fn sample() -> UserHistory {
        let mut h = UserHistory::new();
        h.record("ni", "你", None);
        h.record("hao", "好", Some("你"));
        h
    }

    #[test]
    fn encrypted_roundtrip_hides_plaintext() {
        let dir = temp_dir("enc");
        let p = dir.join(LEARNING_FILE_NAME);
        let keys = StaticKey([3u8; KEY_LEN]);
        sample().save_with(&p, &keys).unwrap();
        let raw = fs::read(&p).unwrap();
        assert!(is_container(&raw));
        assert!(!String::from_utf8_lossy(&raw).contains("hao"));
        let h = UserHistory::load_with(&p, &keys).unwrap();
        assert_eq!(h.lookup_unigrams("ni").len(), 1);
        assert!(h.bigram_boost("你", "好") > 0.0);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(&p).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn wrong_key_and_tamper_back_up_and_start_fresh() {
        let dir = temp_dir("bad");
        let p = dir.join(LEARNING_FILE_NAME);
        sample().save_with(&p, &StaticKey([1u8; KEY_LEN])).unwrap();
        let h = UserHistory::load_with(&p, &StaticKey([2u8; KEY_LEN])).unwrap();
        assert!(h.lookup_unigrams("ni").is_empty());
        assert!(!p.exists());
        assert!(dir.join("user_learning.kbl.bak").exists());

        let keys = StaticKey([1u8; KEY_LEN]);
        sample().save_with(&p, &keys).unwrap();
        let mut raw = fs::read(&p).unwrap();
        let n = raw.len();
        raw[n - 3] ^= 0xff;
        fs::write(&p, raw).unwrap();
        assert!(UserHistory::load_with(&p, &keys)
            .unwrap()
            .lookup_unigrams("ni")
            .is_empty());
        assert!(dir.join("user_learning.kbl.bak").exists());
        // Fresh start can be saved again.
        sample().save_with(&p, &keys).unwrap();
        assert_eq!(
            UserHistory::load_with(&p, &keys)
                .unwrap()
                .lookup_unigrams("ni")
                .len(),
            1
        );
        let _ = fs::remove_dir_all(&dir);
    }

    /// Key source that is reachable but empty, or (`down`) temporarily failing.
    struct Flaky {
        keys: Vec<[u8; KEY_LEN]>,
        down: bool,
    }
    impl KeyProvider for Flaky {
        fn existing_keys(&self) -> Result<Vec<[u8; KEY_LEN]>, KeyError> {
            if self.down {
                Err(KeyError("locked".into()))
            } else {
                Ok(self.keys.clone())
            }
        }
        fn create_key(&self) -> Result<[u8; KEY_LEN], KeyError> {
            Ok([0xee; KEY_LEN])
        }
    }

    #[test]
    fn unavailable_key_keeps_file_and_disables_persistence() {
        let dir = temp_dir("nokey");
        let p = dir.join(LEARNING_FILE_NAME);
        sample().save_with(&p, &StaticKey([1u8; KEY_LEN])).unwrap();
        let before = fs::read(&p).unwrap();
        let down = Flaky {
            keys: vec![],
            down: true,
        };
        let mut h = UserHistory::load_with(&p, &down).unwrap();
        assert!(h.persistence_disabled());
        assert!(h.lookup_unigrams("ni").is_empty());
        h.record("x", "y", None); // learning still works in memory
        assert_eq!(h.lookup_unigrams("x").len(), 1);
        assert!(h.save_with(&p, &StaticKey([7u8; KEY_LEN])).is_ok(), "no-op");
        assert_eq!(fs::read(&p).unwrap(), before, "ciphertext untouched");
        assert!(!dir.join("user_learning.kbl.bak").exists());
        // Once the key is back everything is still there.
        let back = UserHistory::load_with(&p, &StaticKey([1u8; KEY_LEN])).unwrap();
        assert_eq!(back.lookup_unigrams("ni").len(), 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_without_key_fails_and_does_not_mint_over_ciphertext() {
        let dir = temp_dir("nomint");
        let p = dir.join(LEARNING_FILE_NAME);
        sample().save_with(&p, &StaticKey([1u8; KEY_LEN])).unwrap();
        let before = fs::read(&p).unwrap();
        let empty = Flaky {
            keys: vec![],
            down: false,
        };
        assert!(sample().save_with(&p, &empty).is_err());
        assert_eq!(fs::read(&p).unwrap(), before);
        let down = Flaky {
            keys: vec![],
            down: true,
        };
        assert!(sample().save_with(&p, &down).is_err());
        assert_eq!(fs::read(&p).unwrap(), before);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn every_key_source_is_tried_before_quarantine() {
        let dir = temp_dir("multikey");
        let p = dir.join(LEARNING_FILE_NAME);
        sample().save_with(&p, &StaticKey([2u8; KEY_LEN])).unwrap();
        let both = Flaky {
            keys: vec![[1u8; KEY_LEN], [2u8; KEY_LEN]],
            down: false,
        };
        let h = UserHistory::load_with(&p, &both).unwrap();
        assert_eq!(h.lookup_unigrams("ni").len(), 1);
        assert!(!dir.join("user_learning.kbl.bak").exists());
        // The next save uses the preferred (first) key.
        h.save_with(&p, &both).unwrap();
        assert!(
            UserHistory::load_with(&p, &StaticKey([1u8; KEY_LEN]))
                .unwrap()
                .lookup_unigrams("ni")
                .len()
                == 1
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn no_key_anywhere_for_existing_ciphertext_quarantines_then_mints() {
        let dir = temp_dir("lostkey");
        let p = dir.join(LEARNING_FILE_NAME);
        sample().save_with(&p, &StaticKey([2u8; KEY_LEN])).unwrap();
        let empty = Flaky {
            keys: vec![],
            down: false,
        };
        let mut h = UserHistory::load_with(&p, &empty).unwrap();
        assert!(!h.persistence_disabled());
        assert!(dir.join("user_learning.kbl.bak").exists());
        h.record("a", "b", None);
        h.save_with(&p, &empty).unwrap();
        assert!(is_container(&fs::read(&p).unwrap()));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn in_place_plaintext_migration_encrypts_and_leaves_no_temp() {
        let dir = temp_dir("inplace");
        let p = dir.join("custom_history.tsv");
        fs::write(&p, "U\tni\t你\t2\t5\nB\ta\tb\t3\n").unwrap();
        let keys = StaticKey([6u8; KEY_LEN]);
        let h = UserHistory::load_with(&p, &keys).unwrap();
        assert_eq!(h.lookup_unigrams("ni").len(), 1);
        let raw = fs::read(&p).unwrap();
        assert!(is_container(&raw));
        assert!(!String::from_utf8_lossy(&raw).contains("ni\t"));
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        let again = UserHistory::load_with(&p, &keys).unwrap();
        assert!(again.bigram_boost("a", "b") > 0.0);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn in_place_migration_with_unavailable_key_keeps_plaintext_and_disables_saving() {
        let dir = temp_dir("inplace-down");
        let p = dir.join("custom_history.tsv");
        fs::write(&p, "U\tni\t你\t2\t5\n").unwrap();
        let down = Flaky {
            keys: vec![],
            down: true,
        };
        let h = UserHistory::load_with(&p, &down).unwrap();
        assert_eq!(h.lookup_unigrams("ni").len(), 1, "data loaded");
        assert!(h.persistence_disabled());
        assert_eq!(fs::read(&p).unwrap(), "U\tni\t你\t2\t5\n".as_bytes());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn truncated_container_is_recovered() {
        let dir = temp_dir("trunc");
        let p = dir.join(LEARNING_FILE_NAME);
        fs::write(&p, b"KBLN\x01").unwrap();
        let keys = StaticKey([1u8; KEY_LEN]);
        assert!(UserHistory::load_with(&p, &keys)
            .unwrap()
            .lookup_unigrams("ni")
            .is_empty());
        assert!(dir.join("user_learning.kbl.bak").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn migrates_legacy_user_db_and_removes_plaintext() {
        for legacy_name in ["user.db", "user_history.db"] {
            let dir = temp_dir(&format!("mig-{legacy_name}"));
            let legacy = dir.join(legacy_name);
            fs::write(&legacy, "U\tni\t你\t2\t5\nB\ta\tb\t3\n").unwrap();
            let keys = StaticKey([9u8; KEY_LEN]);
            // Frontends pass the new name; the legacy sibling is found.
            let new_path = dir.join(LEARNING_FILE_NAME);
            let h = UserHistory::load_with(&new_path, &keys).unwrap();
            assert_eq!(h.lookup_unigrams("ni").len(), 1);
            assert!(h.bigram_boost("a", "b") > 0.0);
            assert!(!legacy.exists(), "plaintext must be removed");
            assert!(is_container(&fs::read(&new_path).unwrap()));
            let again = UserHistory::load_with(&new_path, &keys).unwrap();
            assert_eq!(again.lookup_unigrams("ni").len(), 1);
            let _ = fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn legacy_path_passed_directly_is_migrated() {
        let dir = temp_dir("legacy-direct");
        let legacy = dir.join("user.db");
        fs::write(&legacy, "U\tni\t你\t1\t1\n").unwrap();
        let keys = StaticKey([9u8; KEY_LEN]);
        let h = UserHistory::load_with(&legacy, &keys).unwrap();
        assert_eq!(h.lookup_unigrams("ni").len(), 1);
        assert!(!legacy.exists());
        assert!(dir.join(LEARNING_FILE_NAME).exists());
        // Saving through the legacy path writes the new file, not user.db.
        h.save_with(&legacy, &keys).unwrap();
        assert!(!legacy.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn existing_encrypted_file_wins_and_stale_plaintext_is_removed_on_save() {
        let dir = temp_dir("both");
        let keys = StaticKey([4u8; KEY_LEN]);
        let new_path = dir.join(LEARNING_FILE_NAME);
        sample().save_with(&new_path, &keys).unwrap();
        fs::write(dir.join("user.db"), "U\tx\ty\t1\t1\n").unwrap();
        let h = UserHistory::load_with(&new_path, &keys).unwrap();
        assert!(h.lookup_unigrams("x").is_empty());
        h.save_with(&new_path, &keys).unwrap();
        assert!(!dir.join("user.db").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn garbage_legacy_file_is_backed_up() {
        let dir = temp_dir("garbage-legacy");
        fs::write(dir.join("user.db"), "this is not a learning file\n").unwrap();
        let keys = StaticKey([4u8; KEY_LEN]);
        let h = UserHistory::load_with(&dir.join(LEARNING_FILE_NAME), &keys).unwrap();
        assert!(h.lookup_unigrams("ni").is_empty());
        assert!(dir.join("user.db.bak").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn default_provider_roundtrips_via_in_memory_keyring() {
        let dir = temp_dir("keyfile-default");
        let p = dir.join(LEARNING_FILE_NAME);
        sample().save_to_file(&p).unwrap();
        assert!(
            !KeyFileProvider::path_for(&p).exists(),
            "test keyring is in memory, no key file"
        );
        assert_eq!(
            UserHistory::load_from_file(&p)
                .unwrap()
                .lookup_unigrams("ni")
                .len(),
            1
        );
        let _ = fs::remove_dir_all(&dir);
    }

    fn locked_keyring_with_stale_key_file(
        dir: &Path,
    ) -> (
        crate::secure_store::mock::MockStore,
        KeyringProvider,
        PathBuf,
    ) {
        use crate::secure_store::mock::MockStore;
        use crate::secure_store::SecretStore;
        let store = MockStore::default();
        let kp = KeyringProvider::new(
            Box::new(store.clone()),
            KeyFileProvider::new(dir.join("k.key")),
        );
        // Ciphertext sealed with the keyring key; an unrelated stale key file.
        store.set(&[0x11u8; KEY_LEN]).unwrap();
        let path = dir.join(LEARNING_FILE_NAME);
        sample().save_with(&path, &kp).unwrap();
        KeyFileProvider::new(dir.join("k.key"))
            .create_key()
            .unwrap();
        (store, kp, path)
    }

    #[test]
    fn locked_keyring_with_stale_key_file_never_quarantines() {
        use std::sync::atomic::Ordering;
        let dir = temp_dir("locked-stale");
        let (store, kp, path) = locked_keyring_with_stale_key_file(&dir);
        let before = fs::read(&path).unwrap();
        store.locked.store(true, Ordering::SeqCst);
        let h = UserHistory::load_with(&path, &kp).unwrap();
        assert!(h.persistence_disabled());
        assert!(h.save_with(&path, &kp).is_ok());
        assert_eq!(fs::read(&path).unwrap(), before, "file untouched");
        assert!(!dir.join("user_learning.kbl.bak").exists());
        // Unlocked again: data is intact and readable.
        store.locked.store(false, Ordering::SeqCst);
        let h = UserHistory::load_with(&path, &kp).unwrap();
        assert!(!h.persistence_disabled());
        assert_eq!(h.lookup_unigrams("ni").len(), 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn quarantine_only_when_every_source_readable_and_none_decrypts() {
        let dir = temp_dir("quarantine-all");
        let path = dir.join(LEARNING_FILE_NAME);
        sample()
            .save_with(&path, &StaticKey([1u8; KEY_LEN]))
            .unwrap();
        let h = UserHistory::load_with(&path, &StaticKey([2u8; KEY_LEN])).unwrap();
        assert!(!h.persistence_disabled());
        assert!(dir.join("user_learning.kbl.bak").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn unreadable_ciphertext_is_not_treated_as_absent() {
        // A directory where the file should be: open succeeds, read fails (not NotFound).
        let dir = temp_dir("unreadable-ct");
        let p = dir.join("x.kbl");
        fs::create_dir_all(&p).unwrap();
        assert!(has_ciphertext(&p).is_err());
        assert!(!has_ciphertext(&dir.join("missing")).unwrap());
        let short = dir.join("short");
        fs::write(&short, b"KB").unwrap();
        assert!(!has_ciphertext(&short).unwrap());
        assert!(sample()
            .write_encrypted(&p, &StaticKey([3u8; KEY_LEN]), false)
            .is_err());
        let _ = fs::remove_dir_all(&dir);
    }
}
