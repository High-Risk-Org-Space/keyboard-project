//! C ABI for `kb-core`, consumed by the Linux, Windows, and macOS hosts.
//!
//! The canonical header is `include/kb_ime.h`. A `NULL` `dict_path` means an
//! empty dictionary (there is no built-in lexicon). `enable_rerank = true`
//! installs the on-device heuristic `kb_rerank::NeuralReranker` (default off).
//!
//! Engine instances are not thread-safe; serialize calls per handle.

use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_void};
use std::path::PathBuf;
use std::ptr;

use kb_core::{
    CandidateSource, EmojiCategory, Engine, EngineConfig, EngineOutput, FuzzyConfig, InputMode,
    KeyCode, KeyEvent, Modifiers,
};

#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
/// Input mode as seen over the C ABI.
pub enum KbInputMode {
    /// Chinese (pinyin) mode.
    Zh = 0,
    /// English (direct) mode.
    En = 1,
}

impl From<InputMode> for KbInputMode {
    fn from(m: InputMode) -> Self {
        match m {
            InputMode::Zh => KbInputMode::Zh,
            InputMode::En => KbInputMode::En,
        }
    }
}

impl From<KbInputMode> for InputMode {
    fn from(m: KbInputMode) -> Self {
        match m {
            KbInputMode::Zh => InputMode::Zh,
            KbInputMode::En => InputMode::En,
        }
    }
}

/// Candidate kind: Chinese dictionary word.
pub const KB_CAND_ZH: u8 = 0;
/// Candidate kind: English word.
pub const KB_CAND_EN: u8 = 1;
/// Candidate kind: emoji.
pub const KB_CAND_EMOJI: u8 = 2;
/// Candidate kind: punctuation.
pub const KB_CAND_PUNCT: u8 = 3;
/// Candidate kind: raw ASCII input.
pub const KB_CAND_RAW: u8 = 4;
/// Candidate kind: explicit user snippet / custom phrase.
pub const KB_CAND_SNIPPET: u8 = 5;

/// No modifier keys.
pub const KB_MOD_NONE: u32 = 0;
/// Shift modifier bit.
pub const KB_MOD_SHIFT: u32 = 1 << 0;
/// Control modifier bit.
pub const KB_MOD_CTRL: u32 = 1 << 1;
/// Alt/Option modifier bit.
pub const KB_MOD_ALT: u32 = 1 << 2;
/// Meta/Super/Command modifier bit.
pub const KB_MOD_META: u32 = 1 << 3;

/// No key code (use `codepoint` instead).
pub const KB_KEY_NONE: u32 = 0;
/// Backspace key code.
pub const KB_KEY_BACKSPACE: u32 = 0x08;
/// Tab key code.
pub const KB_KEY_TAB: u32 = 0x09;
/// Enter key code.
pub const KB_KEY_ENTER: u32 = 0x0D;
/// Shift key code (used for tap-to-toggle mode).
pub const KB_KEY_SHIFT: u32 = 0x10;
/// Escape key code.
pub const KB_KEY_ESCAPE: u32 = 0x1B;
/// Space key code.
pub const KB_KEY_SPACE: u32 = 0x20;
/// Page Up key code.
pub const KB_KEY_PAGE_UP: u32 = 0x21;
/// Page Down key code.
pub const KB_KEY_PAGE_DOWN: u32 = 0x22;
/// Left arrow key code.
pub const KB_KEY_LEFT: u32 = 0x25;
/// Up arrow key code.
pub const KB_KEY_UP: u32 = 0x26;
/// Right arrow key code.
pub const KB_KEY_RIGHT: u32 = 0x27;
/// Down arrow key code.
pub const KB_KEY_DOWN: u32 = 0x28;
/// Delete key code.
pub const KB_KEY_DELETE: u32 = 0x2E;

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
/// Fuzzy-pinyin switches (C layout); unlisted flags stay off.
pub struct KbFuzzyConfig {
    /// Treat zh/z as equivalent.
    pub zh_z: bool,
    /// Treat ch/c as equivalent.
    pub ch_c: bool,
    /// Treat sh/s as equivalent.
    pub sh_s: bool,
    /// Treat n/l as equivalent.
    pub n_l: bool,
    /// Treat f/h as equivalent.
    pub f_h: bool,
    /// Treat in/ing as equivalent.
    pub in_ing: bool,
    /// Treat en/eng as equivalent.
    pub en_eng: bool,
    /// Treat an/ang as equivalent.
    pub an_ang: bool,
    /// Treat r/l as equivalent.
    pub r_l: bool,
    /// Treat ian/iang as equivalent. Appended after `r_l`; occupies former tail padding.
    pub ian_iang: bool,
    /// Treat uan/uang as equivalent. Appended after `ian_iang`; occupies former tail padding.
    pub uan_uang: bool,
}

impl From<KbFuzzyConfig> for FuzzyConfig {
    fn from(f: KbFuzzyConfig) -> Self {
        FuzzyConfig {
            zh_z: f.zh_z,
            ch_c: f.ch_c,
            sh_s: f.sh_s,
            n_l: f.n_l,
            f_h: f.f_h,
            r_l: f.r_l,
            in_ing: f.in_ing,
            en_eng: f.en_eng,
            an_ang: f.an_ang,
            ian_iang: f.ian_iang,
            uan_uang: f.uan_uang,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
/// Engine creation options (C layout).
pub struct KbEngineConfig {
    /// NUL-terminated path to the binary dictionary (may be null).
    pub dict_path: *const c_char,
    /// NUL-terminated path for learned user history (may be null).
    pub user_db_path: *const c_char,
    /// Fuzzy-pinyin switches.
    pub fuzzy: KbFuzzyConfig,
    /// Maximum candidates per query.
    pub max_candidates: usize,
    /// Enable the optional on-device heuristic reranker (default `false`).
    pub enable_rerank: bool,
    /// Enable on-device user learning.
    pub enable_learning: bool,
    /// Appended: NUL-terminated path for encrypted explicit snippets (may be null).
    pub snippet_path: *const c_char,
    /// Appended: NUL-terminated path for encrypted daily aggregate counters (may be null).
    pub stats_path: *const c_char,
    /// Appended: record local daily aggregate counters (no text, no cloud).
    pub enable_stats: bool,
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
/// A key event passed to `kb_engine_process_key`.
pub struct KbKeyEvent {
    /// One of the `KB_KEY_*` codes, or `KB_KEY_NONE`.
    pub key_code: u32,
    /// Unicode scalar for character keys.
    pub codepoint: u32,
    /// Bitmask of `KB_MOD_*`.
    pub modifiers: u32,
    /// `true` for key down, `false` for key up.
    pub is_press: bool,
}

#[repr(C)]
/// One candidate; strings are owned by the enclosing output.
pub struct KbCandidate {
    /// Candidate or item text (NUL-terminated UTF-8).
    pub text: *const c_char,
    /// Pinyin reading.
    pub reading: *const c_char,
    /// Optional annotation (may be null).
    pub comment: *const c_char,
    /// Ranking score.
    pub score: f32,
    /// One of the `KB_CAND_*` values.
    pub kind: u8,
    /// Bytes of decoder input this candidate covers; less than the
    /// full composition for prefix candidates (partial selection
    /// keeps the remainder composing). 0 = whole input.
    pub consumed: u32,
}

#[repr(C)]
/// Result of a key/selection call; free with `kb_engine_output_free`.
pub struct KbEngineOutput {
    /// Whether the engine consumed the key.
    pub consumed: bool,
    /// Text to commit, or null.
    pub commit_text: *const c_char,
    /// Current preedit string.
    pub preedit_text: *const c_char,
    /// Cursor position within the preedit.
    pub preedit_cursor: u32,
    /// Pointer to the full candidate list.
    pub candidates: *const KbCandidate,
    /// Number of candidates in `candidates`.
    pub candidate_count: usize,
    /// Index of the highlighted candidate.
    pub highlighted_index: usize,
    /// Current input mode.
    pub mode: KbInputMode,
}

#[repr(C)]
/// One emoji/symbol catalog entry.
pub struct KbEmojiEntry {
    /// The emoji/symbol text.
    pub glyph: *const c_char,
    /// Display name.
    pub name: *const c_char,
    /// Category name.
    pub category: *const c_char,
}

#[repr(C)]
/// List of emoji entries; free with `kb_emoji_list_free`.
pub struct KbEmojiList {
    /// Pointer to the first item.
    pub items: *const KbEmojiEntry,
    /// Number of items.
    pub count: usize,
}

#[repr(C)]
/// One explicit user snippet. Clipboard content is never recorded.
pub struct KbSnippet {
    /// Stable snippet id.
    pub id: u64,
    /// Typed trigger, or null.
    pub trigger: *const c_char,
    /// Display label.
    pub label: *const c_char,
    /// Snippet text.
    pub text: *const c_char,
    /// Whether the snippet is pinned.
    pub pinned: bool,
}

#[repr(C)]
/// Snippet list; free with `kb_snippet_list_free`.
pub struct KbSnippetList {
    /// Pointer to the first item.
    pub items: *const KbSnippet,
    /// Number of items.
    pub count: usize,
}

/// Opaque engine handle created by `kb_engine_new`.
pub struct KbEngine {
    inner: Engine,
}

#[repr(C)]
struct OwnedEngineOutput {
    public: KbEngineOutput,
    _commit: Option<CString>,
    _preedit: CString,
    _candidates: Box<[KbCandidate]>,
    _strings: Vec<CString>,
}

#[repr(C)]
struct OwnedEmojiList {
    public: KbEmojiList,
    _items: Box<[KbEmojiEntry]>,
    _strings: Vec<CString>,
}

#[repr(C)]
struct OwnedSnippetList {
    public: KbSnippetList,
    _items: Box<[KbSnippet]>,
    _strings: Vec<CString>,
}

#[repr(C)]
struct OwnedString {
    _text: CString,
}

fn to_cstring_lossy(s: &str) -> CString {
    match CString::new(s) {
        Ok(c) => c,
        Err(_) => CString::new(s.replace('\0', "")).unwrap_or_default(),
    }
}

unsafe fn cstr_to_str<'a>(ptr: *const c_char) -> Option<&'a str> {
    if ptr.is_null() {
        None
    } else {
        unsafe { CStr::from_ptr(ptr) }.to_str().ok()
    }
}

fn map_output(out: EngineOutput) -> *mut KbEngineOutput {
    let mut strings: Vec<CString> = Vec::with_capacity(out.candidates.len() * 3);
    let mut cands: Vec<KbCandidate> = Vec::with_capacity(out.candidates.len());

    for c in out.candidates {
        let text_c = to_cstring_lossy(&c.text);
        let text_ptr = text_c.as_ptr();
        strings.push(text_c);

        let reading_c = to_cstring_lossy(&c.reading);
        let reading_ptr = reading_c.as_ptr();
        strings.push(reading_c);

        let comment_ptr = if let Some(ann) = c.annotation {
            let ann_c = to_cstring_lossy(&ann);
            let p = ann_c.as_ptr();
            strings.push(ann_c);
            p
        } else {
            ptr::null()
        };

        let kind = match c.source {
            CandidateSource::Dictionary | CandidateSource::UserHistory => KB_CAND_ZH,
            CandidateSource::EnglishInline => KB_CAND_EN,
            CandidateSource::Emoji => KB_CAND_EMOJI,
            CandidateSource::RawAscii => KB_CAND_RAW,
            CandidateSource::Snippet => KB_CAND_SNIPPET,
        };

        cands.push(KbCandidate {
            text: text_ptr,
            reading: reading_ptr,
            comment: comment_ptr,
            score: c.score as f32,
            kind,
            consumed: c.consumed as u32,
        });
    }

    let commit_c = out.commit.map(|s| to_cstring_lossy(&s));
    let commit_ptr = commit_c.as_ref().map_or(ptr::null(), |c| c.as_ptr());

    let preedit_c = to_cstring_lossy(&out.preedit);
    let preedit_ptr = preedit_c.as_ptr();

    let cand_box = cands.into_boxed_slice();
    let cand_ptr = if cand_box.is_empty() {
        ptr::null()
    } else {
        cand_box.as_ptr()
    };
    let cand_count = cand_box.len();

    let owned = Box::new(OwnedEngineOutput {
        public: KbEngineOutput {
            consumed: out.consumed,
            commit_text: commit_ptr,
            preedit_text: preedit_ptr,
            preedit_cursor: out.cursor_pos as u32,
            candidates: cand_ptr,
            candidate_count: cand_count,
            highlighted_index: out.highlighted_index,
            mode: out.mode.into(),
        },
        _commit: commit_c,
        _preedit: preedit_c,
        _candidates: cand_box,
        _strings: strings,
    });

    Box::into_raw(owned) as *mut KbEngineOutput
}

fn map_key_event(ev: &KbKeyEvent) -> Option<KeyEvent> {
    let modifiers = Modifiers {
        shift: (ev.modifiers & KB_MOD_SHIFT) != 0,
        ctrl: (ev.modifiers & KB_MOD_CTRL) != 0,
        alt: (ev.modifiers & KB_MOD_ALT) != 0,
        meta: (ev.modifiers & KB_MOD_META) != 0,
    };

    let code = match ev.key_code {
        KB_KEY_BACKSPACE => KeyCode::Backspace,
        KB_KEY_TAB => KeyCode::Tab,
        KB_KEY_ENTER => KeyCode::Enter,
        KB_KEY_SHIFT => KeyCode::Shift,
        KB_KEY_ESCAPE => KeyCode::Escape,
        KB_KEY_SPACE => KeyCode::Space,
        KB_KEY_PAGE_UP => KeyCode::PageUp,
        KB_KEY_PAGE_DOWN => KeyCode::PageDown,
        KB_KEY_LEFT => KeyCode::Left,
        KB_KEY_UP => KeyCode::Up,
        KB_KEY_RIGHT => KeyCode::Right,
        KB_KEY_DOWN => KeyCode::Down,
        KB_KEY_DELETE => KeyCode::Delete,
        other => {
            let scalar = if ev.codepoint != 0 {
                ev.codepoint
            } else if other != 0 {
                other
            } else {
                // Match the JNI path: no key code and no codepoint is not a key event.
                return None;
            };
            let ch = char::from_u32(scalar)?;
            if ch.is_ascii_digit() && !modifiers.ctrl && !modifiers.alt && !modifiers.meta {
                KeyCode::Digit((ch as u8) - b'0')
            } else {
                KeyCode::Char(ch)
            }
        }
    };

    Some(KeyEvent {
        code,
        modifiers,
        is_key_down: ev.is_press,
    })
}

static VERSION_CSTR: &[u8] = concat!(env!("CARGO_PKG_VERSION"), "\0").as_bytes();

/// Return the default engine configuration (no dictionary or user DB path set).
#[no_mangle]
pub extern "C" fn kb_engine_default_config() -> KbEngineConfig {
    KbEngineConfig {
        dict_path: ptr::null(),
        user_db_path: ptr::null(),
        fuzzy: KbFuzzyConfig::default(),
        max_candidates: 50,
        enable_rerank: false,
        enable_learning: true,
        snippet_path: ptr::null(),
        stats_path: ptr::null(),
        enable_stats: true,
    }
}

/// # Safety
///
/// All pointer arguments must be valid for the access the function performs and
/// non-null unless documented otherwise. String pointers must be NUL-terminated
/// UTF-8. Engine handles must come from `kb_engine_new` and must not have been
/// freed; output/list pointers must come from the matching kb_* call and be
/// freed at most once.
#[no_mangle]
pub unsafe extern "C" fn kb_engine_new(config: *const KbEngineConfig) -> *mut KbEngine {
    let mut core_cfg = EngineConfig::default();
    let mut enable_rerank = false;
    if !config.is_null() {
        let cfg = unsafe { &*config };
        if let Some(p) = unsafe { cstr_to_str(cfg.dict_path) } {
            if !p.is_empty() {
                core_cfg.dict_path = Some(PathBuf::from(p));
            }
        }
        if let Some(p) = unsafe { cstr_to_str(cfg.user_db_path) } {
            if !p.is_empty() {
                core_cfg.user_db_path = Some(PathBuf::from(p));
            }
        }
        core_cfg.fuzzy = cfg.fuzzy.into();
        if cfg.max_candidates > 0 {
            core_cfg.max_candidates = cfg.max_candidates;
        }
        core_cfg.enable_user_learning = cfg.enable_learning;
        if let Some(p) = unsafe { cstr_to_str(cfg.snippet_path) } {
            if !p.is_empty() {
                core_cfg.snippet_path = Some(PathBuf::from(p));
            }
        }
        if let Some(p) = unsafe { cstr_to_str(cfg.stats_path) } {
            if !p.is_empty() {
                core_cfg.stats_path = Some(PathBuf::from(p));
            }
        }
        core_cfg.enable_stats = cfg.enable_stats;
        enable_rerank = cfg.enable_rerank;
    }

    match kb_rerank::new_engine(core_cfg, enable_rerank) {
        Ok(engine) => Box::into_raw(Box::new(KbEngine { inner: engine })),
        Err(_) => ptr::null_mut(),
    }
}

/// # Safety
///
/// All pointer arguments must be valid for the access the function performs and
/// non-null unless documented otherwise. String pointers must be NUL-terminated
/// UTF-8. Engine handles must come from `kb_engine_new` and must not have been
/// freed; output/list pointers must come from the matching kb_* call and be
/// freed at most once.
#[no_mangle]
pub unsafe extern "C" fn kb_engine_free(engine: *mut KbEngine) {
    if !engine.is_null() {
        drop(unsafe { Box::from_raw(engine) });
    }
}

/// # Safety
///
/// All pointer arguments must be valid for the access the function performs and
/// non-null unless documented otherwise. String pointers must be NUL-terminated
/// UTF-8. Engine handles must come from `kb_engine_new` and must not have been
/// freed; output/list pointers must come from the matching kb_* call and be
/// freed at most once.
#[no_mangle]
pub unsafe extern "C" fn kb_engine_get_mode(engine: *const KbEngine) -> KbInputMode {
    if engine.is_null() {
        return KbInputMode::Zh;
    }
    unsafe { &*engine }.inner.mode().into()
}

/// # Safety
///
/// All pointer arguments must be valid for the access the function performs and
/// non-null unless documented otherwise. String pointers must be NUL-terminated
/// UTF-8. Engine handles must come from `kb_engine_new` and must not have been
/// freed; output/list pointers must come from the matching kb_* call and be
/// freed at most once.
#[no_mangle]
pub unsafe extern "C" fn kb_engine_set_mode(engine: *mut KbEngine, mode: KbInputMode) {
    if !engine.is_null() {
        unsafe { &mut *engine }.inner.set_mode(mode.into());
    }
}

/// # Safety
///
/// All pointer arguments must be valid for the access the function performs and
/// non-null unless documented otherwise. String pointers must be NUL-terminated
/// UTF-8. Engine handles must come from `kb_engine_new` and must not have been
/// freed; output/list pointers must come from the matching kb_* call and be
/// freed at most once.
#[no_mangle]
pub unsafe extern "C" fn kb_engine_toggle_mode(engine: *mut KbEngine) -> KbInputMode {
    if engine.is_null() {
        return KbInputMode::Zh;
    }
    unsafe { &mut *engine }.inner.toggle_mode().into()
}

/// # Safety
///
/// All pointer arguments must be valid for the access the function performs and
/// non-null unless documented otherwise. String pointers must be NUL-terminated
/// UTF-8. Engine handles must come from `kb_engine_new` and must not have been
/// freed; output/list pointers must come from the matching kb_* call and be
/// freed at most once.
#[no_mangle]
pub unsafe extern "C" fn kb_engine_set_sensitive(engine: *mut KbEngine, sensitive: bool) {
    if !engine.is_null() {
        unsafe { &mut *engine }.inner.set_sensitive_field(sensitive);
    }
}

/// # Safety
///
/// All pointer arguments must be valid for the access the function performs and
/// non-null unless documented otherwise. String pointers must be NUL-terminated
/// UTF-8. Engine handles must come from `kb_engine_new` and must not have been
/// freed; output/list pointers must come from the matching kb_* call and be
/// freed at most once.
#[no_mangle]
pub unsafe extern "C" fn kb_engine_reset(engine: *mut KbEngine) {
    if !engine.is_null() {
        unsafe { &mut *engine }.inner.reset_composition();
    }
}

/// # Safety
///
/// All pointer arguments must be valid for the access the function performs and
/// non-null unless documented otherwise. String pointers must be NUL-terminated
/// UTF-8. Engine handles must come from `kb_engine_new` and must not have been
/// freed; output/list pointers must come from the matching kb_* call and be
/// freed at most once.
#[no_mangle]
pub unsafe extern "C" fn kb_engine_process_key(
    engine: *mut KbEngine,
    event: *const KbKeyEvent,
) -> *mut KbEngineOutput {
    if engine.is_null() || event.is_null() {
        return ptr::null_mut();
    }
    let eng = unsafe { &mut *engine };
    let ev = unsafe { &*event };
    let Some(core_ev) = map_key_event(ev) else {
        return ptr::null_mut();
    };
    let out = eng.inner.process_key(core_ev);
    map_output(out)
}

/// # Safety
///
/// All pointer arguments must be valid for the access the function performs and
/// non-null unless documented otherwise. String pointers must be NUL-terminated
/// UTF-8. Engine handles must come from `kb_engine_new` and must not have been
/// freed; output/list pointers must come from the matching kb_* call and be
/// freed at most once.
#[no_mangle]
pub unsafe extern "C" fn kb_engine_select_candidate(
    engine: *mut KbEngine,
    index: usize,
) -> *mut KbEngineOutput {
    if engine.is_null() {
        return ptr::null_mut();
    }
    let out = unsafe { &mut *engine }.inner.select_candidate(index);
    map_output(out)
}

/// # Safety
///
/// All pointer arguments must be valid for the access the function performs and
/// non-null unless documented otherwise. String pointers must be NUL-terminated
/// UTF-8. Engine handles must come from `kb_engine_new` and must not have been
/// freed; output/list pointers must come from the matching kb_* call and be
/// freed at most once.
#[no_mangle]
pub unsafe extern "C" fn kb_engine_select_candidate_global(
    engine: *mut KbEngine,
    index: usize,
) -> *mut KbEngineOutput {
    if engine.is_null() {
        return ptr::null_mut();
    }
    let out = unsafe { &mut *engine }.inner.select_candidate_global(index);
    map_output(out)
}

/// # Safety
///
/// All pointer arguments must be valid for the access the function performs and
/// non-null unless documented otherwise. String pointers must be NUL-terminated
/// UTF-8. Engine handles must come from `kb_engine_new` and must not have been
/// freed; output/list pointers must come from the matching kb_* call and be
/// freed at most once.
#[no_mangle]
pub unsafe extern "C" fn kb_engine_commit_raw(engine: *mut KbEngine) -> *mut KbEngineOutput {
    if engine.is_null() {
        return ptr::null_mut();
    }
    let out = unsafe { &mut *engine }.inner.commit_raw();
    map_output(out)
}

/// # Safety
///
/// All pointer arguments must be valid for the access the function performs and
/// non-null unless documented otherwise. String pointers must be NUL-terminated
/// UTF-8. Engine handles must come from `kb_engine_new` and must not have been
/// freed; output/list pointers must come from the matching kb_* call and be
/// freed at most once.
#[no_mangle]
pub unsafe extern "C" fn kb_engine_output_free(output: *mut KbEngineOutput) {
    if !output.is_null() {
        drop(unsafe { Box::from_raw(output as *mut OwnedEngineOutput) });
    }
}

/// # Safety
///
/// All pointer arguments must be valid for the access the function performs and
/// non-null unless documented otherwise. String pointers must be NUL-terminated
/// UTF-8. Engine handles must come from `kb_engine_new` and must not have been
/// freed; output/list pointers must come from the matching kb_* call and be
/// freed at most once.
#[no_mangle]
pub unsafe extern "C" fn kb_engine_get_emoji(
    engine: *const KbEngine,
    query: *const c_char,
    category: *const c_char,
) -> *mut KbEmojiList {
    if engine.is_null() {
        return ptr::null_mut();
    }
    let eng = unsafe { &*engine };
    let q = unsafe { cstr_to_str(query) }.unwrap_or("");
    let cat =
        unsafe { cstr_to_str(category) }.and_then(|c| match c.to_ascii_lowercase().as_str() {
            "emoji" => Some(EmojiCategory::Emoji),
            "symbol" => Some(EmojiCategory::Symbol),
            "kaomoji" => Some(EmojiCategory::Kaomoji),
            _ => None,
        });

    let entries = if q.is_empty() {
        eng.inner.all_emoji(cat).to_vec()
    } else {
        eng.inner.search_emoji(q, cat)
    };

    let mut strings = Vec::with_capacity(entries.len() * 3);
    let mut items = Vec::with_capacity(entries.len());

    for e in entries {
        let g = to_cstring_lossy(&e.value);
        let g_ptr = g.as_ptr();
        strings.push(g);

        let n = to_cstring_lossy(&e.label);
        let n_ptr = n.as_ptr();
        strings.push(n);

        let c_str = match e.category {
            EmojiCategory::Emoji => "emoji",
            EmojiCategory::Symbol => "symbol",
            EmojiCategory::Kaomoji => "kaomoji",
        };
        let c = to_cstring_lossy(c_str);
        let c_ptr = c.as_ptr();
        strings.push(c);

        items.push(KbEmojiEntry {
            glyph: g_ptr,
            name: n_ptr,
            category: c_ptr,
        });
    }

    let item_box = items.into_boxed_slice();
    let item_ptr = if item_box.is_empty() {
        ptr::null()
    } else {
        item_box.as_ptr()
    };
    let count = item_box.len();

    let owned = Box::new(OwnedEmojiList {
        public: KbEmojiList {
            items: item_ptr,
            count,
        },
        _items: item_box,
        _strings: strings,
    });
    Box::into_raw(owned) as *mut KbEmojiList
}

/// # Safety
///
/// All pointer arguments must be valid for the access the function performs and
/// non-null unless documented otherwise. String pointers must be NUL-terminated
/// UTF-8. Engine handles must come from `kb_engine_new` and must not have been
/// freed; output/list pointers must come from the matching kb_* call and be
/// freed at most once.
#[no_mangle]
pub unsafe extern "C" fn kb_emoji_list_free(list: *mut KbEmojiList) {
    if !list.is_null() {
        drop(unsafe { Box::from_raw(list as *mut OwnedEmojiList) });
    }
}

/// # Safety
///
/// All pointer arguments must be valid for the access the function performs and
/// non-null unless documented otherwise. String pointers must be NUL-terminated
/// UTF-8. Engine handles must come from `kb_engine_new` and must not have been
/// freed; output/list pointers must come from the matching kb_* call and be
/// freed at most once.
///
/// Adds an explicit snippet/custom phrase and returns its id (0 on refusal,
/// including scrub-flagged content). `trigger` may be null. Clipboard
/// content is never recorded; this explicit call is the only snippet input.
#[no_mangle]
pub unsafe extern "C" fn kb_engine_snippet_add(
    engine: *mut KbEngine,
    trigger: *const c_char,
    label: *const c_char,
    text: *const c_char,
) -> u64 {
    if engine.is_null() {
        return 0;
    }
    let Some(text) = (unsafe { cstr_to_str(text) }) else {
        return 0;
    };
    let trigger = unsafe { cstr_to_str(trigger) };
    let label = unsafe { cstr_to_str(label) }.unwrap_or("");
    unsafe { &mut *engine }
        .inner
        .snippet_add(trigger, label, text)
        .unwrap_or(0)
}

/// # Safety
///
/// Same contract as `kb_engine_snippet_add`. Lists up to `limit` explicit
/// snippets (0 = all); free with `kb_snippet_list_free`.
#[no_mangle]
pub unsafe extern "C" fn kb_engine_snippet_list(
    engine: *const KbEngine,
    limit: usize,
) -> *mut KbSnippetList {
    if engine.is_null() {
        return ptr::null_mut();
    }
    let list = unsafe { &*engine }.inner.snippet_list();
    let take = if limit == 0 { list.len() } else { limit.min(list.len()) };
    let mut strings = Vec::with_capacity(take * 3);
    let mut items = Vec::with_capacity(take);
    for item in list.iter().take(take) {
        let trigger_ptr = match &item.trigger {
            Some(t) => {
                let c = to_cstring_lossy(t);
                let p = c.as_ptr();
                strings.push(c);
                p
            }
            None => ptr::null(),
        };
        let label_c = to_cstring_lossy(&item.label);
        let label_ptr = label_c.as_ptr();
        strings.push(label_c);
        let text_c = to_cstring_lossy(&item.text);
        let text_ptr = text_c.as_ptr();
        strings.push(text_c);
        items.push(KbSnippet {
            id: item.id,
            trigger: trigger_ptr,
            label: label_ptr,
            text: text_ptr,
            pinned: item.pinned,
        });
    }
    let item_box = items.into_boxed_slice();
    let item_ptr = if item_box.is_empty() { ptr::null() } else { item_box.as_ptr() };
    let count = item_box.len();
    Box::into_raw(Box::new(OwnedSnippetList {
        public: KbSnippetList { items: item_ptr, count },
        _items: item_box,
        _strings: strings,
    })) as *mut KbSnippetList
}

/// # Safety
///
/// Same contract as `kb_engine_snippet_add`. Removes a snippet by id.
#[no_mangle]
pub unsafe extern "C" fn kb_engine_snippet_remove(engine: *mut KbEngine, id: u64) -> bool {
    if engine.is_null() {
        return false;
    }
    unsafe { &mut *engine }.inner.snippet_remove(id).unwrap_or(false)
}

/// # Safety
///
/// `list` must come from `kb_engine_snippet_list` and be freed at most once.
/// Safe to call with NULL.
#[no_mangle]
pub unsafe extern "C" fn kb_snippet_list_free(list: *mut KbSnippetList) {
    if !list.is_null() {
        drop(unsafe { Box::from_raw(list as *mut OwnedSnippetList) });
    }
}

/// # Safety
///
/// Same contract as `kb_engine_snippet_add`. Injects the host's current
/// local day number for local daily aggregate counters.
#[no_mangle]
pub unsafe extern "C" fn kb_engine_set_current_day(engine: *mut KbEngine, day: i64) {
    if !engine.is_null() {
        unsafe { &mut *engine }.inner.set_current_day(day);
    }
}

fn owned_cstring(s: String) -> *mut c_char {
    // Box the CString; the returned pointer is its buffer. kb_string_free
    // recovers the box from the registry keyed by buffer address.
    let text = to_cstring_lossy(&s);
    let ptr = text.as_ptr() as *mut c_char;
    owned_string_registry()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(ptr as usize, Box::new(OwnedString { _text: text }));
    ptr
}

fn owned_string_registry(
) -> &'static std::sync::Mutex<std::collections::HashMap<usize, Box<OwnedString>>> {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    static REGISTRY: OnceLock<Mutex<HashMap<usize, Box<OwnedString>>>> = OnceLock::new();
    REGISTRY.get_or_init(|| Mutex::new(HashMap::new()))
}

/// # Safety
///
/// `s` must come from `kb_engine_stats_snapshot_json`,
/// `kb_engine_stats_summary_json`, `kb_engine_user_report_json` or
/// `kb_scrub_redact` and be freed at most once. Safe to call with NULL.
#[no_mangle]
pub unsafe extern "C" fn kb_string_free(s: *mut c_char) {
    if !s.is_null() {
        owned_string_registry()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&(s as usize));
    }
}

/// # Safety
///
/// Same contract as `kb_engine_snippet_add`. Returns a JSON array of local
/// daily aggregate counters (no text); free with `kb_string_free`.
#[no_mangle]
pub unsafe extern "C" fn kb_engine_stats_snapshot_json(engine: *const KbEngine) -> *mut c_char {
    if engine.is_null() {
        return ptr::null_mut();
    }
    owned_cstring(unsafe { &*engine }.inner.stats_snapshot_json())
}

/// # Safety
///
/// Same contract as `kb_engine_snippet_add`. Returns aggregated
/// today/last-7/last-30/retained counters as a JSON object (no text),
/// for host stats screens; free with `kb_string_free`.
#[no_mangle]
pub unsafe extern "C" fn kb_engine_stats_summary_json(engine: *const KbEngine) -> *mut c_char {
    if engine.is_null() {
        return ptr::null_mut();
    }
    owned_cstring(unsafe { &*engine }.inner.stats_summary_json())
}

/// # Safety
///
/// Same contract as `kb_engine_snippet_add`; string arguments must be
/// NUL-terminated UTF-8 or null. Builds an incident-inbox bundle JSON for
/// a user-initiated report; the host owns endpoint/route/client key
/// (user-entered after install) and performs the POST. `client_key`,
/// `endpoint` and `route` are redacted verbatim from the bundle and are
/// never included in it. Free with `kb_string_free`.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn kb_engine_user_report_json(
    engine: *const KbEngine,
    app: *const c_char,
    app_version: *const c_char,
    host_label: *const c_char,
    timestamp: *const c_char,
    platform: *const c_char,
    note: *const c_char,
    include_stats: bool,
    client_key: *const c_char,
    endpoint: *const c_char,
    route: *const c_char,
) -> *mut c_char {
    if engine.is_null() {
        return ptr::null_mut();
    }
    let s = |p: *const c_char| unsafe { cstr_to_str(p) }.unwrap_or("");
    let secrets = [s(client_key), s(endpoint), s(route)];
    owned_cstring(unsafe { &*engine }.inner.user_report_json(
        s(app),
        s(app_version),
        s(host_label),
        s(timestamp),
        s(platform),
        s(note),
        include_stats,
        &secrets,
    ))
}

/// # Safety
///
/// `text` must be NUL-terminated UTF-8 or null. Returns the
/// `kb_core::scrub::SensitiveKinds` bitmask (0 = clean).
#[no_mangle]
pub unsafe extern "C" fn kb_scrub_classify(text: *const c_char) -> u32 {
    match unsafe { cstr_to_str(text) } {
        Some(s) => kb_core::scrub::classify(s).bits(),
        None => 0,
    }
}

/// # Safety
///
/// `text` must be NUL-terminated UTF-8 or null. Returns a redacted copy;
/// free with `kb_string_free`.
#[no_mangle]
pub unsafe extern "C" fn kb_scrub_redact(text: *const c_char) -> *mut c_char {
    match unsafe { cstr_to_str(text) } {
        Some(s) => owned_cstring(kb_core::scrub::redact(s)),
        None => ptr::null_mut(),
    }
}

/// # Safety
///
/// All pointer arguments must be valid for the access the function performs and
/// non-null unless documented otherwise. String pointers must be NUL-terminated
/// UTF-8. Engine handles must come from `kb_engine_new` and must not have been
/// freed; output/list pointers must come from the matching kb_* call and be
/// freed at most once.
#[no_mangle]
pub unsafe extern "C" fn kb_engine_save_user_data(engine: *const KbEngine) -> bool {
    if engine.is_null() {
        return false;
    }
    unsafe { &*engine }.inner.save_user_history().is_ok()
}

/// Static NUL-terminated crate version string; never free it.
#[no_mangle]
pub extern "C" fn kb_engine_version() -> *const c_char {
    VERSION_CSTR.as_ptr() as *const c_char
}

// Keep c_void referenced if needed for future ABI extensions
const _: fn(*mut c_void) = |_| {};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ffi_lifecycle_mode_and_key_roundtrip() {
        unsafe {
            let cfg = kb_engine_default_config();
            let engine = kb_engine_new(&cfg);
            assert!(!engine.is_null());

            assert_eq!(kb_engine_get_mode(engine), KbInputMode::Zh);
            assert_eq!(kb_engine_toggle_mode(engine), KbInputMode::En);
            assert_eq!(kb_engine_get_mode(engine), KbInputMode::En);
            kb_engine_set_mode(engine, KbInputMode::Zh);

            let ev = KbKeyEvent {
                key_code: 0,
                codepoint: 'n' as u32,
                modifiers: KB_MOD_NONE,
                is_press: true,
            };
            let out = kb_engine_process_key(engine, &ev);
            assert!(!out.is_null());
            assert!((*out).consumed);
            kb_engine_output_free(out);

            let raw = kb_engine_commit_raw(engine);
            assert!(!raw.is_null());
            kb_engine_output_free(raw);

            kb_engine_reset(engine);
            assert!(!kb_engine_version().is_null());
            kb_engine_free(engine);
        }
    }

    /// Writes a tiny dictionary where the rerank heuristic flips the top candidate.
    fn rerank_dict_file(tag: &str) -> std::path::PathBuf {
        let mut d = kb_core::Dictionary::new();
        d.insert_zh("中", "zhong", 9.0);
        d.insert_zh("国", "guo", 9.0);
        d.insert_zh("中国", "zhong guo", 9.0);
        d.insert_zh("中国话", "zhong guo", 9.2);
        d.finalize();
        let path =
            std::env::temp_dir().join(format!("kb_ffi_rerank_{}_{tag}.kbdt", std::process::id()));
        std::fs::write(&path, d.to_bytes()).unwrap();
        path
    }

    unsafe fn top_candidate(rerank: bool, dict: &std::path::Path) -> String {
        let dict_c = CString::new(dict.to_str().unwrap()).unwrap();
        let mut cfg = kb_engine_default_config();
        cfg.dict_path = dict_c.as_ptr();
        cfg.enable_rerank = rerank;
        let engine = kb_engine_new(&cfg);
        assert!(!engine.is_null());
        let mut top = String::new();
        for ch in "zhongguo".chars() {
            let ev = KbKeyEvent {
                key_code: 0,
                codepoint: ch as u32,
                modifiers: KB_MOD_NONE,
                is_press: true,
            };
            let out = kb_engine_process_key(engine, &ev);
            assert!(!out.is_null());
            if ch == 'o' {
                assert!((*out).candidate_count > 0);
                top = CStr::from_ptr((*(*out).candidates).text)
                    .to_str()
                    .unwrap()
                    .to_string();
            }
            kb_engine_output_free(out);
        }
        kb_engine_free(engine);
        top
    }

    #[test]
    fn ffi_default_config_has_rerank_off() {
        assert!(!kb_engine_default_config().enable_rerank);
    }

    #[test]
    fn ffi_enable_rerank_changes_ranking_only_when_set() {
        let dict = rerank_dict_file("ffi");
        unsafe {
            assert_eq!(top_candidate(false, &dict), "中国话");
            assert_eq!(top_candidate(true, &dict), "中国");
        }
        let _ = std::fs::remove_file(dict);
    }

    #[test]
    fn ffi_emoji_snippets_stats_and_scrub() {
        unsafe {
            let engine = kb_engine_new(ptr::null());
            assert!(!engine.is_null());
            let emojis = kb_engine_get_emoji(engine, ptr::null(), ptr::null());
            assert!(!emojis.is_null() && (*emojis).count > 0);
            kb_emoji_list_free(emojis);

            let trigger = CString::new("dz").unwrap();
            let label = CString::new("Address").unwrap();
            let text = CString::new("1 Example Street").unwrap();
            let id = kb_engine_snippet_add(engine, trigger.as_ptr(), label.as_ptr(), text.as_ptr());
            assert!(id > 0);
            // Scrub-flagged snippet text is refused.
            let bad = CString::new("password: hunter2hunter2").unwrap();
            assert_eq!(kb_engine_snippet_add(engine, ptr::null(), label.as_ptr(), bad.as_ptr()), 0);
            let list = kb_engine_snippet_list(engine, 10);
            assert_eq!((*list).count, 1);
            let item = &*(*list).items;
            assert_eq!(CStr::from_ptr(item.text).to_str().unwrap(), "1 Example Street");
            assert_eq!(CStr::from_ptr(item.trigger).to_str().unwrap(), "dz");
            kb_snippet_list_free(list);
            assert!(kb_engine_snippet_remove(engine, id));
            assert!(!kb_engine_snippet_remove(engine, id));

            kb_engine_set_current_day(engine, 20_200);
            let json = kb_engine_stats_snapshot_json(engine);
            assert!(!json.is_null());
            assert!(CStr::from_ptr(json).to_str().unwrap().contains("\"day\":20200"));
            kb_string_free(json);

            let secret = CString::new("token=abcdef123456").unwrap();
            assert!(kb_scrub_classify(secret.as_ptr()) != 0);
            let redacted = kb_scrub_redact(secret.as_ptr());
            assert_eq!(CStr::from_ptr(redacted).to_str().unwrap(), "token=[REDACTED]");
            kb_string_free(redacted);
            kb_engine_free(engine);
        }
    }

    #[test]
    fn fuzzy_ian_iang_uan_uang_roundtrip_and_layout() {
        let all = KbFuzzyConfig {
            ian_iang: true,
            uan_uang: true,
            ..Default::default()
        };
        let f: FuzzyConfig = all.into();
        assert!(f.ian_iang && f.uan_uang && !f.an_ang && !f.zh_z);
        let only = FuzzyConfig::from(KbFuzzyConfig {
            uan_uang: true,
            ..Default::default()
        });
        assert!(only.uan_uang && !only.ian_iang);
        // Appended into tail padding: surrounding layout is unchanged.
        assert_eq!(std::mem::offset_of!(KbFuzzyConfig, r_l), 8);
        assert_eq!(std::mem::offset_of!(KbFuzzyConfig, ian_iang), 9);
        assert_eq!(std::mem::offset_of!(KbFuzzyConfig, uan_uang), 10);
        assert_eq!(std::mem::offset_of!(KbEngineConfig, fuzzy), 16);
        assert_eq!(std::mem::offset_of!(KbEngineConfig, max_candidates), 32);
        assert_eq!(std::mem::offset_of!(KbEngineConfig, snippet_path), 48);
        assert_eq!(std::mem::offset_of!(KbEngineConfig, stats_path), 56);
        assert_eq!(std::mem::offset_of!(KbEngineConfig, enable_stats), 64);
        assert_eq!(std::mem::size_of::<KbEngineConfig>(), 72);
        // Engine created through the C API accepts the flags.
        unsafe {
            let mut cfg = kb_engine_default_config();
            cfg.fuzzy = all;
            let e = kb_engine_new(&cfg);
            assert!(!e.is_null());
            kb_engine_free(e);
        }
    }

    #[test]
    fn null_handles_are_tolerated() {
        unsafe {
            kb_engine_free(ptr::null_mut());
            kb_engine_output_free(ptr::null_mut());
            assert_eq!(kb_engine_get_mode(ptr::null()), KbInputMode::Zh);
            kb_engine_set_mode(ptr::null_mut(), KbInputMode::En);
            kb_engine_reset(ptr::null_mut());
            assert!(kb_engine_process_key(ptr::null_mut(), ptr::null()).is_null());
            assert!(kb_engine_select_candidate(ptr::null_mut(), 0).is_null());
            assert!(kb_engine_select_candidate_global(ptr::null_mut(), 0).is_null());
            assert!(kb_engine_commit_raw(ptr::null_mut()).is_null());
            assert!(kb_engine_get_emoji(ptr::null(), ptr::null(), ptr::null()).is_null());
            assert_eq!(kb_engine_snippet_add(ptr::null_mut(), ptr::null(), ptr::null(), ptr::null()), 0);
            assert!(kb_engine_snippet_list(ptr::null(), 10).is_null());
            assert!(!kb_engine_snippet_remove(ptr::null_mut(), 1));
            kb_snippet_list_free(ptr::null_mut());
            assert!(kb_engine_stats_snapshot_json(ptr::null()).is_null());
            assert!(kb_engine_stats_summary_json(ptr::null()).is_null());
            assert!(kb_engine_user_report_json(
                ptr::null(),
                ptr::null(),
                ptr::null(),
                ptr::null(),
                ptr::null(),
                ptr::null(),
                ptr::null(),
                false,
                ptr::null(),
                ptr::null(),
                ptr::null(),
            )
            .is_null());
            assert_eq!(kb_scrub_classify(ptr::null()), 0);
            assert!(kb_scrub_redact(ptr::null()).is_null());
            kb_string_free(ptr::null_mut());
            assert!(!kb_engine_save_user_data(ptr::null()));
        }
    }

    #[test]
    fn version_is_nul_terminated_nonempty() {
        let v = unsafe { std::ffi::CStr::from_ptr(kb_engine_version()) };
        assert!(!v.to_bytes().is_empty());
    }

    #[test]
    fn null_config_creates_default_engine() {
        unsafe {
            let e = kb_engine_new(ptr::null());
            assert!(!e.is_null());
            kb_engine_free(e);
        }
    }

    fn press(engine: *mut KbEngine, ch: char) -> *mut KbEngineOutput {
        let ev = KbKeyEvent {
            key_code: 0,
            codepoint: ch as u32,
            modifiers: KB_MOD_NONE,
            is_press: true,
        };
        unsafe { kb_engine_process_key(engine, &ev) }
    }

    #[test]
    fn ffi_dictionary_candidates_and_selection() {
        let mut d = kb_core::Dictionary::new();
        d.insert_zh("你好", "ni hao", 10.0);
        d.finalize();
        let path = std::env::temp_dir().join(format!("kb-ffi-test-{}.bin", std::process::id()));
        std::fs::write(&path, d.to_bytes()).unwrap();
        let dict_c = CString::new(path.to_str().unwrap()).unwrap();

        unsafe {
            let mut cfg = kb_engine_default_config();
            cfg.dict_path = dict_c.as_ptr();
            let engine = kb_engine_new(&cfg);
            assert!(!engine.is_null());

            let mut out: *mut KbEngineOutput = ptr::null_mut();
            for ch in "nihao".chars() {
                if !out.is_null() {
                    kb_engine_output_free(out);
                }
                out = press(engine, ch);
            }
            assert!((*out).candidate_count > 0);
            let first = &*(*out).candidates;
            assert_eq!(CStr::from_ptr(first.text).to_str().unwrap(), "你好");
            assert_eq!(first.kind, KB_CAND_ZH);
            assert!(!(*out).preedit_text.is_null());
            kb_engine_output_free(out);

            let picked = kb_engine_select_candidate(engine, 0);
            assert!(!picked.is_null());
            assert_eq!(
                CStr::from_ptr((*picked).commit_text).to_str().unwrap(),
                "你好"
            );
            kb_engine_output_free(picked);
            kb_engine_free(engine);
        }
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn ffi_learning_file_is_encrypted_and_legacy_db_is_migrated() {
        let dir = std::env::temp_dir().join(format!("kb-ffi-enc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let legacy = dir.join("user.db");
        std::fs::write(&legacy, "U\tni hao\t你好\t3\t7\n").unwrap();
        let legacy_c = CString::new(legacy.to_str().unwrap()).unwrap();

        unsafe {
            let mut cfg = kb_engine_default_config();
            cfg.user_db_path = legacy_c.as_ptr();
            let engine = kb_engine_new(&cfg);
            assert!(!engine.is_null());
            assert!(kb_engine_save_user_data(engine));
            kb_engine_free(engine);
        }
        let new_file = dir.join("user_learning.kbl");
        let raw = std::fs::read(&new_file).unwrap();
        assert!(raw.starts_with(b"KBLN"), "must be an encrypted container");
        assert!(!String::from_utf8_lossy(&raw).contains("ni hao"));
        assert!(!legacy.exists(), "legacy plaintext must be removed");
        let h = kb_core::learning::UserHistory::load_from_file(&new_file).unwrap();
        assert_eq!(h.lookup_unigrams("ni hao").len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ffi_save_user_data_persists_learning_and_ok_without_db_path() {
        let mut d = kb_core::Dictionary::new();
        d.insert_zh("你好", "ni hao", 10.0);
        d.finalize();
        let dir = std::env::temp_dir();
        let pid = std::process::id();
        let dict_path = dir.join(format!("kb-ffi-save-dict-{pid}.bin"));
        let db_path = dir.join(format!("kb-ffi-save-db-{pid}.bin"));
        let _ = std::fs::remove_file(&db_path);
        std::fs::write(&dict_path, d.to_bytes()).unwrap();
        let dict_c = CString::new(dict_path.to_str().unwrap()).unwrap();
        let db_c = CString::new(db_path.to_str().unwrap()).unwrap();

        unsafe {
            // No user DB path: saving is a successful no-op.
            let cfg = kb_engine_default_config();
            let plain = kb_engine_new(&cfg);
            assert!(kb_engine_save_user_data(plain));
            kb_engine_free(plain);

            let mut cfg = kb_engine_default_config();
            cfg.dict_path = dict_c.as_ptr();
            cfg.user_db_path = db_c.as_ptr();
            let engine = kb_engine_new(&cfg);
            assert!(!engine.is_null());
            for ch in "nihao".chars() {
                kb_engine_output_free(press(engine, ch));
            }
            kb_engine_output_free(kb_engine_select_candidate(engine, 0));
            assert!(kb_engine_save_user_data(engine));
            kb_engine_free(engine);
        }
        assert!(db_path.exists(), "learning file should be written");
        let _ = std::fs::remove_file(&dict_path);
        let _ = std::fs::remove_file(&db_path);
        let _ = std::fs::remove_file(db_path.with_extension("key"));
    }

    #[test]
    fn ffi_missing_dictionary_yields_null_engine() {
        let bad = CString::new("/nonexistent/dir/kb_dict.bin").unwrap();
        unsafe {
            let mut cfg = kb_engine_default_config();
            cfg.dict_path = bad.as_ptr();
            let engine = kb_engine_new(&cfg);
            assert!(engine.is_null());
        }
    }

    #[test]
    fn ffi_emoji_category_filter_and_query() {
        unsafe {
            let engine = kb_engine_new(ptr::null());
            let kao = CString::new("Kaomoji").unwrap();
            let list = kb_engine_get_emoji(engine, ptr::null(), kao.as_ptr());
            assert!((*list).count > 0);
            let items = std::slice::from_raw_parts((*list).items, (*list).count);
            for it in items {
                assert_eq!(CStr::from_ptr(it.category).to_str().unwrap(), "kaomoji");
            }
            kb_emoji_list_free(list);

            let q = CString::new("qqqqzzzz-nothing").unwrap();
            let none = kb_engine_get_emoji(engine, q.as_ptr(), ptr::null());
            assert_eq!((*none).count, 0);
            assert!((*none).items.is_null());
            kb_emoji_list_free(none);
            kb_engine_free(engine);
        }
    }

    #[test]
    fn map_key_event_translates_codes_digits_and_modifiers() {
        let ev = |key_code, codepoint, modifiers| KbKeyEvent {
            key_code,
            codepoint,
            modifiers,
            is_press: true,
        };
        let k = map_key_event(&ev(KB_KEY_ENTER, 0, KB_MOD_NONE)).unwrap();
        assert_eq!(k.code, KeyCode::Enter);
        assert!(k.is_key_down);
        let k = map_key_event(&ev(0, '7' as u32, KB_MOD_NONE)).unwrap();
        assert_eq!(k.code, KeyCode::Digit(7));
        // Ctrl+digit stays a plain character so shortcuts are not swallowed as selection.
        let k = map_key_event(&ev(0, '7' as u32, KB_MOD_CTRL | KB_MOD_SHIFT)).unwrap();
        assert_eq!(k.code, KeyCode::Char('7'));
        assert!(k.modifiers.ctrl && k.modifiers.shift && !k.modifiers.alt);
        // Raw key code is used as the scalar when no codepoint is supplied.
        assert_eq!(
            map_key_event(&ev('a' as u32, 0, KB_MOD_NONE)).unwrap().code,
            KeyCode::Char('a')
        );
        // Invalid scalar (surrogate) is rejected.
        assert!(map_key_event(&ev(0, 0xD800, KB_MOD_NONE)).is_none());
    }

    #[test]
    fn ffi_snippet_list_limit_and_text() {
        unsafe {
            let engine = kb_engine_new(ptr::null());
            assert!(!engine.is_null());
            for t in ["one", "two", "three"] {
                let c = CString::new(t).unwrap();
                assert!(kb_engine_snippet_add(engine, ptr::null(), c.as_ptr(), c.as_ptr()) > 0);
            }
            let empty = CString::new("").unwrap();
            assert_eq!(kb_engine_snippet_add(engine, ptr::null(), empty.as_ptr(), empty.as_ptr()), 0);
            assert_eq!(kb_engine_snippet_add(engine, ptr::null(), ptr::null(), ptr::null()), 0);
            let list = kb_engine_snippet_list(engine, 2);
            assert_eq!((*list).count, 2);
            kb_snippet_list_free(list);
            let all = kb_engine_snippet_list(engine, 100);
            assert_eq!((*all).count, 3);
            kb_snippet_list_free(all);
            kb_engine_free(engine);
        }
    }

    #[test]
    fn lossy_cstring_strips_interior_nul() {
        assert_eq!(to_cstring_lossy("a\0b").to_str().unwrap(), "ab");
        assert_eq!(to_cstring_lossy("").to_str().unwrap(), "");
    }

    #[test]
    fn ffi_invalid_inputs_are_rejected_without_side_effects() {
        unsafe {
            let engine = kb_engine_new(ptr::null());
            assert!(!engine.is_null());

            // A surrogate scalar cannot be mapped, so no output is produced.
            let bad = KbKeyEvent {
                key_code: 0,
                codepoint: 0xD800,
                modifiers: KB_MOD_NONE,
                is_press: true,
            };
            assert!(kb_engine_process_key(engine, &bad).is_null());
            // Null event pointer with a valid engine is also rejected.
            assert!(kb_engine_process_key(engine, ptr::null()).is_null());

            // Null snippet text is refused and nothing is stored.
            assert_eq!(kb_engine_snippet_add(engine, ptr::null(), ptr::null(), ptr::null()), 0);
            let list = kb_engine_snippet_list(engine, 10);
            assert_eq!((*list).count, 0);
            kb_snippet_list_free(list);

            // With nothing composed, commit_raw / select yield an output with no commit text.
            let raw = kb_engine_commit_raw(engine);
            assert!(!raw.is_null());
            assert!((*raw).commit_text.is_null());
            kb_engine_output_free(raw);
            let sel = kb_engine_select_candidate(engine, 99);
            assert!(!sel.is_null());
            assert!((*sel).commit_text.is_null());
            kb_engine_output_free(sel);

            kb_engine_free(engine);
        }
    }

    #[test]
    fn map_key_event_rejects_missing_key_code_and_codepoint() {
        let ev = |key_code, codepoint| KbKeyEvent {
            key_code,
            codepoint,
            modifiers: KB_MOD_NONE,
            is_press: true,
        };
        // Matches the JNI path: both unset means no event, not a NUL character.
        assert!(map_key_event(&ev(KB_KEY_NONE, 0)).is_none());
        // A codepoint with no key code, or a raw key code with no codepoint, still maps.
        assert_eq!(
            map_key_event(&ev(KB_KEY_NONE, 'a' as u32)).unwrap().code,
            KeyCode::Char('a')
        );
        assert_eq!(
            map_key_event(&ev('b' as u32, 0)).unwrap().code,
            KeyCode::Char('b')
        );
        // process_key also returns null for the empty event, with no engine side effects.
        unsafe {
            let engine = kb_engine_new(ptr::null());
            assert!(!engine.is_null());
            let empty = ev(KB_KEY_NONE, 0);
            assert!(kb_engine_process_key(engine, &empty).is_null());
            kb_engine_free(engine);
        }
    }

    #[test]
    fn ffi_mode_and_sensitive_calls_tolerate_null_engine() {
        unsafe {
            assert_eq!(kb_engine_get_mode(ptr::null()), KbInputMode::Zh);
            assert_eq!(kb_engine_toggle_mode(ptr::null_mut()), KbInputMode::Zh);
            kb_engine_set_mode(ptr::null_mut(), KbInputMode::En);
            kb_engine_set_sensitive(ptr::null_mut(), true);
            kb_engine_reset(ptr::null_mut());
        }
    }

    #[test]
    fn ffi_select_candidate_global_selects_and_rejects_out_of_range() {
        let mut d = kb_core::Dictionary::new();
        for (word, score) in [
            ("一", 10.0),
            ("二", 9.0),
            ("三", 8.0),
            ("四", 7.0),
            ("五", 6.0),
            ("六", 5.0),
            ("七", 4.0),
        ] {
            d.insert_zh(word, "yi", score);
        }
        d.finalize();
        let path =
            std::env::temp_dir().join(format!("kb-ffi-global-sel-{}.bin", std::process::id()));
        std::fs::write(&path, d.to_bytes()).unwrap();
        let dict_c = CString::new(path.to_str().unwrap()).unwrap();

        unsafe {
            let mut cfg = kb_engine_default_config();
            cfg.dict_path = dict_c.as_ptr();
            let engine = kb_engine_new(&cfg);
            assert!(!engine.is_null());

            let out1 = press(engine, 'y');
            kb_engine_output_free(out1);
            let out2 = press(engine, 'i');
            assert!(!out2.is_null());
            assert!((*out2).candidate_count >= 7);
            let target_text = CStr::from_ptr((*(*out2).candidates.add(6)).text)
                .to_str()
                .unwrap()
                .to_string();
            let total = (*out2).candidate_count;
            kb_engine_output_free(out2);

            let oob = kb_engine_select_candidate_global(engine, total + 10);
            assert!(!oob.is_null());
            assert!(!(*oob).consumed);
            assert!((*oob).commit_text.is_null());
            kb_engine_output_free(oob);

            let picked = kb_engine_select_candidate_global(engine, 6);
            assert!(!picked.is_null());
            assert!((*picked).consumed);
            assert_eq!(
                CStr::from_ptr((*picked).commit_text).to_str().unwrap(),
                target_text
            );
            kb_engine_output_free(picked);

            kb_engine_free(engine);
        }
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn ffi_user_report_json_and_stats_summary_roundtrip() {
        unsafe {
            let engine = kb_engine_new(ptr::null());
            assert!(!engine.is_null());
            kb_engine_set_current_day(engine, 20_300);

            let summary = kb_engine_stats_summary_json(engine);
            assert!(!summary.is_null());
            let summary_s = CStr::from_ptr(summary).to_str().unwrap();
            assert!(summary_s.contains("\"generatedDay\":20300"), "{summary_s}");
            kb_string_free(summary);

            let app = CString::new("kb-ime-test").unwrap();
            let ver = CString::new("0.1.0").unwrap();
            let host = CString::new("linux").unwrap();
            let ts = CString::new("2027-01-02T00:00:00Z").unwrap();
            let plat = CString::new("linux-x64").unwrap();
            let secret = "my-secret-client-key-xyz";
            let note = CString::new(format!("issue note with {secret}")).unwrap();
            let key = CString::new(secret).unwrap();

            let report = kb_engine_user_report_json(
                engine,
                app.as_ptr(),
                ver.as_ptr(),
                host.as_ptr(),
                ts.as_ptr(),
                plat.as_ptr(),
                note.as_ptr(),
                true,
                key.as_ptr(),
                ptr::null(),
                ptr::null(),
            );
            assert!(!report.is_null());
            let report_s = CStr::from_ptr(report).to_str().unwrap();
            assert!(report_s.contains("\"schema_version\":1"), "{report_s}");
            assert!(report_s.contains("stats_today"), "{report_s}");
            assert!(!report_s.contains(secret), "secret leaked: {report_s}");
            assert!(report_s.contains("[REDACTED]"), "{report_s}");
            kb_string_free(report);

            kb_engine_free(engine);
        }
    }
}
