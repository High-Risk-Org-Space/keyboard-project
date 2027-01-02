//! Android JNI bridge for `kb-core` (`Java_com_kbime_jni_KbEngineJni_*`).
//!
//! Kotlin bindings live at `platforms/android/app/src/main/java/com/kbime/jni/KbEngineJni.kt`.
//! The `enableRerank` argument to `nativeCreate` installs the on-device heuristic
//! `kb_rerank::NeuralReranker` when true (default off in the Android app).
//! All text is processed on-device.

#![allow(non_snake_case)]

use std::ffi::{CStr, CString};
use std::fmt::Write as _;
use std::os::raw::{c_char, c_void};
use std::path::PathBuf;

use kb_core::{
    CandidateSource, EmojiCategory, EmojiEntry, Engine, EngineConfig, EngineOutput, Snippet,
    FuzzyConfig, InputMode, KeyCode, KeyEvent, Modifiers, PinyinScheme,
};

// Minimal JNI C-ABI definitions matching the standard JNINativeInterface vtable.
/// Opaque JNI environment pointer (vtable of function pointers).
pub type JNIEnv = *const *const *const c_void;
/// JNI `jclass` handle.
pub type JClass = *mut c_void;
/// JNI `jstring` handle.
pub type JString = *mut c_void;
/// JNI `jboolean`.
pub type JBoolean = u8;
/// JNI `jint`.
pub type JInt = i32;
/// JNI `jlong`.
pub type JLong = i64;

const JNI_TRUE: JBoolean = 1;

/// Panic guard for the JNI boundary: a Rust panic unwinding into the
/// JVM aborts the whole IME process (the "constant crashes" class of
/// bug). Every exported entry point runs inside `catch_unwind` and
/// returns a safe default instead; the host then resyncs its UI.
/// The panic payload is deliberately not logged (it could contain
/// typed text).
fn guard<T>(default: T, f: impl FnOnce() -> T) -> T {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(v) => v,
        Err(_) => default,
    }
}


const JNI_FALSE: JBoolean = 0;

const IDX_NEW_STRING_UTF: usize = 167;
const IDX_GET_STRING_UTF_CHARS: usize = 169;
const IDX_RELEASE_STRING_UTF_CHARS: usize = 170;

type NewStringUtfFn = unsafe extern "C" fn(JNIEnv, *const c_char) -> JString;
type GetStringUtfCharsFn = unsafe extern "C" fn(JNIEnv, JString, *mut JBoolean) -> *const c_char;
type ReleaseStringUtfCharsFn = unsafe extern "C" fn(JNIEnv, JString, *const c_char);

unsafe fn jstring_to_string(env: JNIEnv, s: JString) -> Option<String> {
    if env.is_null() || s.is_null() {
        return None;
    }
    let vtable = unsafe { *env };
    let get_fn: GetStringUtfCharsFn =
        unsafe { std::mem::transmute(*vtable.add(IDX_GET_STRING_UTF_CHARS)) };
    let rel_fn: ReleaseStringUtfCharsFn =
        unsafe { std::mem::transmute(*vtable.add(IDX_RELEASE_STRING_UTF_CHARS)) };

    let mut is_copy: JBoolean = 0;
    let ptr = unsafe { get_fn(env, s, &mut is_copy) };
    if ptr.is_null() {
        return None;
    }
    let out = unsafe { CStr::from_ptr(ptr) }
        .to_string_lossy()
        .into_owned();
    unsafe { rel_fn(env, s, ptr) };
    Some(out)
}

unsafe fn string_to_jstring(env: JNIEnv, s: &str) -> JString {
    if env.is_null() {
        return std::ptr::null_mut();
    }
    let vtable = unsafe { *env };
    let new_fn: NewStringUtfFn = unsafe { std::mem::transmute(*vtable.add(IDX_NEW_STRING_UTF)) };
    let cstr =
        CString::new(s).unwrap_or_else(|_| CString::new(s.replace('\0', "")).unwrap_or_default());
    unsafe { new_fn(env, cstr.as_ptr()) }
}

fn json_escape(out: &mut String, s: &str) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Serialize an [`EngineOutput`] as a JSON object (commit, preedit, candidates, paging, mode).
pub fn output_to_json(out: &EngineOutput) -> String {
    let mut s = String::with_capacity(256);
    s.push('{');
    let _ = write!(s, "\"consumed\":{},", out.consumed);
    s.push_str("\"commitText\":");
    match &out.commit {
        Some(c) => json_escape(&mut s, c),
        None => s.push_str("null"),
    }
    s.push_str(",\"preeditText\":");
    if out.preedit.is_empty() {
        s.push_str("null");
    } else {
        json_escape(&mut s, &out.preedit);
    }
    let mode_int = match out.mode {
        InputMode::Zh => 0,
        InputMode::En => 1,
    };
    let _ = write!(
        s,
        ",\"preeditCursor\":{},\"mode\":{},\"highlightedIndex\":{},\"candidates\":[",
        out.cursor_pos, mode_int, out.highlighted_index
    );

    for (idx, cand) in out.candidates.iter().enumerate() {
        if idx > 0 {
            s.push(',');
        }
        s.push_str("{\"text\":");
        json_escape(&mut s, &cand.text);
        s.push_str(",\"reading\":");
        json_escape(&mut s, &cand.reading);
        s.push_str(",\"comment\":");
        match &cand.annotation {
            Some(a) => json_escape(&mut s, a),
            None => s.push_str("null"),
        }
        let kind = match cand.source {
            CandidateSource::Dictionary | CandidateSource::UserHistory => 0,
            CandidateSource::EnglishInline => 1,
            CandidateSource::Emoji => 2,
            CandidateSource::RawAscii => 4,
            CandidateSource::Snippet => 5,
        };
        let _ = write!(s, ",\"score\":{:.4},\"kind\":{},\"consumed\":{}}}", cand.score, kind, cand.consumed);
    }
    s.push_str("]}");
    s
}

/// Serialize emoji catalog entries as a JSON array for the Kotlin side.
pub fn emoji_to_json(entries: &[EmojiEntry]) -> String {
    let mut s = String::with_capacity(entries.len() * 48 + 4);
    s.push('[');
    for (idx, e) in entries.iter().enumerate() {
        if idx > 0 {
            s.push(',');
        }
        s.push_str("{\"glyph\":");
        json_escape(&mut s, &e.value);
        s.push_str(",\"name\":");
        json_escape(&mut s, &e.label);
        s.push_str(",\"category\":");
        let cat = match e.category {
            EmojiCategory::Emoji => "emoji",
            EmojiCategory::Symbol => "symbol",
            EmojiCategory::Kaomoji => "kaomoji",
        };
        json_escape(&mut s, cat);
        s.push('}');
    }
    s.push(']');
    s
}

/// Serialize explicit snippets as a JSON array for the Kotlin side.
/// Clipboard content is never recorded, so there is no clipboard JSON.
pub fn snippets_to_json(items: &[Snippet]) -> String {
    let mut s = String::with_capacity(items.len() * 64 + 4);
    s.push('[');
    for (idx, item) in items.iter().enumerate() {
        if idx > 0 {
            s.push(',');
        }
        let _ = write!(s, "{{\"id\":{},\"trigger\":", item.id);
        match &item.trigger {
            Some(t) => json_escape(&mut s, t),
            None => s.push_str("null"),
        }
        s.push_str(",\"label\":");
        json_escape(&mut s, &item.label);
        s.push_str(",\"text\":");
        json_escape(&mut s, &item.text);
        let _ = write!(s, ",\"pinned\":{}}}", item.pinned);
    }
    s.push(']');
    s
}

fn map_key_event(
    key_code: i32,
    codepoint: i32,
    modifiers: i32,
    is_press: bool,
) -> Option<KeyEvent> {
    let mods = Modifiers {
        shift: (modifiers & 1) != 0,
        ctrl: (modifiers & 2) != 0,
        alt: (modifiers & 4) != 0,
        meta: (modifiers & 8) != 0,
    };

    let code = match key_code {
        0x08 => KeyCode::Backspace,
        0x09 => KeyCode::Tab,
        0x0D => KeyCode::Enter,
        0x10 => KeyCode::Shift,
        0x1B => KeyCode::Escape,
        0x20 => KeyCode::Space,
        0x21 => KeyCode::PageUp,
        0x22 => KeyCode::PageDown,
        0x25 => KeyCode::Left,
        0x26 => KeyCode::Up,
        0x27 => KeyCode::Right,
        0x28 => KeyCode::Down,
        0x2E => KeyCode::Delete,
        other => {
            let scalar = if codepoint > 0 {
                codepoint as u32
            } else if other > 0 {
                other as u32
            } else {
                return None;
            };
            let ch = char::from_u32(scalar)?;
            if ch.is_ascii_digit() && !mods.ctrl && !mods.alt && !mods.meta {
                KeyCode::Digit((ch as u8) - b'0')
            } else {
                KeyCode::Char(ch)
            }
        }
    };

    Some(KeyEvent {
        code,
        modifiers: mods,
        is_key_down: is_press,
    })
}

unsafe fn engine_mut<'a>(handle: JLong) -> Option<&'a mut Engine> {
    if handle == 0 {
        None
    } else {
        Some(unsafe { &mut *(handle as *mut Engine) })
    }
}

unsafe fn engine_ref<'a>(handle: JLong) -> Option<&'a Engine> {
    if handle == 0 {
        None
    } else {
        Some(unsafe { &*(handle as *const Engine) })
    }
}

/// # Safety
///
/// Must be called by the JVM through JNI with a valid `JNIEnv` and valid JNI
/// references. The `handle` must come from `nativeCreate` and not yet have been
/// destroyed. Any C string pointers obtained from the JVM must be valid,
/// non-null, NUL-terminated UTF-8.
#[no_mangle]
pub unsafe extern "C" fn Java_com_kbime_jni_KbEngineJni_nativeCreate(
    env: JNIEnv,
    _class: JClass,
    dict_path: JString,
    user_db_path: JString,
    snippet_path: JString,
    stats_path: JString,
    max_candidates: JInt,
    enable_rerank: JBoolean,
    enable_learning: JBoolean,
) -> JLong {
    guard(0, move || {
    let mut cfg = EngineConfig::default();
    if let Some(p) = unsafe { jstring_to_string(env, dict_path) } {
        if !p.is_empty() {
            cfg.dict_path = Some(PathBuf::from(p));
        }
    }
    if let Some(p) = unsafe { jstring_to_string(env, user_db_path) } {
        if !p.is_empty() {
            cfg.user_db_path = Some(PathBuf::from(p));
        }
    }
    if let Some(p) = unsafe { jstring_to_string(env, snippet_path) } {
        if !p.is_empty() {
            cfg.snippet_path = Some(PathBuf::from(p));
        }
    }
    if let Some(p) = unsafe { jstring_to_string(env, stats_path) } {
        if !p.is_empty() {
            cfg.stats_path = Some(PathBuf::from(p));
        }
    }
    if max_candidates > 0 {
        cfg.max_candidates = max_candidates as usize;
    }
    cfg.enable_user_learning = enable_learning != JNI_FALSE;

    create_engine_handle(cfg, enable_rerank != JNI_FALSE)
})
}

/// Builds the engine (installing the reranker when requested) and returns its
/// handle, or 0 on failure. Shared by `nativeCreate` and the unit tests.
fn create_engine_handle(cfg: EngineConfig, enable_rerank: bool) -> JLong {
    match kb_rerank::new_engine(cfg, enable_rerank) {
        Ok(engine) => Box::into_raw(Box::new(engine)) as JLong,
        Err(_) => 0,
    }
}

/// # Safety
///
/// Must be called by the JVM through JNI with a valid `JNIEnv` and valid JNI
/// references. The `handle` must come from `nativeCreate` and not yet have been
/// destroyed. Any C string pointers obtained from the JVM must be valid,
/// non-null, NUL-terminated UTF-8.
#[no_mangle]
pub unsafe extern "C" fn Java_com_kbime_jni_KbEngineJni_nativeDestroy(
    _env: JNIEnv,
    _class: JClass,
    handle: JLong,
) {
    guard((), move || {
    if handle != 0 {
        drop(unsafe { Box::from_raw(handle as *mut Engine) });
    }
})
}

/// # Safety
///
/// Must be called by the JVM through JNI with a valid `JNIEnv` and valid JNI
/// references. The `handle` must come from `nativeCreate` and not yet have been
/// destroyed. Any C string pointers obtained from the JVM must be valid,
/// non-null, NUL-terminated UTF-8.
#[no_mangle]
pub unsafe extern "C" fn Java_com_kbime_jni_KbEngineJni_nativeGetMode(
    _env: JNIEnv,
    _class: JClass,
    handle: JLong,
) -> JInt {
    guard(0, move || {
    match unsafe { engine_ref(handle) } {
        Some(e) => match e.mode() {
            InputMode::Zh => 0,
            InputMode::En => 1,
        },
        None => 0,
    }
})
}

/// # Safety
///
/// Must be called by the JVM through JNI with a valid `JNIEnv` and valid JNI
/// references. The `handle` must come from `nativeCreate` and not yet have been
/// destroyed. Any C string pointers obtained from the JVM must be valid,
/// non-null, NUL-terminated UTF-8.
#[no_mangle]
pub unsafe extern "C" fn Java_com_kbime_jni_KbEngineJni_nativeSetMode(
    _env: JNIEnv,
    _class: JClass,
    handle: JLong,
    mode: JInt,
) {
    guard((), move || {
    if let Some(e) = unsafe { engine_mut(handle) } {
        e.set_mode(if mode == 1 {
            InputMode::En
        } else {
            InputMode::Zh
        });
    }
})
}

/// # Safety
///
/// Must be called by the JVM through JNI with a valid `JNIEnv` and valid JNI
/// references. The `handle` must come from `nativeCreate` and not yet have been
/// destroyed. Any C string pointers obtained from the JVM must be valid,
/// non-null, NUL-terminated UTF-8.
#[no_mangle]
pub unsafe extern "C" fn Java_com_kbime_jni_KbEngineJni_nativeToggleMode(
    _env: JNIEnv,
    _class: JClass,
    handle: JLong,
) -> JInt {
    guard(0, move || {
    match unsafe { engine_mut(handle) } {
        Some(e) => match e.toggle_mode() {
            InputMode::Zh => 0,
            InputMode::En => 1,
        },
        None => 0,
    }
})
}

/// # Safety
///
/// Must be called by the JVM through JNI with a valid `JNIEnv` and valid JNI
/// references. The `handle` must come from `nativeCreate` and not yet have been
/// destroyed. Any C string pointers obtained from the JVM must be valid,
/// non-null, NUL-terminated UTF-8.
#[no_mangle]
pub unsafe extern "C" fn Java_com_kbime_jni_KbEngineJni_nativeSetSensitive(
    _env: JNIEnv,
    _class: JClass,
    handle: JLong,
    sensitive: JBoolean,
) {
    guard((), move || {
    if let Some(e) = unsafe { engine_mut(handle) } {
        e.set_sensitive_field(sensitive != JNI_FALSE);
    }
})
}

/// # Safety
///
/// Must be called by the JVM through JNI with a valid `JNIEnv` and valid JNI
/// references. The `handle` must come from `nativeCreate` and not yet have been
/// destroyed. Any C string pointers obtained from the JVM must be valid,
/// non-null, NUL-terminated UTF-8.
#[no_mangle]
pub unsafe extern "C" fn Java_com_kbime_jni_KbEngineJni_nativeReset(
    _env: JNIEnv,
    _class: JClass,
    handle: JLong,
) {
    guard((), move || {
    if let Some(e) = unsafe { engine_mut(handle) } {
        e.reset_composition();
    }
})
}

/// # Safety
///
/// Must be called by the JVM through JNI with a valid `JNIEnv` and valid JNI
/// references. The `handle` must come from `nativeCreate` and not yet have been
/// destroyed. Any C string pointers obtained from the JVM must be valid,
/// non-null, NUL-terminated UTF-8.
#[no_mangle]
pub unsafe extern "C" fn Java_com_kbime_jni_KbEngineJni_nativeSaveUserData(
    _env: JNIEnv,
    _class: JClass,
    handle: JLong,
) -> JBoolean {
    guard(JNI_FALSE, move || {
    match unsafe { engine_ref(handle) } {
        Some(e) if e.save_user_history().is_ok() => JNI_TRUE,
        _ => JNI_FALSE,
    }
})
}

/// # Safety
///
/// Must be called by the JVM through JNI with a valid `JNIEnv` and valid JNI
/// references. The `handle` must come from `nativeCreate` and not yet have been
/// destroyed. Any C string pointers obtained from the JVM must be valid,
/// non-null, NUL-terminated UTF-8.
#[no_mangle]
pub unsafe extern "C" fn Java_com_kbime_jni_KbEngineJni_nativeSetFuzzy(
    _env: JNIEnv,
    _class: JClass,
    handle: JLong,
    zh_z: JBoolean,
    ch_c: JBoolean,
    sh_s: JBoolean,
    n_l: JBoolean,
    f_h: JBoolean,
    in_ing: JBoolean,
    en_eng: JBoolean,
    an_ang: JBoolean,
    r_l: JBoolean,
    ian_iang: JBoolean,
    uan_uang: JBoolean,
) {
    guard((), move || {
    if let Some(e) = unsafe { engine_mut(handle) } {
        e.set_fuzzy_config(FuzzyConfig {
            zh_z: zh_z != JNI_FALSE,
            ch_c: ch_c != JNI_FALSE,
            sh_s: sh_s != JNI_FALSE,
            n_l: n_l != JNI_FALSE,
            f_h: f_h != JNI_FALSE,
            r_l: r_l != JNI_FALSE,
            in_ing: in_ing != JNI_FALSE,
            en_eng: en_eng != JNI_FALSE,
            an_ang: an_ang != JNI_FALSE,
            ian_iang: ian_iang != JNI_FALSE,
            uan_uang: uan_uang != JNI_FALSE,
        });
    }
})
}

/// Select the typing scheme: 0 = full Pinyin (default), 1 = Microsoft, 2 = Xiaohe,
/// 3 = Natural Code Double Pinyin (see `PinyinScheme::id`). Unknown ids are ignored.
/// A change cancels any in-progress composition.
///
/// # Safety
///
/// Must be called by the JVM through JNI with a valid `JNIEnv` and valid JNI
/// references. The `handle` must come from `nativeCreate` and not yet have been
/// destroyed.
#[no_mangle]
pub unsafe extern "C" fn Java_com_kbime_jni_KbEngineJni_nativeSetPinyinScheme(
    _env: JNIEnv,
    _class: JClass,
    handle: JLong,
    scheme: JInt,
) {
    guard((), move || {
    if let (Some(e), Some(s)) = (unsafe { engine_mut(handle) }, PinyinScheme::from_id(scheme)) {
        e.set_pinyin_scheme(s);
    }
})
}

/// # Safety
///
/// Must be called by the JVM through JNI with a valid `JNIEnv` and valid JNI
/// references. The `handle` must come from `nativeCreate` and not yet have been
/// destroyed. Any C string pointers obtained from the JVM must be valid,
/// non-null, NUL-terminated UTF-8.
#[no_mangle]
pub unsafe extern "C" fn Java_com_kbime_jni_KbEngineJni_nativeSetPageSize(
    _env: JNIEnv,
    _class: JClass,
    handle: JLong,
    page_size: JInt,
) {
    guard((), move || {
    if let Some(e) = unsafe { engine_mut(handle) } {
        if page_size > 0 {
            e.set_page_size(page_size as usize);
        }
    }
})
}

/// # Safety
///
/// Must be called by the JVM through JNI with a valid `JNIEnv` and valid JNI
/// references. The `handle` must come from `nativeCreate` and not yet have been
/// destroyed. Any C string pointers obtained from the JVM must be valid,
/// non-null, NUL-terminated UTF-8.
#[no_mangle]
pub unsafe extern "C" fn Java_com_kbime_jni_KbEngineJni_nativeSetStatsEnabled(
    _env: JNIEnv,
    _class: JClass,
    handle: JLong,
    enable: JBoolean,
) {
    guard((), move || {
    if let Some(e) = unsafe { engine_mut(handle) } {
        e.set_enable_stats(enable != JNI_FALSE);
    }
})
}

/// # Safety
///
/// Must be called by the JVM through JNI with a valid `JNIEnv` and valid JNI
/// references. The `handle` must come from `nativeCreate` and not yet have been
/// destroyed. Any C string pointers obtained from the JVM must be valid,
/// non-null, NUL-terminated UTF-8.
#[no_mangle]
pub unsafe extern "C" fn Java_com_kbime_jni_KbEngineJni_nativeProcessKey(
    env: JNIEnv,
    _class: JClass,
    handle: JLong,
    key_code: JInt,
    codepoint: JInt,
    modifiers: JInt,
    is_press: JBoolean,
) -> JString {
    guard(std::ptr::null_mut(), move || {
    let json = match (
        unsafe { engine_mut(handle) },
        map_key_event(key_code, codepoint, modifiers, is_press != JNI_FALSE),
    ) {
        (Some(e), Some(ev)) => output_to_json(&e.process_key(ev)),
        _ => "{\"consumed\":false,\"commitText\":null,\"preeditText\":null,\"preeditCursor\":0,\"mode\":0,\"highlightedIndex\":0,\"candidates\":[]}".to_owned(),
    };
    unsafe { string_to_jstring(env, &json) }
})
}

/// # Safety
///
/// Must be called by the JVM through JNI with a valid `JNIEnv` and valid JNI
/// references. The `handle` must come from `nativeCreate` and not yet have been
/// destroyed. Any C string pointers obtained from the JVM must be valid,
/// non-null, NUL-terminated UTF-8.
#[no_mangle]
pub unsafe extern "C" fn Java_com_kbime_jni_KbEngineJni_nativeSelectCandidate(
    env: JNIEnv,
    _class: JClass,
    handle: JLong,
    index: JInt,
) -> JString {
    guard(std::ptr::null_mut(), move || {
    let json = match unsafe { engine_mut(handle) } {
        Some(e) if index >= 0 => output_to_json(&e.select_candidate(index as usize)),
        _ => "{\"consumed\":false,\"commitText\":null,\"preeditText\":null,\"preeditCursor\":0,\"mode\":0,\"highlightedIndex\":0,\"candidates\":[]}".to_owned(),
    };
    unsafe { string_to_jstring(env, &json) }
})
}

/// # Safety
///
/// Must be called by the JVM through JNI with a valid `JNIEnv` and valid JNI
/// references. The `handle` must come from `nativeCreate` and not yet have been
/// destroyed.
#[no_mangle]
pub unsafe extern "C" fn Java_com_kbime_jni_KbEngineJni_nativeSelectCandidateGlobal(
    env: JNIEnv,
    _class: JClass,
    handle: JLong,
    index: JInt,
) -> JString {
    guard(std::ptr::null_mut(), move || {
    let json = match unsafe { engine_mut(handle) } {
        Some(e) if index >= 0 => output_to_json(&e.select_candidate_global(index as usize)),
        _ => "{\"consumed\":false,\"commitText\":null,\"preeditText\":null,\"preeditCursor\":0,\"mode\":0,\"highlightedIndex\":0,\"candidates\":[]}".to_owned(),
    };
    unsafe { string_to_jstring(env, &json) }
})
}

/// # Safety
///
/// Must be called by the JVM through JNI with a valid `JNIEnv` and valid JNI
/// references. The `handle` must come from `nativeCreate` and not yet have been
/// destroyed. Any C string pointers obtained from the JVM must be valid,
/// non-null, NUL-terminated UTF-8.
#[no_mangle]
pub unsafe extern "C" fn Java_com_kbime_jni_KbEngineJni_nativeCommitRaw(
    env: JNIEnv,
    _class: JClass,
    handle: JLong,
) -> JString {
    guard(std::ptr::null_mut(), move || {
    let json = match unsafe { engine_mut(handle) } {
        Some(e) => output_to_json(&e.commit_raw()),
        None => "{\"consumed\":false,\"commitText\":null,\"preeditText\":null,\"preeditCursor\":0,\"mode\":0,\"highlightedIndex\":0,\"candidates\":[]}".to_owned(),
    };
    unsafe { string_to_jstring(env, &json) }
})
}

/// # Safety
///
/// Must be called by the JVM through JNI with a valid `JNIEnv` and valid JNI
/// references. The `handle` must come from `nativeCreate` and not yet have been
/// destroyed. Any C string pointers obtained from the JVM must be valid,
/// non-null, NUL-terminated UTF-8.
#[no_mangle]
pub unsafe extern "C" fn Java_com_kbime_jni_KbEngineJni_nativeGetEmoji(
    env: JNIEnv,
    _class: JClass,
    handle: JLong,
    query: JString,
    category: JString,
) -> JString {
    guard(std::ptr::null_mut(), move || {
    let json = match unsafe { engine_ref(handle) } {
        Some(e) => {
            let q = unsafe { jstring_to_string(env, query) }.unwrap_or_default();
            let cat = unsafe { jstring_to_string(env, category) }.and_then(|c| {
                match c.to_ascii_lowercase().as_str() {
                    "emoji" => Some(EmojiCategory::Emoji),
                    "symbol" => Some(EmojiCategory::Symbol),
                    "kaomoji" => Some(EmojiCategory::Kaomoji),
                    _ => None,
                }
            });
            let list = if q.is_empty() {
                e.all_emoji(cat).to_vec()
            } else {
                e.search_emoji(&q, cat)
            };
            emoji_to_json(&list)
        }
        None => "[]".to_owned(),
    };
    unsafe { string_to_jstring(env, &json) }
})
}

/// # Safety
///
/// Must be called by the JVM through JNI with a valid `JNIEnv` and valid JNI
/// references. The `handle` must come from `nativeCreate` and not yet have been
/// destroyed. Any C string pointers obtained from the JVM must be valid,
/// non-null, NUL-terminated UTF-8.
#[no_mangle]
pub unsafe extern "C" fn Java_com_kbime_jni_KbEngineJni_nativeEnSuggestions(
    env: JNIEnv,
    _class: JClass,
    handle: JLong,
    prefix: JString,
    limit: JInt,
) -> JString {
    guard(std::ptr::null_mut(), move || {
    let json = match unsafe { engine_ref(handle) } {
        Some(e) => {
            let prefix = unsafe { jstring_to_string(env, prefix) }.unwrap_or_default();
            let limit = if limit > 0 { limit as usize } else { 8 };
            let words = e.en_suggestions(&prefix, limit);
            let mut out = String::from("[");
            for (i, w) in words.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                json_escape(&mut out, w);
            }
            out.push(']');
            out
        }
        None => "[]".to_owned(),
    };
    unsafe { string_to_jstring(env, &json) }
})
}

/// # Safety
///
/// Must be called by the JVM through JNI with a valid `JNIEnv` and valid JNI
/// references. The `handle` must come from `nativeCreate` and not yet have been
/// destroyed. Any C string pointers obtained from the JVM must be valid,
/// non-null, NUL-terminated UTF-8.
#[no_mangle]
pub unsafe extern "C" fn Java_com_kbime_jni_KbEngineJni_nativePredictNext(
    env: JNIEnv,
    _class: JClass,
    handle: JLong,
    context: JString,
    limit: JInt,
) -> JString {
    guard(std::ptr::null_mut(), move || {
    let json = match unsafe { engine_ref(handle) } {
        Some(e) => {
            let context = unsafe { jstring_to_string(env, context) }.unwrap_or_default();
            let limit = if limit > 0 { limit as usize } else { 8 };
            let words = e.predict_next(&context, limit);
            let mut out = String::from("[");
            for (i, w) in words.iter().enumerate() {
                if i > 0 { out.push(','); }
                json_escape(&mut out, w);
            }
            out.push(']');
            out
        }
        None => "[]".to_owned(),
    };
    unsafe { string_to_jstring(env, &json) }
})
}

/// # Safety
///
/// Must be called by the JVM through JNI with a valid `JNIEnv` and valid JNI
/// references. The `handle` must come from `nativeCreate` and not yet have been
/// destroyed. Any C string pointers obtained from the JVM must be valid,
/// non-null, NUL-terminated UTF-8.
///
/// Adds an explicit snippet/custom phrase; returns its id, 0 on refusal
/// (including scrub-flagged content). Clipboard content is never recorded.
#[no_mangle]
pub unsafe extern "C" fn Java_com_kbime_jni_KbEngineJni_nativeSnippetAdd(
    env: JNIEnv,
    _class: JClass,
    handle: JLong,
    trigger: JString,
    label: JString,
    text: JString,
) -> JLong {
    guard(0, move || {
    let (Some(e), Some(text)) = (unsafe { engine_mut(handle) }, unsafe {
        jstring_to_string(env, text)
    }) else {
        return 0;
    };
    let trigger = unsafe { jstring_to_string(env, trigger) };
    let label = unsafe { jstring_to_string(env, label) }.unwrap_or_default();
    e.snippet_add(trigger.as_deref(), &label, &text)
        .map(|id| id as JLong)
        .unwrap_or(0)
})
}

/// # Safety
///
/// Same JNI contract as `nativeSnippetAdd`. Returns explicit snippets as JSON.
#[no_mangle]
pub unsafe extern "C" fn Java_com_kbime_jni_KbEngineJni_nativeSnippetList(
    env: JNIEnv,
    _class: JClass,
    handle: JLong,
) -> JString {
    guard(std::ptr::null_mut(), move || {
    let json = match unsafe { engine_ref(handle) } {
        Some(e) => snippets_to_json(&e.snippet_list()),
        None => "[]".to_owned(),
    };
    unsafe { string_to_jstring(env, &json) }
})
}

/// # Safety
///
/// Same JNI contract as `nativeSnippetAdd`. Removes a snippet by id.
#[no_mangle]
pub unsafe extern "C" fn Java_com_kbime_jni_KbEngineJni_nativeSnippetRemove(
    _env: JNIEnv,
    _class: JClass,
    handle: JLong,
    id: JLong,
) -> JBoolean {
    guard(JNI_FALSE, move || {
    if id <= 0 {
        return JNI_FALSE;
    }
    match unsafe { engine_mut(handle) } {
        Some(e) => {
            if e.snippet_remove(id as u64).unwrap_or(false) {
                JNI_TRUE
            } else {
                JNI_FALSE
            }
        }
        None => JNI_FALSE,
    }
})
}

/// # Safety
///
/// Same JNI contract as `nativeSnippetAdd`. Injects the host's current
/// local day number for local daily aggregate counters.
#[no_mangle]
pub unsafe extern "C" fn Java_com_kbime_jni_KbEngineJni_nativeSetCurrentDay(
    _env: JNIEnv,
    _class: JClass,
    handle: JLong,
    day: JLong,
) {
    guard((), move || {
    if let Some(e) = unsafe { engine_mut(handle) } {
        e.set_current_day(day);
    }
})
}

/// # Safety
///
/// Same JNI contract as `nativeSnippetAdd`. Returns local daily aggregate
/// counters as JSON (no text).
#[no_mangle]
pub unsafe extern "C" fn Java_com_kbime_jni_KbEngineJni_nativeStatsSnapshot(
    env: JNIEnv,
    _class: JClass,
    handle: JLong,
) -> JString {
    guard(std::ptr::null_mut(), move || {
    let json = match unsafe { engine_ref(handle) } {
        Some(e) => e.stats_snapshot_json(),
        None => "[]".to_owned(),
    };
    unsafe { string_to_jstring(env, &json) }
})
}

/// # Safety
///
/// Same JNI contract as `nativeSnippetAdd`. Returns aggregated
/// today/last-7/last-30/retained counters as a JSON object (no text).
#[no_mangle]
pub unsafe extern "C" fn Java_com_kbime_jni_KbEngineJni_nativeStatsSummary(
    env: JNIEnv,
    _class: JClass,
    handle: JLong,
) -> JString {
    guard(std::ptr::null_mut(), move || {
    let json = match unsafe { engine_ref(handle) } {
        Some(e) => e.stats_summary_json(),
        None => "{\"generatedDay\":0,\"windows\":[]}".to_owned(),
    };
    unsafe { string_to_jstring(env, &json) }
})
}

/// # Safety
///
/// Same JNI contract as `nativeSnippetAdd`. Builds an incident-inbox
/// bundle JSON for a user-initiated report; the host owns
/// endpoint/route/client key (user-entered after install) and performs
/// the POST. Secrets are redacted verbatim from the bundle.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn Java_com_kbime_jni_KbEngineJni_nativeUserReport(
    env: JNIEnv,
    _class: JClass,
    handle: JLong,
    app: JString,
    app_version: JString,
    host_label: JString,
    timestamp: JString,
    platform: JString,
    note: JString,
    include_stats: JBoolean,
    client_key: JString,
    endpoint: JString,
    route: JString,
) -> JString {
    guard(std::ptr::null_mut(), move || {
    let get = |s: JString| unsafe { jstring_to_string(env, s) }.unwrap_or_default();
    let (app, app_version, host_label, timestamp, platform, note) = (
        get(app),
        get(app_version),
        get(host_label),
        get(timestamp),
        get(platform),
        get(note),
    );
    let (client_key, endpoint, route) = (get(client_key), get(endpoint), get(route));
    let json = match unsafe { engine_ref(handle) } {
        Some(e) => e.user_report_json(
            &app,
            &app_version,
            &host_label,
            &timestamp,
            &platform,
            &note,
            include_stats != 0,
            &[&client_key, &endpoint, &route],
        ),
        None => "{}".to_owned(),
    };
    unsafe { string_to_jstring(env, &json) }
})
}


/// Automatic crash/unexpected-state report bundle. `state_type` and
/// `tap_sequence` are type labels only; `stack_joined` is newline-
/// separated class.method frames. Host owns endpoint/key and POSTs;
/// unconfigured hosts never call this. Panic-guarded like every
/// entry point so the reporter itself cannot crash-loop the IME.
///
/// # Safety
/// Same contract as the other entry points: valid JNIEnv/references,
/// handle from `nativeCreate` and not yet destroyed.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn Java_com_kbime_jni_KbEngineJni_nativeAutoReport(
    env: JNIEnv,
    _class: JClass,
    handle: JLong,
    app: JString,
    app_version: JString,
    host_label: JString,
    timestamp: JString,
    platform: JString,
    state_type: JString,
    tap_sequence: JString,
    stack_joined: JString,
    client_key: JString,
    endpoint: JString,
    route: JString,
) -> JString {
    guard(std::ptr::null_mut(), move || {
        let get = |s: JString| unsafe { jstring_to_string(env, s) }.unwrap_or_default();
        let (app, app_version, host_label, timestamp, platform) = (
            get(app),
            get(app_version),
            get(host_label),
            get(timestamp),
            get(platform),
        );
        let (state_type, tap_sequence, stack_joined) =
            (get(state_type), get(tap_sequence), get(stack_joined));
        let (client_key, endpoint, route) = (get(client_key), get(endpoint), get(route));
        let frames: Vec<&str> = stack_joined.lines().filter(|l| !l.is_empty()).collect();
        let json = match unsafe { engine_ref(handle) } {
            Some(e) => e.auto_report_json(
                &app,
                &app_version,
                &host_label,
                &timestamp,
                &platform,
                &state_type,
                &tap_sequence,
                &frames,
                &[&client_key, &endpoint, &route],
            ),
            None => "{}".to_owned(),
        };
        unsafe { string_to_jstring(env, &json) }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use kb_core::Candidate;

    #[test]
    fn json_serialization_escapes_and_formats() {
        let out = EngineOutput {
            consumed: true,
            commit: Some("你好\"world\"".into()),
            preedit: "ni'hao".into(),
            raw_input: "nihao".into(),
            cursor_pos: 6,
            candidates: vec![Candidate {
                text: "你好".into(),
                reading: "ni hao".into(),
                annotation: Some("ZH".into()),
                score: 1.5,
                source: CandidateSource::Dictionary,
                consumed: 0,
            }],
            total_candidates: 1,
            page: 0,
            highlighted_index: 0,
            mode: InputMode::Zh,
        };
        let json = output_to_json(&out);
        assert!(json.contains("\"consumed\":true"));
        assert!(json.contains("\"commitText\":\"你好\\\"world\\\"\""));
        assert!(json.contains("\"preeditText\":\"ni'hao\""));
        assert!(json.contains("\"text\":\"你好\""));
    }

    fn top_for(enable_rerank: bool) -> String {
        let mut d = kb_core::Dictionary::new();
        d.insert_zh("中", "zhong", 9.0);
        d.insert_zh("国", "guo", 9.0);
        d.insert_zh("中国", "zhong guo", 9.0);
        d.insert_zh("中国话", "zhong guo", 9.2);
        d.finalize();
        let path = std::env::temp_dir().join(format!(
            "kb_jni_rerank_{}_{enable_rerank}.kbdt",
            std::process::id()
        ));
        std::fs::write(&path, d.to_bytes()).unwrap();
        let cfg = EngineConfig {
            dict_path: Some(path.clone()),
            ..EngineConfig::default()
        };
        let handle = create_engine_handle(cfg, enable_rerank);
        assert_ne!(handle, 0);
        let mut top = String::new();
        for ch in "zhongguo".chars() {
            let e = unsafe { engine_mut(handle) }.unwrap();
            let out = e.process_key(KeyEvent {
                code: KeyCode::Char(ch),
                modifiers: Default::default(),
                is_key_down: true,
            });
            top = out.candidates[0].text.clone();
        }
        drop(unsafe { Box::from_raw(handle as *mut Engine) });
        let _ = std::fs::remove_file(path);
        top
    }

    #[test]
    fn jni_save_writes_encrypted_file_and_migrates_legacy_db() {
        let dir = std::env::temp_dir().join(format!("kb-jni-enc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let legacy = dir.join("user.db");
        std::fs::write(&legacy, "U\tni hao\t你好\t3\t7\n").unwrap();
        let cfg = EngineConfig {
            user_db_path: Some(legacy.clone()),
            ..EngineConfig::default()
        };
        let handle = create_engine_handle(cfg, false);
        assert_ne!(handle, 0);
        assert!(unsafe { engine_ref(handle) }
            .unwrap()
            .save_user_history()
            .is_ok());
        drop(unsafe { Box::from_raw(handle as *mut Engine) });
        let raw = std::fs::read(dir.join("user_learning.kbl")).unwrap();
        assert!(raw.starts_with(b"KBLN"));
        assert!(!String::from_utf8_lossy(&raw).contains("ni hao"));
        assert!(!legacy.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn jni_enable_rerank_changes_ranking_only_when_set() {
        assert_eq!(top_for(false), "中国话");
        assert_eq!(top_for(true), "中国");
    }

    #[test]
    fn guard_returns_default_on_panic() {
        assert_eq!(guard(7, || panic!("boom")), 7);
        assert_eq!(guard(7, || 3), 3);
    }

    /// Every Kotlin `external fun` in KbEngineJni must have a
    /// `#[no_mangle]` JNI export here. Without the attribute the
    /// symbol is mangled away and the JVM throws
    /// UnsatisfiedLinkError at call time — this shipped twice
    /// (nativeSelectCandidateGlobal, nativePredictNext): candidate
    /// taps silently committed nothing and cleared the composition
    /// on the emulator. Source scan, because the failure only
    /// exists in the linked .so, not in any Rust-level call.
    #[test]
    fn every_kotlin_external_has_no_mangle_export() {
        let kotlin = include_str!(
            "../../../platforms/android/app/src/main/java/com/kbime/jni/KbEngineJni.kt"
        );
        let declared: Vec<&str> = kotlin
            .lines()
            .filter_map(|line| line.trim().strip_prefix("external fun "))
            .filter_map(|rest| rest.split('(').next())
            .collect();
        assert!(
            declared.len() >= 20,
            "Kotlin external scan looks vacuous: {declared:?}"
        );

        // Map export name -> whether #[no_mangle] precedes it
        // (since the previous export definition).
        let source = include_str!("lib.rs");
        let mut exports: Vec<(&str, bool)> = Vec::new();
        let mut pending_no_mangle = false;
        for line in source.lines() {
            let line = line.trim();
            if line == "#[no_mangle]" {
                pending_no_mangle = true;
            } else if let Some(rest) =
                line.strip_prefix("pub unsafe extern \"C\" fn Java_com_kbime_jni_KbEngineJni_")
            {
                let name = rest.split('(').next().unwrap_or(rest);
                exports.push((name, pending_no_mangle));
                pending_no_mangle = false;
            }
        }

        for name in &declared {
            match exports.iter().find(|(export, _)| export == name) {
                Some((_, true)) => {}
                Some((_, false)) => {
                    panic!("JNI export for {name} is missing #[no_mangle]")
                }
                None => panic!("no JNI export in kb-jni for Kotlin external {name}"),
            }
        }
    }

    #[test]
    fn key_mapping_handles_digits_and_specials() {
        let ev1 = map_key_event(0x20, 0, 0, true).unwrap();
        assert!(matches!(ev1.code, KeyCode::Space));
        let ev2 = map_key_event(0, '3' as i32, 0, true).unwrap();
        assert!(matches!(ev2.code, KeyCode::Digit(3)));
        let ev3 = map_key_event(0, 'a' as i32, 1, true).unwrap();
        assert!(matches!(ev3.code, KeyCode::Char('a')));
        assert!(ev3.modifiers.shift);
    }

    #[test]
    fn json_escape_control_and_backslash() {
        let mut s = String::new();
        json_escape(&mut s, "a\\b\n\r\t\u{1}");
        assert_eq!(s, "\"a\\\\b\\n\\r\\t\\u0001\"");
    }

    #[test]
    fn emoji_and_snippet_json() {
        assert_eq!(emoji_to_json(&[]), "[]");
        assert_eq!(snippets_to_json(&[]), "[]");
        let e = EmojiEntry {
            value: "😀".into(),
            category: EmojiCategory::Kaomoji,
            keywords: vec![],
            label: "grin".into(),
        };
        assert_eq!(
            emoji_to_json(&[e.clone(), e]),
            "[{\"glyph\":\"😀\",\"name\":\"grin\",\"category\":\"kaomoji\"},{\"glyph\":\"😀\",\"name\":\"grin\",\"category\":\"kaomoji\"}]"
        );
        let c = Snippet {
            id: 7,
            trigger: Some("dz".into()),
            label: "addr".into(),
            text: "a\"b".into(),
            pinned: true,
            priority: 0,
        };
        assert_eq!(
            snippets_to_json(&[c]),
            "[{\"id\":7,\"trigger\":\"dz\",\"label\":\"addr\",\"text\":\"a\\\"b\",\"pinned\":true}]"
        );
    }

    #[test]
    fn key_mapping_edge_cases() {
        assert!(map_key_event(0, 0, 0, true).is_none());
        assert!(map_key_event(0, 0xD800, 0, true).is_none());
        // Ctrl+digit stays a char, not a candidate-select digit.
        let ev = map_key_event(0, '5' as i32, 2, true).unwrap();
        assert!(matches!(ev.code, KeyCode::Char('5')) && ev.modifiers.ctrl);
        let up = map_key_event(0x08, 0, 0, false).unwrap();
        assert!(matches!(up.code, KeyCode::Backspace) && !up.is_key_down);
        let all = map_key_event(0x2E, 0, 15, true).unwrap();
        assert!(
            all.modifiers.shift && all.modifiers.ctrl && all.modifiers.alt && all.modifiers.meta
        );
    }

    // --- Fake JNIEnv: lets the exported entry points run without a JVM. ---

    unsafe extern "C" fn fake_new_string_utf(_env: JNIEnv, s: *const c_char) -> JString {
        // Leak a copy; the "jstring" is just a pointer to a NUL-terminated buffer.
        let owned = unsafe { CStr::from_ptr(s) }.to_owned();
        owned.into_raw() as JString
    }
    unsafe extern "C" fn fake_get_chars(
        _env: JNIEnv,
        s: JString,
        _c: *mut JBoolean,
    ) -> *const c_char {
        s as *const c_char
    }
    unsafe extern "C" fn fake_release(_env: JNIEnv, _s: JString, _p: *const c_char) {}

    /// Build a fake vtable; returns (vtable storage, env-slot). Keep both alive.
    fn fake_env() -> (Vec<*const c_void>, Box<*const *const c_void>) {
        let mut vt: Vec<*const c_void> = vec![std::ptr::null(); 240];
        vt[IDX_NEW_STRING_UTF] = fake_new_string_utf as *const c_void;
        vt[IDX_GET_STRING_UTF_CHARS] = fake_get_chars as *const c_void;
        vt[IDX_RELEASE_STRING_UTF_CHARS] = fake_release as *const c_void;
        let slot = Box::new(vt.as_ptr());
        (vt, slot)
    }

    fn js(s: &str) -> JString {
        CString::new(s).unwrap().into_raw() as JString
    }

    fn read(s: JString) -> String {
        unsafe { CStr::from_ptr(s as *const c_char) }
            .to_string_lossy()
            .into_owned()
    }

    #[test]
    fn jni_entry_points_with_fake_env_full_lifecycle() {
        let (_vt, slot) = fake_env();
        let env: JNIEnv = &*slot as *const *const *const c_void;
        let null = std::ptr::null_mut();
        unsafe {
            let h = Java_com_kbime_jni_KbEngineJni_nativeCreate(env, null, null, null, null, null, 5, 0, 0);
            assert_ne!(h, 0);

            assert_eq!(
                Java_com_kbime_jni_KbEngineJni_nativeGetMode(env, null, h),
                0
            );
            Java_com_kbime_jni_KbEngineJni_nativeSetMode(env, null, h, 1);
            assert_eq!(
                Java_com_kbime_jni_KbEngineJni_nativeGetMode(env, null, h),
                1
            );
            assert_eq!(
                Java_com_kbime_jni_KbEngineJni_nativeToggleMode(env, null, h),
                0
            );
            Java_com_kbime_jni_KbEngineJni_nativeSetSensitive(env, null, h, 1);
            Java_com_kbime_jni_KbEngineJni_nativeSetFuzzy(
                env, null, h, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
            );
            Java_com_kbime_jni_KbEngineJni_nativeReset(env, null, h);

            // Double Pinyin selection: unknown ids ignored, valid ids applied.
            Java_com_kbime_jni_KbEngineJni_nativeSetPinyinScheme(env, null, h, 99);
            assert_eq!(
                (*(h as *const Engine)).pinyin_scheme(),
                PinyinScheme::Quanpin
            );
            Java_com_kbime_jni_KbEngineJni_nativeSetPinyinScheme(env, null, h, 2);
            assert_eq!(
                (*(h as *const Engine)).pinyin_scheme(),
                PinyinScheme::Xiaohe
            );
            Java_com_kbime_jni_KbEngineJni_nativeSetPinyinScheme(env, null, h, 0);
            Java_com_kbime_jni_KbEngineJni_nativeSetPinyinScheme(env, null, 0, 1);

            // Ids 1 (Microsoft), 3 (Natural Code) apply; negative ids are ignored.
            Java_com_kbime_jni_KbEngineJni_nativeSetPinyinScheme(env, null, h, 3);
            assert_eq!(
                (*(h as *const Engine)).pinyin_scheme(),
                PinyinScheme::NaturalCode
            );
            Java_com_kbime_jni_KbEngineJni_nativeSetPinyinScheme(env, null, h, -1);
            assert_eq!(
                (*(h as *const Engine)).pinyin_scheme(),
                PinyinScheme::NaturalCode
            );
            Java_com_kbime_jni_KbEngineJni_nativeSetPinyinScheme(env, null, h, 1);
            assert_eq!(
                (*(h as *const Engine)).pinyin_scheme(),
                PinyinScheme::Microsoft
            );

            // Double Pinyin through nativeProcessKey: Microsoft `p;` = ping (`;` is a syllable key).
            let mut last = String::new();
            for c in ['p', ';'] {
                let r = Java_com_kbime_jni_KbEngineJni_nativeProcessKey(
                    env, null, h, 0, c as i32, 0, 1,
                );
                last = read(r);
            }
            assert!(last.contains("\"preeditText\":\"ping\""), "{last}");

            // Switching scheme cancels the active composition.
            Java_com_kbime_jni_KbEngineJni_nativeSetPinyinScheme(env, null, h, 2);
            let r = Java_com_kbime_jni_KbEngineJni_nativeCommitRaw(env, null, h);
            assert!(!read(r).contains("\"commitText\":\"p;\""));
            let r =
                Java_com_kbime_jni_KbEngineJni_nativeProcessKey(env, null, h, 0, 'n' as i32, 0, 1);
            let r2 =
                Java_com_kbime_jni_KbEngineJni_nativeProcessKey(env, null, h, 0, 'i' as i32, 0, 1);
            assert!(read(r).contains("\"preeditText\":\"n\""));
            assert!(read(r2).contains("\"preeditText\":\"ni\""));
            Java_com_kbime_jni_KbEngineJni_nativeSetPinyinScheme(env, null, h, 0);
            Java_com_kbime_jni_KbEngineJni_nativeReset(env, null, h);

            // A printable key in Zh mode starts composing; result is valid JSON-ish.
            let r =
                Java_com_kbime_jni_KbEngineJni_nativeProcessKey(env, null, h, 0, 'n' as i32, 0, 1);
            let json = read(r);
            assert!(
                json.starts_with('{') && json.contains("\"consumed\":true"),
                "{json}"
            );
            assert!(json.contains("\"preeditText\":\"n\""), "{json}");

            // Invalid key (no code, no codepoint) falls back to the default output.
            let r = Java_com_kbime_jni_KbEngineJni_nativeProcessKey(env, null, h, 0, 0, 0, 1);
            assert!(read(r).contains("\"consumed\":false"));

            // Negative selection index is rejected without touching the engine.
            let r = Java_com_kbime_jni_KbEngineJni_nativeSelectCandidate(env, null, h, -1);
            assert!(read(r).contains("\"consumed\":false"));

            let r = Java_com_kbime_jni_KbEngineJni_nativeCommitRaw(env, null, h);
            assert!(read(r).contains("\"commitText\":\"n\""));

            // Emoji lookup with a category filter.
            let r =
                Java_com_kbime_jni_KbEngineJni_nativeGetEmoji(env, null, h, js(""), js("KAOMOJI"));
            let list = read(r);
            assert!(list.starts_with('[') && list.contains("\"category\":\"kaomoji\""));
            assert!(!list.contains("\"category\":\"emoji\""));

            // Explicit snippets only; clipboard content is never recorded.
            // Scrub-flagged snippet text is refused.
            assert_eq!(
                Java_com_kbime_jni_KbEngineJni_nativeSnippetAdd(
                    env, null, h, null, js("bad"), js("password: hunter2hunter2")
                ),
                0
            );
            Java_com_kbime_jni_KbEngineJni_nativeSetSensitive(env, null, h, 0);
            let sid = Java_com_kbime_jni_KbEngineJni_nativeSnippetAdd(
                env, null, h, js("dz"), js("Address"), js("1 Example Street"),
            );
            assert!(sid > 0);
            let l = read(Java_com_kbime_jni_KbEngineJni_nativeSnippetList(env, null, h));
            assert!(l.contains("\"text\":\"1 Example Street\""));
            assert_eq!(
                Java_com_kbime_jni_KbEngineJni_nativeSnippetRemove(env, null, h, sid),
                1
            );
            assert_eq!(
                read(Java_com_kbime_jni_KbEngineJni_nativeSnippetList(env, null, h)),
                "[]"
            );
            Java_com_kbime_jni_KbEngineJni_nativeSetCurrentDay(env, null, h, 20_300);
            let stats = read(Java_com_kbime_jni_KbEngineJni_nativeStatsSnapshot(env, null, h));
            assert!(stats.contains("\"day\":20300"), "{stats}");

            // Without a user db path, saving is a successful no-op or a clean failure; must not crash.
            let _ = Java_com_kbime_jni_KbEngineJni_nativeSaveUserData(env, null, h);

            Java_com_kbime_jni_KbEngineJni_nativeDestroy(env, null, h);
            // Handle 0 is tolerated everywhere.
            Java_com_kbime_jni_KbEngineJni_nativeDestroy(env, null, 0);
            assert_eq!(
                Java_com_kbime_jni_KbEngineJni_nativeToggleMode(env, null, 0),
                0
            );
            assert_eq!(
                read(Java_com_kbime_jni_KbEngineJni_nativeSnippetList(env, null, 0)),
                "[]"
            );
        }
    }

    #[test]
    fn jni_create_fails_on_missing_dict_and_null_env_is_safe() {
        let (_vt, slot) = fake_env();
        let env: JNIEnv = &*slot as *const *const *const c_void;
        let null = std::ptr::null_mut();
        unsafe {
            let h = Java_com_kbime_jni_KbEngineJni_nativeCreate(
                env,
                null,
                js("/nonexistent/kb-dict.bin"),
                null,
                null,
                null,
                0,
                0,
                1,
            );
            assert_eq!(h, 0);
            // A null env yields a null jstring instead of crashing.
            let r =
                Java_com_kbime_jni_KbEngineJni_nativeSnippetList(std::ptr::null(), null, 0);
            assert!(r.is_null());
        }
    }

    #[test]
    fn jni_extended_entry_points_cover_global_select_predictions_stats_and_reports() {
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
        d.insert_en("hello", 9.0);
        d.insert_en("help", 8.0);
        d.insert_bigram("hello", "world", 5.0);
        d.finalize();
        let path = std::env::temp_dir().join(format!("kb-jni-ext-{}.kbdt", std::process::id()));
        std::fs::write(&path, d.to_bytes()).unwrap();

        let (_vt, slot) = fake_env();
        let env: JNIEnv = &*slot as *const *const *const c_void;
        let null = std::ptr::null_mut();
        unsafe {
            let h = Java_com_kbime_jni_KbEngineJni_nativeCreate(
                env,
                null,
                js(path.to_str().unwrap()),
                null,
                null,
                null,
                50,
                0,
                0,
            );
            assert_ne!(h, 0);

            // Page size clamps to 3..=9; non-positive values are ignored.
            Java_com_kbime_jni_KbEngineJni_nativeSetPageSize(env, null, h, 2);
            assert_eq!((*(h as *const Engine)).config().page_size, 3);
            Java_com_kbime_jni_KbEngineJni_nativeSetPageSize(env, null, h, 0);
            assert_eq!((*(h as *const Engine)).config().page_size, 3);
            Java_com_kbime_jni_KbEngineJni_nativeSetPageSize(env, null, h, 20);
            assert_eq!((*(h as *const Engine)).config().page_size, 9);
            Java_com_kbime_jni_KbEngineJni_nativeSetPageSize(env, null, 0, 4);

            // Stats toggle controls counter recording and stats summary reports windows.
            Java_com_kbime_jni_KbEngineJni_nativeSetCurrentDay(env, null, h, 20_400);
            Java_com_kbime_jni_KbEngineJni_nativeSetStatsEnabled(env, null, h, 0);
            Java_com_kbime_jni_KbEngineJni_nativeProcessKey(env, null, h, 0, 'y' as i32, 0, 1);
            Java_com_kbime_jni_KbEngineJni_nativeReset(env, null, h);
            let disabled_summary =
                read(Java_com_kbime_jni_KbEngineJni_nativeStatsSummary(env, null, h));
            assert!(
                disabled_summary.contains("\"compositionsStarted\":0"),
                "{disabled_summary}"
            );
            Java_com_kbime_jni_KbEngineJni_nativeSetStatsEnabled(env, null, h, 1);
            Java_com_kbime_jni_KbEngineJni_nativeSetStatsEnabled(env, null, 0, 0);

            // Global selection picks beyond the first page and rejects negative/OOB indices.
            Java_com_kbime_jni_KbEngineJni_nativeProcessKey(env, null, h, 0, 'y' as i32, 0, 1);
            let out = read(Java_com_kbime_jni_KbEngineJni_nativeProcessKey(
                env, null, h, 0, 'i' as i32, 0, 1,
            ));
            assert!(out.contains("\"text\":\"七\""), "{out}");

            assert!(
                read(Java_com_kbime_jni_KbEngineJni_nativeSelectCandidateGlobal(env, null, h, -1))
                    .contains("\"consumed\":false")
            );
            assert!(
                read(Java_com_kbime_jni_KbEngineJni_nativeSelectCandidateGlobal(env, null, h, 999))
                    .contains("\"consumed\":false")
            );
            assert!(
                read(Java_com_kbime_jni_KbEngineJni_nativeSelectCandidateGlobal(env, null, 0, 0))
                    .contains("\"consumed\":false")
            );
            let picked =
                read(Java_com_kbime_jni_KbEngineJni_nativeSelectCandidateGlobal(env, null, h, 6));
            assert!(picked.contains("\"consumed\":true"), "{picked}");
            assert!(picked.contains("\"commitText\":\"七\""), "{picked}");

            let summary = read(Java_com_kbime_jni_KbEngineJni_nativeStatsSummary(env, null, h));
            assert!(summary.contains("\"generatedDay\":20400"), "{summary}");
            assert!(summary.contains("\"commitsZh\":1"), "{summary}");
            assert_eq!(
                read(Java_com_kbime_jni_KbEngineJni_nativeStatsSummary(env, null, 0)),
                "{\"generatedDay\":0,\"windows\":[]}"
            );

            // English suggestions and next-word predictions work normally and clear in sensitive mode.
            let en =
                read(Java_com_kbime_jni_KbEngineJni_nativeEnSuggestions(env, null, h, js("hel"), 5));
            assert_eq!(en, "[\"hello\",\"help\"]");
            let pred =
                read(Java_com_kbime_jni_KbEngineJni_nativePredictNext(env, null, h, js("hello"), 5));
            assert_eq!(pred, "[\"world\"]");
            Java_com_kbime_jni_KbEngineJni_nativeSetSensitive(env, null, h, 1);
            assert_eq!(
                read(Java_com_kbime_jni_KbEngineJni_nativeEnSuggestions(env, null, h, js("hel"), 5)),
                "[]"
            );
            assert_eq!(
                read(Java_com_kbime_jni_KbEngineJni_nativePredictNext(env, null, h, js("hello"), 5)),
                "[]"
            );
            assert_eq!(
                read(Java_com_kbime_jni_KbEngineJni_nativeEnSuggestions(env, null, 0, js("hel"), 5)),
                "[]"
            );
            assert_eq!(
                read(Java_com_kbime_jni_KbEngineJni_nativePredictNext(env, null, 0, js("hello"), 5)),
                "[]"
            );
            Java_com_kbime_jni_KbEngineJni_nativeSetSensitive(env, null, h, 0);

            // User and auto reports include expected schema fields and redact secrets verbatim.
            let key = "secret-jni-key-12345";
            let endpoint = "https://inbox.invalid";
            let route = "/v1/custom-route";
            let user_report = read(Java_com_kbime_jni_KbEngineJni_nativeUserReport(
                env,
                null,
                h,
                js("kb-ime-android"),
                js("0.1.0"),
                js("android"),
                js("2027-01-02T00:00:00Z"),
                js("android-arm64"),
                js(&format!("note {key} {endpoint} {route}")),
                1,
                js(key),
                js(endpoint),
                js(route),
            ));
            assert!(user_report.contains("\"schema_version\":1"), "{user_report}");
            assert!(user_report.contains("\"trigger\":\"user:button\""), "{user_report}");
            assert!(user_report.contains("stats_today"), "{user_report}");
            assert!(!user_report.contains(key), "{user_report}");
            assert!(!user_report.contains(endpoint), "{user_report}");
            assert!(!user_report.contains(route), "{user_report}");
            assert_eq!(
                read(Java_com_kbime_jni_KbEngineJni_nativeUserReport(
                    env, null, 0, null, null, null, null, null, null, 0, null, null, null
                )),
                "{}"
            );

            let auto_report = read(Java_com_kbime_jni_KbEngineJni_nativeAutoReport(
                env,
                null,
                h,
                js("kb-ime-android"),
                js("0.1.0"),
                js("android"),
                js("2027-01-02T00:00:00Z"),
                js("android-arm64"),
                js("IllegalStateException"),
                js("letter,space"),
                js(&format!("KbIme.step\n{key}")),
                js(key),
                js(endpoint),
                js(route),
            ));
            assert!(auto_report.contains("\"trigger\":\"auto:exception\""), "{auto_report}");
            assert!(auto_report.contains("\"error_name\":\"IllegalStateException\""), "{auto_report}");
            assert!(auto_report.contains("KbIme.step"), "{auto_report}");
            assert!(!auto_report.contains(key), "{auto_report}");
            assert_eq!(
                read(Java_com_kbime_jni_KbEngineJni_nativeAutoReport(
                    env, null, 0, null, null, null, null, null, null, null, null, null, null, null
                )),
                "{}"
            );

            Java_com_kbime_jni_KbEngineJni_nativeDestroy(env, null, h);
        }
        let _ = std::fs::remove_file(&path);
    }
}
