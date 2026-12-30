//! The IME [`Engine`]: key handling, composition, ranking, and utilities.

use std::collections::HashMap;
use std::fs;
use std::sync::Arc;

use crate::decoder::{decode_candidates, extract_last_word};
use crate::dict::Dictionary;
use crate::emoji::{builtin_catalog, search_catalog};
use crate::learning::UserHistory;
use crate::pinyin::segment_pinyin;
use crate::punctuation::PunctuationMapper;
use crate::scrub::contains_sensitive;
use crate::snippets::{Snippet, SnippetStore};
use crate::stats::{DayStats, StatsStore};
use crate::secure_store::{default_provider, KeyProvider};
use crate::shuangpin;
use crate::types::{
    Candidate, CandidateSource, CoreError, EmojiCategory, EmojiEntry, EngineConfig, EngineOutput,
    FuzzyConfig, InputMode, KeyCode, KeyEvent, PinyinScheme, Reranker,
};

/// Core bilingual (EN + Simplified Chinese Pinyin) IME engine.
pub struct Engine {
    config: EngineConfig,
    mode: InputMode,
    dict: Dictionary,
    user_history: UserHistory,
    keys: Arc<dyn KeyProvider>,
    snippets: SnippetStore,
    stats: StatsStore,
    /// In-memory repeat counts for raw ASCII commits (never persisted as-is;
    /// a term is learned only from its second scrub-clean commit).
    raw_seen: HashMap<String, u32>,
    emoji_catalog: Vec<EmojiEntry>,
    punctuation: PunctuationMapper,
    reranker: Option<Box<dyn Reranker>>,

    // Composition state
    raw_input: String,
    preedit: String,
    candidates: Vec<Candidate>,
    page: usize,
    highlighted_index: usize,
    context: String,

    // Shift-tap EN/ZH toggle state
    shift_pending_toggle: bool,
}

impl Engine {
    /// Create a new [`Engine`] from [`EngineConfig`], loading dictionary and user history if configured.
    pub fn new(config: EngineConfig) -> Result<Self, CoreError> {
        let dict = if let Some(ref path) = config.dict_path {
            let bytes = fs::read(path)?;
            Dictionary::from_bytes(&bytes)?
        } else {
            Dictionary::new()
        };

        let keys = Self::default_keys(&config);
        let user_history = if let Some(ref path) = config.user_db_path {
            UserHistory::load_with(path, keys.as_ref())?
        } else {
            UserHistory::new()
        };

        Ok(Self::from_parts(config, dict, user_history, keys))
    }

    /// Create an [`Engine`] with an in-memory [`Dictionary`].
    pub fn with_dictionary(config: EngineConfig, dict: Dictionary) -> Self {
        let keys = Self::default_keys(&config);
        Self::with_key_provider(config, dict, keys)
    }

    /// Like [`Engine::with_dictionary`] but with an explicit key provider for the
    /// encrypted learning file (used by tests and hosts that manage keys).
    pub fn with_key_provider(
        config: EngineConfig,
        dict: Dictionary,
        keys: Arc<dyn KeyProvider>,
    ) -> Self {
        let user_history = config
            .user_db_path
            .as_ref()
            .and_then(|p| UserHistory::load_with(p, keys.as_ref()).ok())
            .unwrap_or_default();
        Self::from_parts(config, dict, user_history, keys)
    }

    fn default_keys(config: &EngineConfig) -> Arc<dyn KeyProvider> {
        let anchor = config
            .user_db_path
            .as_ref()
            .map(|p| UserHistory::resolve_paths(p).0)
            .or_else(|| config.snippet_path.clone())
            .or_else(|| config.stats_path.clone())
            .unwrap_or_default();
        Arc::from(default_provider(&anchor))
    }

    fn from_parts(
        config: EngineConfig,
        dict: Dictionary,
        user_history: UserHistory,
        keys: Arc<dyn KeyProvider>,
    ) -> Self {
        let mode = config.initial_mode;
        let snippets = match &config.snippet_path {
            Some(path) => SnippetStore::load_with(path, config.snippet_capacity, keys.as_ref()),
            None => SnippetStore::new(config.snippet_capacity),
        };
        let stats = match &config.stats_path {
            Some(path) => StatsStore::load_with(path, keys.as_ref()),
            None => StatsStore::new(),
        };
        Self {
            config,
            mode,
            dict,
            user_history,
            keys,
            snippets,
            stats,
            raw_seen: HashMap::new(),
            emoji_catalog: builtin_catalog(),
            punctuation: PunctuationMapper::new(),
            reranker: None,
            raw_input: String::new(),
            preedit: String::new(),
            candidates: Vec::new(),
            page: 0,
            highlighted_index: 0,
            context: String::new(),
            shift_pending_toggle: false,
        }
    }

    /// Replace the in-memory dictionary. Recomputes candidates if a composition is active.
    pub fn load_dictionary_bytes(&mut self, bytes: &[u8]) -> Result<(), CoreError> {
        self.dict = Dictionary::from_bytes(bytes)?;
        if !self.raw_input.is_empty() {
            self.recompute_candidates();
        }
        Ok(())
    }

    /// Install an optional sentence reranker (for example `kb_rerank::NeuralReranker`).
    pub fn set_reranker(&mut self, reranker: Box<dyn Reranker>) {
        self.reranker = Some(reranker);
    }

    /// Borrow the engine configuration (including the live fuzzy and sensitive-field flags).
    pub fn config(&self) -> &EngineConfig {
        &self.config
    }

    /// Current ZH / EN input mode.
    pub fn mode(&self) -> InputMode {
        self.mode
    }

    /// Switch mode, cancelling any in-progress composition (nothing is committed).
    pub fn set_mode(&mut self, mode: InputMode) {
        if self.mode != mode {
            if !self.raw_input.is_empty() {
                self.note_cancelled();
            }
            self.mode = mode;
            self.reset_composition();
        }
    }

    /// Toggle ZH ↔ EN and return the new mode.
    pub fn toggle_mode(&mut self) -> InputMode {
        let next = match self.mode {
            InputMode::Zh => InputMode::En,
            InputMode::En => InputMode::Zh,
        };
        self.set_mode(next);
        next
    }

    /// Mark the current field as sensitive. Entering sensitive mode clears
    /// the composition and the context window, and while sensitive nothing
    /// is learned, no snippets surface, context does not accumulate, and
    /// stats record nothing.
    pub fn set_sensitive_field(&mut self, sensitive: bool) {
        if sensitive && !self.config.sensitive_field {
            if !self.raw_input.is_empty() {
                // Count the cancellation before the flag flips: sensitive
                // mode itself records nothing.
                self.note_cancelled();
            }
            self.reset_composition();
            self.context.clear();
        }
        self.config.sensitive_field = sensitive;
    }

    /// Whether the engine is currently in sensitive-field mode.
    pub fn is_sensitive_field(&self) -> bool {
        self.config.sensitive_field
    }

    /// Replace fuzzy-Pinyin flags and recompute candidates if a composition is active.
    pub fn set_fuzzy_config(&mut self, fuzzy: FuzzyConfig) {
        self.config.fuzzy = fuzzy;
        if !self.raw_input.is_empty() {
            self.recompute_candidates();
        }
    }

    /// Switch the typing scheme (full Pinyin or a Double Pinyin layout) at runtime.
    ///
    /// Raw key buffers mean different things under different schemes, so a change cancels any
    /// in-progress composition (nothing is committed). Setting the current scheme is a no-op.
    pub fn set_pinyin_scheme(&mut self, scheme: PinyinScheme) {
        if self.config.pinyin_scheme != scheme {
            if !self.raw_input.is_empty() {
                self.note_cancelled();
            }
            self.config.pinyin_scheme = scheme;
            self.reset_composition();
        }
    }

    /// The active typing scheme.
    pub fn pinyin_scheme(&self) -> PinyinScheme {
        self.config.pinyin_scheme
    }

    /// Set candidates per page (clamped to 3..=9); returns to the first page.
    pub fn set_page_size(&mut self, page_size: usize) {
        self.config.page_size = page_size.clamp(3, 9);
        self.page = 0;
    }

    /// Enable/disable local daily aggregate counters at runtime.
    pub fn set_enable_stats(&mut self, enable: bool) {
        self.config.enable_stats = enable;
    }

    /// Replace the preceding-text context window used for bigram scoring.
    pub fn set_context(&mut self, preceding_text: &str) {
        if self.config.sensitive_field {
            self.context.clear();
            return;
        }
        self.context = preceding_text.to_string();
        self.trim_context();
    }

    /// Set the composition directly from raw pinyin and recompute
    /// candidates once (eval harness / host restore). Equivalent to
    /// typing the string, without per-keystroke decoding.
    pub fn compose_pinyin(&mut self, raw: &str) -> EngineOutput {
        self.raw_input = raw.to_string();
        self.recompute_candidates();
        self.build_output(true, None)
    }

    /// Drop the current composition without committing.
    pub fn reset_composition(&mut self) {
        self.raw_input.clear();
        self.preedit.clear();
        self.candidates.clear();
        self.page = 0;
        self.highlighted_index = 0;
    }

    /// Process a single [`KeyEvent`] and return the resulting [`EngineOutput`].
    pub fn process_key(&mut self, event: KeyEvent) -> EngineOutput {
        // Handle Shift tap EN/ZH toggle
        if event.code == KeyCode::Shift {
            if event.is_key_down {
                if !event.modifiers.ctrl && !event.modifiers.alt && !event.modifiers.meta {
                    self.shift_pending_toggle = true;
                }
            } else if self.shift_pending_toggle {
                self.shift_pending_toggle = false;
                let commit = if !self.raw_input.is_empty() {
                    let raw = self.raw_input.clone();
                    self.note_raw_commit(&raw);
                    self.learn_raw_repeat(&raw);
                    self.reset_composition();
                    Some(raw)
                } else {
                    None
                };
                self.toggle_mode();
                return self.build_output(commit.is_some(), commit);
            }
            return self.build_output(false, None);
        }

        // Any other key cancels pending Shift-tap toggle
        self.shift_pending_toggle = false;

        // Ignore key-up for non-Shift keys
        if !event.is_key_down {
            return self.build_output(false, None);
        }

        // Pass through Ctrl/Alt/Meta shortcuts
        if event.modifiers.ctrl || event.modifiers.alt || event.modifiers.meta {
            return self.build_output(false, None);
        }

        // In EN mode, pass keys through (or commit ASCII directly? Standard IMEs pass through in EN mode)
        if self.mode == InputMode::En {
            if let KeyCode::Char(c) = event.code {
                self.push_context_char(c);
            }
            return self.build_output(false, None);
        }

        // ZH mode handling
        let composing = !self.raw_input.is_empty();
        match event.code {
            KeyCode::Char(c) if self.config.pinyin_scheme.is_shuangpin() && self.is_sp_key(c) => {
                self.shuangpin_key(c)
            }
            KeyCode::Char('\'') if composing && self.config.pinyin_scheme.is_shuangpin() => {
                // Syllables are fixed two-key units; there is nothing to separate.
                self.build_output(true, None)
            }
            KeyCode::Char(c) => {
                if c.is_ascii_alphabetic() || (composing && (c == '\'' || c.is_ascii_digit())) {
                    if composing && c.is_ascii_digit() {
                        let digit = c.to_digit(10).unwrap_or(0) as usize;
                        if (1..=self.config.page_size).contains(&digit) {
                            return self.select_candidate(digit - 1);
                        }
                        // Commit top candidate + digit if out of page range
                        let mut out = self.select_candidate(0);
                        if let Some(ref mut text) = out.commit {
                            text.push(c);
                        }
                        self.push_context_char(c);
                        return out;
                    }
                    if !composing {
                        self.note_started();
                    }
                    self.raw_input.push(c);
                    self.recompute_candidates();
                    self.build_output(true, None)
                } else if composing && (c == '-' || c == '[') {
                    self.prev_page()
                } else if composing && (c == '=' || c == ']') {
                    self.next_page()
                } else {
                    // Punctuation or other character
                    let mapped = if self.config.enable_zh_punctuation {
                        let prev = self.context.chars().next_back();
                        self.punctuation.map_char(c, prev).map(|s| s.to_string())
                    } else {
                        None
                    };

                    if composing {
                        let mut out = self.select_candidate(self.highlighted_index);
                        let tail = mapped.unwrap_or_else(|| c.to_string());
                        if let Some(ref mut text) = out.commit {
                            text.push_str(&tail);
                        } else {
                            out.commit = Some(tail.clone());
                        }
                        self.push_context_str(&tail);
                        out
                    } else if let Some(punc) = mapped {
                        self.push_context_str(&punc);
                        self.build_output(true, Some(punc))
                    } else {
                        self.push_context_char(c);
                        self.build_output(false, None)
                    }
                }
            }
            KeyCode::Digit(d) if composing => {
                let idx = d as usize;
                if (1..=self.config.page_size).contains(&idx) {
                    self.select_candidate(idx - 1)
                } else {
                    self.build_output(true, None)
                }
            }
            KeyCode::Backspace if composing => {
                self.note_backspace();
                self.raw_input.pop();
                if self.raw_input.is_empty() {
                    self.reset_composition();
                } else {
                    self.recompute_candidates();
                }
                self.build_output(true, None)
            }
            KeyCode::Escape if composing => {
                self.note_cancelled();
                self.reset_composition();
                self.build_output(true, None)
            }
            KeyCode::Enter if composing => self.commit_raw(),
            KeyCode::Space if composing => self.select_candidate(self.highlighted_index),
            KeyCode::PageDown | KeyCode::Right if composing => self.next_page(),
            KeyCode::PageUp | KeyCode::Left if composing => self.prev_page(),
            KeyCode::Down if composing => {
                let page_len = self.current_page_slice().len();
                if page_len > 0 {
                    self.highlighted_index = (self.highlighted_index + 1) % page_len;
                }
                self.build_output(true, None)
            }
            KeyCode::Up if composing => {
                let page_len = self.current_page_slice().len();
                if page_len > 0 {
                    self.highlighted_index = if self.highlighted_index == 0 {
                        page_len - 1
                    } else {
                        self.highlighted_index - 1
                    };
                }
                self.build_output(true, None)
            }
            _ => self.build_output(false, None),
        }
    }

    /// Select a candidate by its 0-based index on the current page.
    pub fn select_candidate(&mut self, index_in_page: usize) -> EngineOutput {
        let global_idx = self
            .page
            .saturating_mul(self.config.page_size)
            .saturating_add(index_in_page);
        self.select_candidate_global(global_idx)
    }

    /// Select a candidate by its 0-based global index.
    pub fn select_candidate_global(&mut self, global_index: usize) -> EngineOutput {
        let Some(cand) = self.candidates.get(global_index).cloned() else {
            return self.build_output(false, None);
        };

        let composition_len = self.raw_input.chars().count();
        if cand.source == CandidateSource::RawAscii {
            self.learn_raw_repeat(&cand.text);
            self.note_raw_commit(&cand.text);
        } else {
            self.note_commit(Some(cand.source), Some(global_index), composition_len, &cand.text);
            // Emoji, inline English, and snippets are not ZH learning signal.
            if self.config.enable_user_learning
                && !self.config.sensitive_field
                && matches!(
                    cand.source,
                    CandidateSource::Dictionary | CandidateSource::UserHistory
                )
            {
                let prev = extract_last_word(&self.context);
                let prev = (!prev.is_empty()).then_some(prev);
                self.user_history
                    .record(&cand.reading, &cand.text, prev.as_deref());
            }
        }

        self.push_context_str(&cand.text);
        // Partial selection: a prefix candidate covers only part of the
        // typed phrase. Commit it and keep the remainder as the active
        // composition (Sogou/Baidu behaviour) instead of clearing it.
        let consumed_raw = self.raw_consumed(&cand);
        if consumed_raw > 0 && consumed_raw < self.raw_input.len() {
            let remainder = self.raw_input[consumed_raw..]
                .trim_start_matches('\'')
                .to_string();
            if !remainder.is_empty() {
                self.raw_input = remainder;
                self.recompute_candidates();
                return self.build_output(true, Some(cand.text));
            }
        }
        self.reset_composition();
        self.build_output(true, Some(cand.text))
    }

    /// Bytes of `raw_input` a candidate covers. `Candidate::consumed`
    /// is in decoder-input space: identical to raw input for full
    /// pinyin, but decoded pinyin in shuangpin, where each syllable
    /// in the reading corresponds to two typed keys.
    fn raw_consumed(&self, cand: &Candidate) -> usize {
        if cand.consumed == 0 {
            return self.raw_input.len();
        }
        if self.config.pinyin_scheme.is_shuangpin() {
            let syllables = cand.reading.split_whitespace().count();
            if syllables == 0 {
                return self.raw_input.len();
            }
            return (syllables * 2).min(self.raw_input.len());
        }
        cand.consumed.min(self.raw_input.len())
    }

    /// Commit the raw ASCII composition (the Enter-key behaviour).
    pub fn commit_raw(&mut self) -> EngineOutput {
        if self.raw_input.is_empty() {
            return self.build_output(false, None);
        }
        let raw = self.raw_input.clone();
        self.note_raw_commit(&raw);
        self.learn_raw_repeat(&raw);
        self.push_context_str(&raw);
        self.reset_composition();
        self.build_output(true, Some(raw))
    }

    /// Advance to the next candidate page, if any.
    pub fn next_page(&mut self) -> EngineOutput {
        let page_size = self.config.page_size.max(1);
        let max_page = self.candidates.len().saturating_sub(1) / page_size;
        if self.page < max_page {
            self.page += 1;
            self.highlighted_index = 0;
            self.note_paging();
        }
        self.build_output(!self.raw_input.is_empty(), None)
    }

    /// Go back one candidate page, if any.
    pub fn prev_page(&mut self) -> EngineOutput {
        if self.page > 0 {
            self.page -= 1;
            self.highlighted_index = 0;
            self.note_paging();
        }
        self.build_output(!self.raw_input.is_empty(), None)
    }

    /// English word completions for `prefix` from the dictionary lexicon,
    /// most frequent first. Hosts show these as a suggestion bar in EN
    /// mode (EN key handling itself stays pass-through). Empty in
    /// sensitive fields so nothing is derived from password typing.
    pub fn en_suggestions(&self, prefix: &str, limit: usize) -> Vec<String> {
        if self.config.sensitive_field || prefix.is_empty() || limit == 0 {
            return Vec::new();
        }
        self.dict
            .lookup_en_prefix(prefix, limit)
            .into_iter()
            .map(|(w, _)| w.to_string())
            .collect()
    }

    /// Next-word predictions for the text before the cursor (ZH and EN).
    /// Hosts show these in the candidate bar after a commit; empty in
    /// sensitive fields or when no bigram data matches.
    pub fn predict_next(&self, context: &str, limit: usize) -> Vec<String> {
        if self.config.sensitive_field || limit == 0 {
            return Vec::new();
        }
        let trimmed = context.trim_end();
        if trimmed.is_empty() {
            return Vec::new();
        }
        let last = trimmed.chars().next_back().unwrap();
        if last.is_ascii_alphanumeric() || last == '\'' {
            let word = extract_last_word(trimmed).to_ascii_lowercase();
            return self.dict.predict_next(&word, limit);
        }
        // ZH: try the last two chars as a word, then the last char.
        let two = extract_last_word(trimmed);
        let mut out = self.dict.predict_next(&two, limit);
        if out.len() < limit {
            if let Some(one) = trimmed.chars().next_back() {
                for w in self.dict.predict_next(&one.to_string(), limit) {
                    if !out.contains(&w) {
                        out.push(w);
                    }
                    if out.len() >= limit {
                        break;
                    }
                }
            }
        }
        out.truncate(limit);
        out
    }

    /// Search the emoji/symbol/kaomoji catalog by keyword (`query` may be empty).
    pub fn search_emoji(&self, query: &str, category: Option<EmojiCategory>) -> Vec<EmojiEntry> {
        search_catalog(&self.emoji_catalog, query, category)
    }

    /// List catalog entries, optionally filtered by category.
    pub fn all_emoji(&self, category: Option<EmojiCategory>) -> Vec<EmojiEntry> {
        search_catalog(&self.emoji_catalog, "", category)
    }

    /// Add an explicit snippet / custom phrase. Clipboard content is never
    /// recorded; this explicit call is the only way snippet text is stored,
    /// and scrub-flagged content is refused.
    pub fn snippet_add(
        &mut self,
        trigger: Option<&str>,
        label: &str,
        text: &str,
    ) -> Result<u64, CoreError> {
        let id = self.snippets.add(trigger, label, text)?;
        self.save_snippets()?;
        Ok(id)
    }

    /// All explicit snippets (pinned first, then priority, then newest).
    pub fn snippet_list(&self) -> Vec<Snippet> {
        self.snippets.list()
    }

    /// Remove a snippet by id.
    pub fn snippet_remove(&mut self, id: u64) -> Result<bool, CoreError> {
        let removed = self.snippets.remove(id);
        if removed {
            self.save_snippets()?;
        }
        Ok(removed)
    }

    /// Search explicit snippets by trigger/label/text substring.
    pub fn snippet_search(&self, query: &str) -> Vec<Snippet> {
        self.snippets.search(query)
    }

    fn save_snippets(&self) -> Result<(), CoreError> {
        if let Some(ref path) = self.config.snippet_path {
            self.snippets.save_with(path, self.keys.as_ref())?;
        }
        Ok(())
    }

    /// Inject the host's current local day number for aggregate counters.
    /// Stats are inert until this is called; retained history is 90 days.
    pub fn set_current_day(&mut self, day: i64) {
        self.stats.set_current_day(day);
        let _ = self.save_stats();
    }

    /// Retained daily aggregate counters, oldest first. No text.
    pub fn stats_snapshot(&self) -> Vec<DayStats> {
        self.stats.snapshot()
    }

    /// [`Engine::stats_snapshot`] as a JSON array string.
    pub fn stats_snapshot_json(&self) -> String {
        self.stats.snapshot_json()
    }

    /// Aggregated today/last-7/last-30/retained counters as JSON, for
    /// host stats screens. Counters only; see `StatsStore::summary_json`.
    pub fn stats_summary_json(&self) -> String {
        self.stats.summary_json()
    }

    /// Build an incident-inbox bundle JSON for a user-initiated report.
    /// The host owns endpoint/route/client key (user-entered after
    /// install, never baked into builds) and performs the HTTPS POST;
    /// `secrets` are redacted verbatim from the bundle. No typed text,
    /// clipboard content or learning data is included.
    pub fn user_report_json(
        &self,
        app: &str,
        app_version: &str,
        host_label: &str,
        timestamp: &str,
        platform: &str,
        note: &str,
        include_stats: bool,
        secrets: &[&str],
    ) -> String {
        let mode = match self.mode {
            crate::types::InputMode::Zh => "zh",
            crate::types::InputMode::En => "en",
        };
        let config_extra = format!(
            "\"mode\":\"{mode}\",\"stats_enabled\":{},\"sensitive_field\":{}",
            self.config.enable_stats, self.config.sensitive_field
        );
        crate::report::build_user_report_json(
            &crate::report::UserReport {
                app,
                app_version,
                host_label,
                timestamp,
                platform,
                note,
                include_stats,
                secrets,
                trigger: "user:button",
                error_name: "UserReport",
                stack_frames: &[],
            },
            &self.stats,
            &config_extra,
        )
    }

    /// Build an automatic crash/unexpected-state bundle. `state_type`
    /// and `tap_sequence` are type labels only (e.g.
    /// `letter,space,mode-switch-en`); the host must never pass typed
    /// text, candidate text or app names. Sensitive fields: the host
    /// records nothing and must not call this.
    #[allow(clippy::too_many_arguments)]
    pub fn auto_report_json(
        &self,
        app: &str,
        app_version: &str,
        host_label: &str,
        timestamp: &str,
        platform: &str,
        state_type: &str,
        tap_sequence: &str,
        stack_frames: &[&str],
        secrets: &[&str],
    ) -> String {
        let mode = match self.mode {
            crate::types::InputMode::Zh => "zh",
            crate::types::InputMode::En => "en",
        };
        let config_extra = format!(
            "\"mode\":\"{mode}\",\"stats_enabled\":{},\"sensitive_field\":{}",
            self.config.enable_stats, self.config.sensitive_field
        );
        let note = format!("auto state={state_type} taps={tap_sequence}");
        crate::report::build_user_report_json(
            &crate::report::UserReport {
                app,
                app_version,
                host_label,
                timestamp,
                platform,
                note: &note,
                include_stats: false,
                secrets,
                trigger: "auto:exception",
                error_name: state_type,
                stack_frames,
            },
            &self.stats,
            &config_extra,
        )
    }

    /// Persist aggregate counters to [`EngineConfig::stats_path`] if set.
    pub fn save_stats(&self) -> Result<(), CoreError> {
        if let Some(ref path) = self.config.stats_path {
            self.stats.save_with(path, self.keys.as_ref())?;
        }
        Ok(())
    }

    /// Host-reported backspaces outside a composition (aggregate only).
    pub fn note_external_backspace(&mut self, count: u64) {
        if self.stats_enabled() {
            self.stats.note_external_backspaces(count);
        }
    }

    /// Host-reported EN-mode commit; only its length bucket is kept.
    pub fn note_en_commit(&mut self, commit_chars: usize) {
        if self.stats_enabled() {
            self.stats.note_en_commit(commit_chars);
            let _ = self.save_stats();
        }
    }

    fn stats_enabled(&self) -> bool {
        self.config.enable_stats && !self.config.sensitive_field
    }

    fn note_started(&mut self) {
        if self.stats_enabled() {
            self.stats.note_composition_started();
        }
    }

    fn note_cancelled(&mut self) {
        if self.stats_enabled() {
            self.stats.note_composition_cancelled();
        }
    }

    fn note_backspace(&mut self) {
        if self.stats_enabled() {
            self.stats.note_backspace_in_composition();
        }
    }

    fn note_paging(&mut self) {
        if self.stats_enabled() {
            self.stats.note_paging();
        }
    }

    fn note_commit(
        &mut self,
        source: Option<CandidateSource>,
        rank: Option<usize>,
        composition_len: usize,
        commit_text: &str,
    ) {
        if self.stats_enabled() {
            self.stats.note_zh_commit(
                self.config.pinyin_scheme,
                source,
                rank,
                composition_len,
                commit_text.chars().count(),
                self.config.fuzzy.any_enabled(),
            );
            let _ = self.save_stats();
        }
    }

    fn note_raw_commit(&mut self, raw: &str) {
        if self.stats_enabled() {
            self.stats.note_raw_commit(
                self.config.pinyin_scheme,
                raw.chars().count(),
                raw.chars().count(),
                self.config.fuzzy.any_enabled(),
            );
            let _ = self.save_stats();
        }
    }

    /// Learn a raw ASCII term only from its second scrub-clean commit, so a
    /// one-off paste/typo never enters the personal dictionary. Shape:
    /// 2-32 chars of `[A-Za-z0-9_-]`, at least one letter.
    fn learn_raw_repeat(&mut self, raw: &str) {
        if !self.config.enable_user_learning || self.config.sensitive_field {
            return;
        }
        let n = raw.chars().count();
        if !(2..=32).contains(&n)
            || !raw
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
            || !raw.chars().any(|c| c.is_ascii_alphabetic())
            || contains_sensitive(raw)
        {
            return;
        }
        let key = raw.to_ascii_lowercase();
        let count = self.raw_seen.entry(key.clone()).or_insert(0);
        *count += 1;
        if *count >= 2 {
            let prev = extract_last_word(&self.context);
            let prev = (!prev.is_empty()).then_some(prev);
            self.user_history.record(&key, raw, prev.as_deref());
        }
    }

    /// Persist user history to [`EngineConfig::user_db_path`]. A no-op success if no path is set.
    pub fn save_user_history(&self) -> Result<(), CoreError> {
        if let Some(ref path) = self.config.user_db_path {
            self.user_history.save_with(path, self.keys.as_ref())?;
        }
        Ok(())
    }

    /// Whether `c` is a letter (or Microsoft `;`) handled by the Double Pinyin key logic.
    fn is_sp_key(&self, c: char) -> bool {
        let scheme = self.config.pinyin_scheme;
        c.is_ascii_alphabetic()
            || (c == ';'
                && shuangpin::uses_semicolon(scheme)
                && shuangpin::decode_keys(scheme, &self.raw_input)
                    .pending
                    .is_some())
    }

    /// Append a Double Pinyin key. Keys that cannot start / complete a syllable are swallowed
    /// (consumed, buffer unchanged) so the buffer always holds a valid key sequence.
    fn shuangpin_key(&mut self, c: char) -> EngineOutput {
        let scheme = self.config.pinyin_scheme;
        let pending = shuangpin::decode_keys(scheme, &self.raw_input).pending;
        if !shuangpin::accepts_key(scheme, pending, c) {
            return self.build_output(true, None);
        }
        if self.raw_input.is_empty() {
            self.note_started();
        }
        self.raw_input.push(c);
        self.recompute_candidates();
        self.build_output(true, None)
    }

    fn recompute_candidates(&mut self) {
        let shuangpin_mode = self.config.pinyin_scheme.is_shuangpin();
        // In Double Pinyin the decoder works on the decoded full Pinyin, not the typed keys.
        let (pinyin, preedit_override) = if shuangpin_mode {
            let d = shuangpin::decode_keys(self.config.pinyin_scheme, &self.raw_input);
            (d.pinyin(), Some(d.preedit()))
        } else {
            (self.raw_input.clone(), None)
        };
        let (spans, preedit) = segment_pinyin(&pinyin, self.config.enable_jianpin);
        self.preedit = preedit_override.unwrap_or(preedit);
        let reranker_ref = self.reranker.as_deref();
        let mut sp_config;
        let config = if shuangpin_mode {
            // Typed keys are not English, so inline English completion would only add noise.
            sp_config = self.config.clone();
            sp_config.enable_en_inline = false;
            &sp_config
        } else {
            &self.config
        };
        self.candidates = decode_candidates(
            &pinyin,
            &self.preedit,
            &spans,
            &self.dict,
            &self.user_history,
            &self.context,
            config,
            reranker_ref,
        );
        if shuangpin_mode {
            // The ASCII fallback commits what was actually typed, not the decoded Pinyin.
            for c in &mut self.candidates {
                if c.source == CandidateSource::RawAscii {
                    c.text = self.raw_input.clone();
                    c.reading = self.raw_input.clone();
                }
            }
        }
        // Explicit snippet trigger match surfaces first (never in sensitive
        // fields). Clipboard content plays no part in this.
        if !self.config.sensitive_field {
            if let Some(snippet) = self.snippets.match_trigger(&self.raw_input).cloned() {
                self.candidates.retain(|c| c.text != snippet.text);
                self.candidates.insert(
                    0,
                    Candidate {
                        text: snippet.text,
                        reading: self.raw_input.clone(),
                        annotation: Some(snippet.label),
                        score: 1000.0 + snippet.priority as f64,
                        source: CandidateSource::Snippet,
                        consumed: self.raw_input.len(),
                    },
                );
            }
        }
        // Surface a matching emoji as a secondary candidate (rank 4..5) when typing a matching Chinese word.
        if let Some(top_word) = self.candidates.first().map(|c| c.text.clone()) {
            if let Some(emoji) = crate::emoji::find_emoji_for_word(&self.emoji_catalog, &top_word) {
                if !self.candidates.iter().any(|c| c.text == emoji.value) {
                    let insert_pos = self.candidates.len().min(3);
                    self.candidates.insert(
                        insert_pos,
                        crate::types::Candidate {
                            text: emoji.value.clone(),
                            reading: self.raw_input.clone(),
                            annotation: Some("emoji".to_string()),
                            score: 0.0,
                            source: crate::types::CandidateSource::Emoji,
                            consumed: self.raw_input.len(),
                        },
                    );
                }
            }
        }
        self.page = 0;
        self.highlighted_index = 0;
    }

    fn current_page_slice(&self) -> &[Candidate] {
        let page_size = self.config.page_size.max(1);
        let start = self.page * page_size;
        if start >= self.candidates.len() {
            &[]
        } else {
            let end = (start + page_size).min(self.candidates.len());
            &self.candidates[start..end]
        }
    }

    fn build_output(&self, consumed: bool, commit: Option<String>) -> EngineOutput {
        EngineOutput {
            consumed,
            commit,
            preedit: self.preedit.clone(),
            raw_input: self.raw_input.clone(),
            cursor_pos: self.preedit.len(),
            // Full candidate list (hosts scroll / dropdown); `page` and
            // the global highlighted index still describe paging state.
            candidates: self.candidates.clone(),
            total_candidates: self.candidates.len(),
            page: self.page,
            highlighted_index: self.page * self.config.page_size.max(1)
                + self.highlighted_index,
            mode: self.mode,
        }
    }

    fn push_context_char(&mut self, c: char) {
        if self.config.sensitive_field {
            return;
        }
        self.context.push(c);
        self.trim_context();
    }

    fn push_context_str(&mut self, s: &str) {
        if self.config.sensitive_field {
            return;
        }
        self.context.push_str(s);
        self.trim_context();
    }

    fn trim_context(&mut self) {
        const MAX_CTX_CHARS: usize = 64;
        let count = self.context.chars().count();
        if count > MAX_CTX_CHARS {
            let skip = count - MAX_CTX_CHARS;
            if let Some((idx, _)) = self.context.char_indices().nth(skip) {
                self.context.drain(..idx);
            }
        }
    }
}
