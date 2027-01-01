//! Local daily aggregate typing counters.
//!
//! Approved by the user 2026-12-13 as *local aggregates only*: no words, no
//! readings, no app names, no timestamps finer than a host-injected day
//! number, and no network/cloud path anywhere in this module. Diagnostics
//! (crashes, stalls) go through the incident inbox, not keyboard storage.
//! Sensitive-field mode records nothing at all (enforced by the engine).

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use crate::secure_store::{is_container, key_for_write, open, seal, write_atomic, KeyProvider};
use crate::types::{CandidateSource, CoreError, PinyinScheme};

/// Days of history retained (including the current day).
pub const RETAIN_DAYS: i64 = 90;

/// Aggregate counters for one day. Contains no text of any kind.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DayStats {
    /// Host-injected day number (e.g. days since epoch, local time).
    pub day: i64,
    /// Commits made in ZH mode.
    pub commits_zh: u64,
    /// Commits reported by the host in EN mode (`note_en_commit`).
    pub commits_en: u64,
    /// Commits by typing scheme id (quanpin, microsoft, xiaohe, natural).
    pub commits_by_scheme: [u64; 4],
    /// Commits by candidate source (dictionary, user history, English
    /// inline, raw ASCII, emoji, snippet).
    pub commits_by_source: [u64; 6],
    /// Selected candidate rank buckets: 0, 1, 2, 3, 4, 5+.
    pub rank_buckets: [u64; 6],
    /// Compositions started (first key of a new composition).
    pub compositions_started: u64,
    /// Compositions cancelled without committing (Escape, mode/scheme
    /// switch, entering sensitive mode).
    pub compositions_cancelled: u64,
    /// Raw ASCII commits (Enter on a composition).
    pub raw_commits: u64,
    /// Backspaces pressed inside a composition.
    pub backspaces_in_composition: u64,
    /// Backspaces reported by the host outside composition.
    pub external_backspaces: u64,
    /// Candidate paging events that changed the page.
    pub paging_events: u64,
    /// Composition length buckets (raw keys): 1, 2-3, 4-6, 7-10, 11+.
    pub composition_len_buckets: [u64; 5],
    /// Commit length buckets (chars): 1, 2-3, 4-8, 9-16, 17+.
    pub commit_len_buckets: [u64; 5],
    /// Commits made while any fuzzy-Pinyin rule was enabled.
    pub fuzzy_commits: u64,
}

fn len_bucket(n: usize, cuts: [usize; 4]) -> usize {
    cuts.iter().position(|&c| n <= c).unwrap_or(4)
}

impl DayStats {
    /// New empty counters for `day`.
    pub fn new(day: i64) -> Self {
        Self { day, ..Self::default() }
    }

    fn note_commit(
        &mut self,
        scheme: PinyinScheme,
        source: Option<CandidateSource>,
        rank: Option<usize>,
        composition_len: usize,
        commit_chars: usize,
        fuzzy: bool,
    ) {
        self.commits_zh += 1;
        self.commits_by_scheme[scheme.id() as usize] += 1;
        if let Some(src) = source {
            self.commits_by_source[source_index(src)] += 1;
        }
        if let Some(r) = rank {
            self.rank_buckets[r.min(5)] += 1;
        }
        if composition_len > 0 {
            self.composition_len_buckets[len_bucket(composition_len, [1, 3, 6, 10])] += 1;
        }
        if commit_chars > 0 {
            self.commit_len_buckets[len_bucket(commit_chars, [1, 3, 8, 16])] += 1;
        }
        if fuzzy {
            self.fuzzy_commits += 1;
        }
    }

    fn to_json(&self) -> String {
        fn arr<const N: usize>(a: &[u64; N]) -> String {
            let parts: Vec<String> = a.iter().map(|v| v.to_string()).collect();
            format!("[{}]", parts.join(","))
        }
        format!(
            "{{\"day\":{},\"commitsZh\":{},\"commitsEn\":{},\"commitsByScheme\":{},\
             \"commitsBySource\":{},\"rankBuckets\":{},\"compositionsStarted\":{},\
             \"compositionsCancelled\":{},\"rawCommits\":{},\"backspacesInComposition\":{},\
             \"externalBackspaces\":{},\"pagingEvents\":{},\"compositionLenBuckets\":{},\
             \"commitLenBuckets\":{},\"fuzzyCommits\":{}}}",
            self.day,
            self.commits_zh,
            self.commits_en,
            arr(&self.commits_by_scheme),
            arr(&self.commits_by_source),
            arr(&self.rank_buckets),
            self.compositions_started,
            self.compositions_cancelled,
            self.raw_commits,
            self.backspaces_in_composition,
            self.external_backspaces,
            self.paging_events,
            arr(&self.composition_len_buckets),
            arr(&self.commit_len_buckets),
            self.fuzzy_commits,
        )
    }

    /// Add another day's counters into this one (window aggregation).
    fn add(&mut self, other: &DayStats) {
        self.commits_zh += other.commits_zh;
        self.commits_en += other.commits_en;
        for (a, b) in self.commits_by_scheme.iter_mut().zip(other.commits_by_scheme) { *a += b; }
        for (a, b) in self.commits_by_source.iter_mut().zip(other.commits_by_source) { *a += b; }
        for (a, b) in self.rank_buckets.iter_mut().zip(other.rank_buckets) { *a += b; }
        self.compositions_started += other.compositions_started;
        self.compositions_cancelled += other.compositions_cancelled;
        self.raw_commits += other.raw_commits;
        self.backspaces_in_composition += other.backspaces_in_composition;
        self.external_backspaces += other.external_backspaces;
        self.paging_events += other.paging_events;
        for (a, b) in self.composition_len_buckets.iter_mut().zip(other.composition_len_buckets) { *a += b; }
        for (a, b) in self.commit_len_buckets.iter_mut().zip(other.commit_len_buckets) { *a += b; }
        self.fuzzy_commits += other.fuzzy_commits;
    }

    /// One TSV line: day then every counter in declaration order.
    fn serialize(&self) -> String {
        let mut fields = vec![self.day.to_string()];
        let mut push = |v: u64| fields.push(v.to_string());
        push(self.commits_zh);
        push(self.commits_en);
        self.commits_by_scheme.iter().for_each(|&v| push(v));
        self.commits_by_source.iter().for_each(|&v| push(v));
        self.rank_buckets.iter().for_each(|&v| push(v));
        push(self.compositions_started);
        push(self.compositions_cancelled);
        push(self.raw_commits);
        push(self.backspaces_in_composition);
        push(self.external_backspaces);
        push(self.paging_events);
        self.composition_len_buckets.iter().for_each(|&v| push(v));
        self.commit_len_buckets.iter().for_each(|&v| push(v));
        push(self.fuzzy_commits);
        fields.join("\t")
    }

    fn parse(line: &str) -> Option<Self> {
        let nums: Vec<i64> = line
            .split('\t')
            .map(|p| p.parse::<i64>().ok())
            .collect::<Option<Vec<_>>>()?;
        // day + 2 + 4 + 6 + 6 + 6 + 5 + 5 + 1
        if nums.len() != 36 || nums[1..].iter().any(|&v| v < 0) {
            return None;
        }
        let u = |i: usize| nums[i] as u64;
        let mut s = DayStats::new(nums[0]);
        s.commits_zh = u(1);
        s.commits_en = u(2);
        s.commits_by_scheme.copy_from_slice(&nums[3..7].iter().map(|&v| v as u64).collect::<Vec<_>>());
        s.commits_by_source.copy_from_slice(&nums[7..13].iter().map(|&v| v as u64).collect::<Vec<_>>());
        s.rank_buckets.copy_from_slice(&nums[13..19].iter().map(|&v| v as u64).collect::<Vec<_>>());
        s.compositions_started = u(19);
        s.compositions_cancelled = u(20);
        s.raw_commits = u(21);
        s.backspaces_in_composition = u(22);
        s.external_backspaces = u(23);
        s.paging_events = u(24);
        s.composition_len_buckets
            .copy_from_slice(&nums[25..30].iter().map(|&v| v as u64).collect::<Vec<_>>());
        s.commit_len_buckets
            .copy_from_slice(&nums[30..35].iter().map(|&v| v as u64).collect::<Vec<_>>());
        s.fuzzy_commits = u(35);
        Some(s)
    }
}

fn source_index(src: CandidateSource) -> usize {
    match src {
        CandidateSource::Dictionary => 0,
        CandidateSource::UserHistory => 1,
        CandidateSource::EnglishInline => 2,
        CandidateSource::RawAscii => 3,
        CandidateSource::Emoji => 4,
        CandidateSource::Snippet => 5,
    }
}

/// Per-day aggregate store. Inert until the host injects a current day.
#[derive(Debug, Clone, Default)]
pub struct StatsStore {
    days: BTreeMap<i64, DayStats>,
    current_day: Option<i64>,
}

impl StatsStore {
    /// Empty store with no current day.
    pub fn new() -> Self {
        Self::default()
    }

    /// Set the host's current local day; prunes beyond [`RETAIN_DAYS`].
    pub fn set_current_day(&mut self, day: i64) {
        self.current_day = Some(day);
        self.days.entry(day).or_insert_with(|| DayStats::new(day));
        self.prune();
    }

    /// Current day, if the host has injected one.
    pub fn current_day(&self) -> Option<i64> {
        self.current_day
    }

    fn prune(&mut self) {
        if let Some(today) = self.current_day {
            let cutoff = today - (RETAIN_DAYS - 1);
            self.days.retain(|d, _| *d >= cutoff && *d <= today);
        }
    }

    fn today(&mut self) -> Option<&mut DayStats> {
        let day = self.current_day?;
        Some(self.days.entry(day).or_insert_with(|| DayStats::new(day)))
    }

    /// Record a ZH-mode commit (candidate selection or raw commit).
    pub fn note_zh_commit(
        &mut self,
        scheme: PinyinScheme,
        source: Option<CandidateSource>,
        rank: Option<usize>,
        composition_len: usize,
        commit_chars: usize,
        fuzzy: bool,
    ) {
        if let Some(d) = self.today() {
            d.note_commit(scheme, source, rank, composition_len, commit_chars, fuzzy);
        }
    }

    /// Record a raw ASCII commit (also counts as a ZH commit).
    pub fn note_raw_commit(
        &mut self,
        scheme: PinyinScheme,
        composition_len: usize,
        commit_chars: usize,
        fuzzy: bool,
    ) {
        if let Some(d) = self.today() {
            d.raw_commits += 1;
            d.note_commit(
                scheme,
                Some(CandidateSource::RawAscii),
                None,
                composition_len,
                commit_chars,
                fuzzy,
            );
        }
    }

    /// Host-reported EN commit of `chars` characters (word/line granularity
    /// is the host's choice; only the length bucket is kept).
    pub fn note_en_commit(&mut self, chars: usize) {
        if let Some(d) = self.today() {
            d.commits_en += 1;
            if chars > 0 {
                d.commit_len_buckets[len_bucket(chars, [1, 3, 8, 16])] += 1;
            }
        }
    }

    /// A new composition started.
    pub fn note_composition_started(&mut self) {
        if let Some(d) = self.today() {
            d.compositions_started += 1;
        }
    }

    /// A composition was cancelled without committing.
    pub fn note_composition_cancelled(&mut self) {
        if let Some(d) = self.today() {
            d.compositions_cancelled += 1;
        }
    }

    /// Backspace inside a composition.
    pub fn note_backspace_in_composition(&mut self) {
        if let Some(d) = self.today() {
            d.backspaces_in_composition += 1;
        }
    }

    /// Host-reported backspaces outside composition.
    pub fn note_external_backspaces(&mut self, count: u64) {
        if let Some(d) = self.today() {
            d.external_backspaces += count;
        }
    }

    /// Candidate page changed.
    pub fn note_paging(&mut self) {
        if let Some(d) = self.today() {
            d.paging_events += 1;
        }
    }

    /// All retained days, oldest first.
    pub fn snapshot(&self) -> Vec<DayStats> {
        self.days.values().cloned().collect()
    }

    /// JSON array of retained days, oldest first. Counters only.
    pub fn snapshot_json(&self) -> String {
        let parts: Vec<String> = self.days.values().map(|d| d.to_json()).collect();
        format!("[{}]", parts.join(","))
    }

    /// Aggregated counters over the last `window_days` days ending at the
    /// current day (or the latest retained day if none was injected).
    /// Returns the summed counters plus how many retained days had data.
    pub fn summary_window(&self, window_days: i64) -> (DayStats, usize) {
        let anchor = self.current_day.or_else(|| self.days.keys().next_back().copied()).unwrap_or(0);
        let from = anchor - (window_days.max(1) - 1);
        let mut total = DayStats::new(anchor);
        let mut days_with_data = 0usize;
        for d in self.days.values().filter(|d| d.day >= from && d.day <= anchor) {
            total.add(d);
            days_with_data += 1;
        }
        (total, days_with_data)
    }

    /// JSON object with aggregated windows (today / last 7 / last 30 /
    /// retained) for host stats screens. Counters only, same fields as
    /// [`StatsStore::snapshot_json`] per window plus `label`, `windowDays`
    /// and `daysWithData`. Hosts derive rates (top-1, corrections/100, ...)
    /// from these sums; the raw per-day export stays `snapshot_json`.
    pub fn summary_json(&self) -> String {
        let anchor = self.current_day.or_else(|| self.days.keys().next_back().copied()).unwrap_or(0);
        let windows = [("today", 1i64), ("last7", 7), ("last30", 30), ("retained", RETAIN_DAYS)];
        let parts: Vec<String> = windows.iter().map(|(label, days)| {
            let (total, with_data) = self.summary_window(*days);
            let body = total.to_json();
            format!(
                "{{\"label\":\"{label}\",\"windowDays\":{days},\"daysWithData\":{with_data},{}",
                &body[1..]
            )
        }).collect();
        format!("{{\"generatedDay\":{anchor},\"windows\":[{}]}}", parts.join(","))
    }

    fn serialize(&self) -> String {
        self.days
            .values()
            .map(|d| d.serialize())
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn parse(content: &str) -> Self {
        let mut store = Self::new();
        for line in content.lines() {
            if let Some(d) = DayStats::parse(line) {
                store.days.insert(d.day, d);
            }
        }
        store
    }

    /// Load encrypted stats; missing file means empty, unreadable/corrupt
    /// means empty (counters are disposable; never block typing on them).
    pub fn load_with(path: &Path, keys: &dyn KeyProvider) -> Self {
        let Ok(bytes) = fs::read(path) else {
            return Self::new();
        };
        if !is_container(&bytes) {
            return Self::new();
        }
        let Ok(candidates) = keys.existing_keys() else {
            return Self::new();
        };
        candidates
            .iter()
            .find_map(|k| open(k, &bytes).ok())
            .and_then(|pt| String::from_utf8(pt).ok())
            .map(|text| Self::parse(&text))
            .unwrap_or_default()
    }

    /// Encrypt and atomically write retained days.
    pub fn save_with(&self, path: &Path, keys: &dyn KeyProvider) -> Result<(), CoreError> {
        let ciphertext_exists = fs::read(path).map(|b| is_container(&b)).unwrap_or(false);
        let key = key_for_write(keys, ciphertext_exists)
            .map_err(|e| CoreError::Io(std::io::Error::other(e.to_string())))?;
        let sealed = seal(&key, self.serialize().as_bytes());
        write_atomic(path, &sealed)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secure_store::StaticKey;

    #[test]
    fn counters_and_json_have_no_text() {
        let mut s = StatsStore::new();
        // Inert before a day is injected.
        s.note_composition_started();
        assert!(s.snapshot().is_empty());
        s.set_current_day(20_000);
        s.note_composition_started();
        s.note_zh_commit(PinyinScheme::Quanpin, Some(CandidateSource::Dictionary), Some(0), 5, 2, false);
        s.note_raw_commit(PinyinScheme::Microsoft, 4, 4, true);
        s.note_en_commit(5);
        s.note_external_backspaces(3);
        s.note_paging();
        let snap = s.snapshot();
        assert_eq!(snap.len(), 1);
        let d = &snap[0];
        assert_eq!(d.commits_zh, 2);
        assert_eq!(d.commits_en, 1);
        assert_eq!(d.raw_commits, 1);
        assert_eq!(d.rank_buckets[0], 1);
        assert_eq!(d.fuzzy_commits, 1);
        assert_eq!(d.external_backspaces, 3);
        let json = s.snapshot_json();
        assert!(json.contains("\"day\":20000"));
        assert!(json.contains("\"commitsZh\":2"));
    }

    #[test]
    fn summary_windows_aggregate() {
        let mut s = StatsStore::new();
        s.set_current_day(20_000);
        s.note_zh_commit(PinyinScheme::Quanpin, Some(CandidateSource::Dictionary), Some(0), 5, 2, false);
        s.set_current_day(20_005);
        s.note_zh_commit(PinyinScheme::Quanpin, Some(CandidateSource::Dictionary), Some(2), 5, 2, false);
        s.note_zh_commit(PinyinScheme::Quanpin, Some(CandidateSource::UserHistory), Some(0), 5, 2, false);
        let (today, n) = s.summary_window(1);
        assert_eq!((today.commits_zh, n), (2, 1));
        assert_eq!(today.rank_buckets[0], 1);
        let (week, n) = s.summary_window(7);
        assert_eq!((week.commits_zh, n), (3, 2));
        assert_eq!(week.rank_buckets[0], 2);
        let json = s.summary_json();
        assert!(json.contains("\"generatedDay\":20005"), "{json}");
        assert!(json.contains("\"label\":\"last7\""));
        assert!(json.contains("\"daysWithData\":2"));
    }

    #[test]
    fn retention_prunes_to_90_days() {
        let mut s = StatsStore::new();
        s.set_current_day(1_000);
        s.set_current_day(1_000 + 89);
        assert_eq!(s.snapshot().len(), 2);
        s.set_current_day(1_000 + 90);
        let days: Vec<i64> = s.snapshot().iter().map(|d| d.day).collect();
        assert_eq!(days, vec![1_089, 1_090]);
    }

    #[test]
    fn encrypted_roundtrip() {
        crate::secure_store::use_in_memory_keyring();
        let dir = std::env::temp_dir().join(format!("kb-stats-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("stats.kbl");
        let keys = StaticKey([7u8; 32]);
        let mut s = StatsStore::new();
        s.set_current_day(20_001);
        s.note_zh_commit(PinyinScheme::Xiaohe, Some(CandidateSource::Snippet), Some(0), 3, 12, false);
        s.save_with(&path, &keys).unwrap();
        let raw = fs::read(&path).unwrap();
        assert!(is_container(&raw));
        let loaded = StatsStore::load_with(&path, &keys);
        assert_eq!(loaded.snapshot(), s.snapshot());
        let _ = fs::remove_dir_all(&dir);
    }
}
