//! Public configuration, key, candidate, and error types for [`crate::Engine`].

use std::fmt;
use std::path::PathBuf;

/// Active input mode of the IME engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum InputMode {
    #[default]
    /// Chinese (pinyin) composition mode.
    Zh,
    /// English pass-through mode.
    En,
}

/// How Pinyin is typed: full Pinyin (default) or one of the Double Pinyin (shuangpin) key layouts.
///
/// In Double Pinyin each syllable is two keys (initial key + final key); see [`crate::shuangpin`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum PinyinScheme {
    #[default]
    /// Full Pinyin (quanpin): letters are typed as spelled.
    Quanpin,
    /// Microsoft Double Pinyin (微软双拼); `;` is the `ing` key.
    Microsoft,
    /// Xiaohe Double Pinyin (小鹤双拼).
    Xiaohe,
    /// Natural Code Double Pinyin (自然码, ziranma).
    NaturalCode,
}

impl PinyinScheme {
    /// Every scheme, in stable id order (the id is the discriminant used by [`PinyinScheme::from_id`]).
    pub const ALL: [PinyinScheme; 4] = [
        PinyinScheme::Quanpin,
        PinyinScheme::Microsoft,
        PinyinScheme::Xiaohe,
        PinyinScheme::NaturalCode,
    ];

    /// `true` for the Double Pinyin schemes.
    pub fn is_shuangpin(self) -> bool {
        self != PinyinScheme::Quanpin
    }

    /// Stable numeric id (0 = Quanpin, 1 = Microsoft, 2 = Xiaohe, 3 = NaturalCode), used by the JNI bridge.
    pub fn id(self) -> i32 {
        match self {
            PinyinScheme::Quanpin => 0,
            PinyinScheme::Microsoft => 1,
            PinyinScheme::Xiaohe => 2,
            PinyinScheme::NaturalCode => 3,
        }
    }

    /// Inverse of [`PinyinScheme::id`]; `None` for unknown ids.
    pub fn from_id(id: i32) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.id() == id)
    }

    /// Canonical lowercase config name (`quanpin`, `microsoft`, `xiaohe`, `natural`).
    pub fn name(self) -> &'static str {
        match self {
            PinyinScheme::Quanpin => "quanpin",
            PinyinScheme::Microsoft => "microsoft",
            PinyinScheme::Xiaohe => "xiaohe",
            PinyinScheme::NaturalCode => "natural",
        }
    }

    /// Parse a config name (case-insensitive; accepts a few aliases such as `full`, `ms`, `ziranma`).
    pub fn from_name(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "quanpin" | "full" | "pinyin" | "off" | "none" => Some(PinyinScheme::Quanpin),
            "microsoft" | "ms" | "msp" => Some(PinyinScheme::Microsoft),
            "xiaohe" | "flypy" => Some(PinyinScheme::Xiaohe),
            "natural" | "naturalcode" | "natural-code" | "ziranma" | "zrm" => {
                Some(PinyinScheme::NaturalCode)
            }
            _ => None,
        }
    }
}

/// Configurable Fuzzy Pinyin rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FuzzyConfig {
    /// Treat `zh` and `z` as equivalent.
    pub zh_z: bool,
    /// Treat `ch` and `c` as equivalent.
    pub ch_c: bool,
    /// Treat `sh` and `s` as equivalent.
    pub sh_s: bool,
    /// Treat `n` and `l` as equivalent.
    pub n_l: bool,
    /// Treat `f` and `h` as equivalent.
    pub f_h: bool,
    /// Treat `r` and `l` as equivalent.
    pub r_l: bool,
    /// Treat `in` and `ing` as equivalent.
    pub in_ing: bool,
    /// Treat `en` and `eng` as equivalent.
    pub en_eng: bool,
    /// Treat `an` and `ang` as equivalent.
    pub an_ang: bool,
    /// Treat `ian` and `iang` as equivalent.
    pub ian_iang: bool,
    /// Treat `uan` and `uang` as equivalent.
    pub uan_uang: bool,
}

impl FuzzyConfig {
    /// All fuzzy pairs disabled (the default).
    pub fn none() -> Self {
        Self::default()
    }

    /// All fuzzy pairs enabled, including `ian_iang` and `uan_uang`.
    pub fn all() -> Self {
        Self {
            zh_z: true,
            ch_c: true,
            sh_s: true,
            n_l: true,
            f_h: true,
            r_l: true,
            in_ing: true,
            en_eng: true,
            an_ang: true,
            ian_iang: true,
            uan_uang: true,
        }
    }

    /// `true` if at least one fuzzy pair is enabled.
    pub fn any_enabled(&self) -> bool {
        self.zh_z
            || self.ch_c
            || self.sh_s
            || self.n_l
            || self.f_h
            || self.r_l
            || self.in_ing
            || self.en_eng
            || self.an_ang
            || self.ian_iang
            || self.uan_uang
    }
}

/// Configuration for creating an [`Engine`](crate::Engine).
#[derive(Debug, Clone)]
pub struct EngineConfig {
    /// Path to a compiled `KBDT` dictionary. `None` means an empty lexicon.
    pub dict_path: Option<PathBuf>,
    /// Path of the encrypted user-learning file (`user_learning.kbl`). A legacy plain-text `*.db` path is migrated to `user_learning.kbl` in the same directory. `None` means nothing is ever persisted.
    pub user_db_path: Option<PathBuf>,
    /// Mode at construction (`Zh` by default).
    pub initial_mode: InputMode,
    /// Fuzzy-Pinyin pairs to expand during decoding.
    pub fuzzy: FuzzyConfig,
    /// Candidates shown per page; digits `1..=page_size` select on the current page.
    pub page_size: usize,
    /// Hard cap on the ranked candidate list.
    pub max_candidates: usize,
    /// Allow Jianpin (initial-letter) input such as `zg`.
    pub enable_jianpin: bool,
    /// Offer English word completions while typing in ZH mode.
    pub enable_en_inline: bool,
    /// Map ASCII punctuation to full-width Chinese punctuation in ZH mode.
    pub enable_zh_punctuation: bool,
    /// Record committed selections into the user history (also off when `sensitive_field`).
    pub enable_user_learning: bool,
    /// Explicit snippet store capacity (treated as at least 1).
    pub snippet_capacity: usize,
    /// Path of the encrypted explicit-snippet file. `None` keeps snippets in memory only.
    pub snippet_path: Option<PathBuf>,
    /// Path of the encrypted daily aggregate counters file. `None` keeps counters in memory only.
    pub stats_path: Option<PathBuf>,
    /// Record local daily aggregate counters (no text, no cloud; also off in sensitive fields).
    pub enable_stats: bool,
    /// Password-field mode: disables learning, snippets surfacing, and stats.
    pub sensitive_field: bool,
    /// Typing scheme: full Pinyin (default) or a Double Pinyin layout.
    pub pinyin_scheme: PinyinScheme,
    /// Decoder scoring weights (aggregate-eval tuned).
    pub tuning: DecoderTuning,
}

/// Decoder scoring weights. Defaults are tuned against aggregate
/// held-out eval scores (data/eval/large_eval.tsv), never per-entry.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DecoderTuning {
    /// Bonus per extra syllable in a multi-syllable word.
    pub word_len_bonus: f64,
    /// Multiplier on dictionary bigram scores.
    pub bigram_scale: f64,
    /// Bonus for sentence-final particles （吗/吧/呢/啊/啦/嘛/了）.
    pub particle_bonus: f64,
    /// Penalty per segmentation-variant rank.
    pub variant_penalty: f64,
}

impl Default for DecoderTuning {
    fn default() -> Self {
        Self {
            word_len_bonus: 11.75,
            bigram_scale: 1.0,
            particle_bonus: 2.5,
            variant_penalty: 0.4,
        }
    }
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self {
            dict_path: None,
            user_db_path: None,
            initial_mode: InputMode::Zh,
            fuzzy: FuzzyConfig::none(),
            page_size: 5,
            max_candidates: 50,
            enable_jianpin: true,
            enable_en_inline: true,
            enable_zh_punctuation: true,
            enable_user_learning: true,
            snippet_capacity: 200,
            snippet_path: None,
            stats_path: None,
            enable_stats: true,
            sensitive_field: false,
            pinyin_scheme: PinyinScheme::Quanpin,
            tuning: DecoderTuning::default(),
        }
    }
}

/// Keyboard modifier state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Modifiers {
    /// Shift is held.
    pub shift: bool,
    /// Control is held.
    pub ctrl: bool,
    /// Alt/Option is held.
    pub alt: bool,
    /// Meta/Super/Command is held.
    pub meta: bool,
}

/// Platform-agnostic key codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeyCode {
    /// A printable character.
    Char(char),
    /// Backspace.
    Backspace,
    /// Forward delete.
    Delete,
    /// Enter/Return.
    Enter,
    /// Space bar.
    Space,
    /// Tab.
    Tab,
    /// Escape.
    Escape,
    /// Shift (tap toggles Chinese/English mode).
    Shift,
    /// Left arrow.
    Left,
    /// Right arrow.
    Right,
    /// Up arrow.
    Up,
    /// Down arrow.
    Down,
    /// Page Up.
    PageUp,
    /// Page Down.
    PageDown,
    /// Home.
    Home,
    /// End.
    End,
    /// A digit key (0-9), used for candidate selection while composing.
    Digit(u8),
}

/// A single key press or release event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyEvent {
    /// Which key.
    pub code: KeyCode,
    /// Modifier state at the time of the event.
    pub modifiers: Modifiers,
    /// `true` for press, `false` for release.
    pub is_key_down: bool,
}

impl KeyEvent {
    /// A key-down event for a printable character with no modifiers.
    pub fn char(c: char) -> Self {
        Self {
            code: KeyCode::Char(c),
            modifiers: Modifiers::default(),
            is_key_down: true,
        }
    }

    /// A key-down event with no modifiers.
    pub fn key_down(code: KeyCode) -> Self {
        Self {
            code,
            modifiers: Modifiers::default(),
            is_key_down: true,
        }
    }

    /// A key-up event with no modifiers.
    pub fn key_up(code: KeyCode) -> Self {
        Self {
            code,
            modifiers: Modifiers::default(),
            is_key_down: false,
        }
    }
}

/// Origin of a candidate item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CandidateSource {
    /// Static dictionary entry.
    Dictionary,
    /// Boosted or supplied by learned user history.
    UserHistory,
    /// Inline English completion.
    EnglishInline,
    /// The raw typed ASCII.
    RawAscii,
    /// Emoji suggestion.
    Emoji,
    /// Explicit user snippet / custom phrase.
    Snippet,
}

/// A single candidate presented to the user.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    /// Text to commit if selected.
    pub text: String,
    /// Pinyin reading this candidate was matched against.
    pub reading: String,
    /// Optional hint shown beside the candidate (e.g. `typo`).
    pub annotation: Option<String>,
    /// Ranking score; higher is better.
    pub score: f64,
    /// Where the candidate came from.
    pub source: CandidateSource,
    /// Bytes of the decoder input (raw pinyin; decoded pinyin in
    /// shuangpin) this candidate covers. Less than the full input for
    /// prefix candidates: selecting one commits it and keeps the
    /// remainder as the active composition. 0 = whole input.
    pub consumed: usize,
}

/// Output returned by the engine after processing a key or command.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct EngineOutput {
    /// The engine handled the key (otherwise pass it to the application).
    pub consumed: bool,
    /// Text to insert into the application, if any.
    pub commit: Option<String>,
    /// Preedit string with syllable separators.
    pub preedit: String,
    /// Raw typed input of the current composition.
    pub raw_input: String,
    /// Cursor position within the preedit.
    pub cursor_pos: usize,
    /// Candidates on the current page.
    pub candidates: Vec<Candidate>,
    /// Total candidates across all pages.
    pub total_candidates: usize,
    /// Zero-based current page.
    pub page: usize,
    /// Highlighted candidate index within the page.
    pub highlighted_index: usize,
    /// Current input mode.
    pub mode: InputMode,
}

/// Category for the built-in emoji/symbol/kaomoji catalog.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EmojiCategory {
    /// Pictographic emoji.
    Emoji,
    /// Symbols and special characters.
    Symbol,
    /// Text-art emoticons.
    Kaomoji,
}

/// An entry in the emoji/symbol/kaomoji catalog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmojiEntry {
    /// The glyph or text inserted when selected.
    pub value: String,
    /// Catalog category.
    pub category: EmojiCategory,
    /// Search keywords (English, Chinese and pinyin).
    pub keywords: Vec<String>,
    /// Human-readable label used for search and display.
    pub label: String,
}

/// Optional sentence reranker hook implemented by `kb-rerank`.
pub trait Reranker: Send + Sync {
    /// Re-score `candidates` in place using `context` and the current pinyin/preedit.
    fn rerank(&self, context: &str, pinyin: &str, candidates: &mut [Candidate]);
}

/// Errors returned by `kb-core`.
#[derive(Debug)]
pub enum CoreError {
    /// Underlying I/O failure.
    Io(std::io::Error),
    /// Malformed or unsupported data (e.g. a corrupt dictionary).
    InvalidFormat(String),
}

impl fmt::Display for CoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CoreError::Io(e) => write!(f, "I/O error: {e}"),
            CoreError::InvalidFormat(msg) => write!(f, "invalid format: {msg}"),
        }
    }
}

impl std::error::Error for CoreError {}

impl From<std::io::Error> for CoreError {
    fn from(err: std::io::Error) -> Self {
        CoreError::Io(err)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pinyin_scheme_ids_round_trip_and_reject_unknown() {
        for (i, s) in PinyinScheme::ALL.into_iter().enumerate() {
            assert_eq!(s.id(), i as i32);
            assert_eq!(PinyinScheme::from_id(s.id()), Some(s));
            assert_eq!(PinyinScheme::from_name(s.name()), Some(s));
        }
        for bad in [-1, -100, 4, 99, i32::MIN, i32::MAX] {
            assert_eq!(PinyinScheme::from_id(bad), None, "{bad}");
        }
    }

    #[test]
    fn pinyin_scheme_from_name_aliases_trim_and_invalid() {
        use PinyinScheme::*;
        for (n, want) in [
            ("quanpin", Quanpin),
            ("FULL", Quanpin),
            ("off", Quanpin),
            ("  Microsoft ", Microsoft),
            ("ms", Microsoft),
            ("msp", Microsoft),
            ("xiaohe", Xiaohe),
            ("FlyPY", Xiaohe),
            ("natural", NaturalCode),
            ("natural-code", NaturalCode),
            ("ZiRanMa", NaturalCode),
            ("zrm\n", NaturalCode),
        ] {
            assert_eq!(PinyinScheme::from_name(n), Some(want), "{n:?}");
        }
        for bad in ["", "  ", "sogou", "xiao he", "abc", "1"] {
            assert_eq!(PinyinScheme::from_name(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn fuzzy_none_and_all() {
        assert!(!FuzzyConfig::none().any_enabled());
        let all = FuzzyConfig::all();
        assert!(all.any_enabled() && all.zh_z && all.uan_uang);
        let one = FuzzyConfig {
            r_l: true,
            ..FuzzyConfig::none()
        };
        assert!(one.any_enabled());
    }

    #[test]
    fn any_enabled_detects_each_flag_individually() {
        let f = FuzzyConfig::none();
        let cases = [
            FuzzyConfig { zh_z: true, ..f },
            FuzzyConfig { ch_c: true, ..f },
            FuzzyConfig { sh_s: true, ..f },
            FuzzyConfig { n_l: true, ..f },
            FuzzyConfig { f_h: true, ..f },
            FuzzyConfig { r_l: true, ..f },
            FuzzyConfig { in_ing: true, ..f },
            FuzzyConfig { en_eng: true, ..f },
            FuzzyConfig { an_ang: true, ..f },
            FuzzyConfig {
                ian_iang: true,
                ..f
            },
            FuzzyConfig {
                uan_uang: true,
                ..f
            },
        ];
        for (i, c) in cases.iter().enumerate() {
            assert!(c.any_enabled(), "flag #{i} not detected");
        }
    }

    #[test]
    fn engine_config_defaults() {
        let c = EngineConfig::default();
        assert_eq!(c.initial_mode, InputMode::Zh);
        assert_eq!(c.page_size, 5);
        assert!(!c.sensitive_field);
        assert!(!c.fuzzy.any_enabled());
    }

    #[test]
    fn key_event_constructors() {
        let e = KeyEvent::char('a');
        assert_eq!(e.code, KeyCode::Char('a'));
        assert!(e.is_key_down);
        assert_eq!(e.modifiers, Modifiers::default());
        assert!(!KeyEvent::key_up(KeyCode::Enter).is_key_down);
        assert!(KeyEvent::key_down(KeyCode::Space).is_key_down);
    }

    #[test]
    fn core_error_display_and_from_io() {
        let e: CoreError = std::io::Error::other("boom").into();
        assert!(e.to_string().starts_with("I/O error"));
        assert_eq!(
            CoreError::InvalidFormat("x".into()).to_string(),
            "invalid format: x"
        );
    }
}
