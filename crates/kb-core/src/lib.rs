//! Platform-agnostic bilingual IME engine (English + Simplified Chinese Pinyin).
//!
//! The main type is [`Engine`]. Feed it [`KeyEvent`]s and read [`EngineOutput`]
//! (preedit, current-page candidates, optional commit text). Desktop and mobile
//! hosts typically call this crate through the C ABI (`kb-ffi`) or the Android
//! JNI bridge (`kb-jni`) rather than linking it directly.
//!
//! The engine has no built-in lexicon: pass [`EngineConfig::dict_path`] or
//! [`Engine::with_dictionary`]. All processing is on-device; this crate performs
//! no network I/O.

/// Candidate decoding and ranking.
pub mod decoder;
/// Dictionary storage, lookup and the `KBDT` binary format.
pub mod dict;
/// Emoji, symbol and kaomoji catalog.
pub mod emoji;
/// The stateful input engine.
pub mod engine;
/// On-device user selection history.
pub mod learning;
/// Pinyin syllable segmentation and typo correction.
pub mod pinyin;
/// Chinese punctuation mapping.
pub mod punctuation;
/// Sensitive-content scanners gating learning and snippets.
pub mod scrub;
/// Explicit user snippets / custom phrases (clipboard is never recorded).
pub mod snippets;
/// User-initiated incident report bundle builder (no network I/O).
pub mod report;
/// Local daily aggregate counters (no text, no cloud).
pub mod stats;
/// Encrypted-at-rest storage and key management for the learning file.
pub mod secure_store;
/// Double Pinyin (shuangpin) key layouts and key-pair decoding.
pub mod shuangpin;
/// Shared public types.
pub mod types;

pub use dict::{Dictionary, WordEntry};
pub use engine::Engine;
pub use report::{build_user_report_json, UserReport};
pub use snippets::{Snippet, SnippetStore};
pub use stats::{DayStats, StatsStore};
pub use types::{
    Candidate, CandidateSource, CoreError, DecoderTuning, EmojiCategory, EmojiEntry, EngineConfig, EngineOutput,
    FuzzyConfig, InputMode, KeyCode, KeyEvent, Modifiers, PinyinScheme, Reranker,
};
