# Public Interfaces

Everything here is derived from the code at version 0.1.0. The Rust API is also documented with rustdoc (`cargo doc --workspace --no-deps --open`).

Layering: hosts (Fcitx5, TSF daemon, macOS app, Android service) talk to `kb-core` through either the C ABI (`kb-ffi`, used by Linux/macOS/Windows) or JNI (`kb-jni`, Android). The two bridges expose different subsets of `kb-core` (compared in section 4).

All interfaces process typed text on-device only. None of them performs network I/O.

---

## 1. `kb-core` (Rust)

Crate `kb_core`; no dependencies. Re-exported at the crate root: `Engine`, `Dictionary`, `WordEntry`, `EngineConfig`, `DecoderTuning`, `FuzzyConfig`, `InputMode`, `KeyCode`, `KeyEvent`, `Modifiers`, `Candidate`, `CandidateSource`, `EngineOutput`, `EmojiCategory`, `EmojiEntry`, `Snippet`, `SnippetStore`, `DayStats`, `StatsStore`, `UserReport`, `build_user_report_json`, `Reranker`, `PinyinScheme`, `CoreError`. Public modules: `decoder`, `dict`, `emoji`, `engine`, `learning`, `pinyin`, `punctuation`, `report`, `scrub`, `secure_store`, `shuangpin`, `snippets`, `stats`, `types`. **Clipboard content is never recorded** (no clipboard history anywhere in the core); the only stored phrases are explicit snippets, and diagnostics go through the incident inbox, not keyboard storage.

### 1.1 Creating an engine

```rust
use kb_core::{Engine, EngineConfig, KeyEvent, KeyCode};

let mut engine = Engine::new(EngineConfig {
    dict_path: Some("data/kb_dict.bin".into()),
    ..EngineConfig::default()
})?;                                   // Err(CoreError) if the dictionary is unreadable/invalid
for ch in "nihao".chars() {
    engine.process_key(KeyEvent::char(ch));
}
let out = engine.process_key(KeyEvent::key_down(KeyCode::Space));
assert!(out.commit.is_some());         // top candidate committed
```

- `Engine::new(config)`: reads `dict_path` fully into memory (`fs::read`, then `Dictionary::from_bytes`); with no `dict_path` the dictionary is **empty**. If `user_db_path` is set the user history is loaded (a missing file is fine; an I/O-unreadable one is an error; a corrupt/undecryptable one is moved to `.bak` and learning starts empty). Legacy plain-text `user.db` is migrated automatically (see below).
- `Engine::with_dictionary(config, dict)`: use an in-memory `Dictionary` (what the tests do). A bad `user_db_path` is silently ignored here.
- `load_dictionary_bytes(&[u8])`: swap the dictionary at runtime.
- `set_reranker(Box<dyn Reranker>)`: install a reranker (see section 5).

### 1.2 `EngineConfig` defaults

| Field | Default | Meaning |
|---|---|---|
| `dict_path` | `None` | Path to compiled `KBDT` dictionary |
| `user_db_path` | `None` | Path of the encrypted user-learning file (use `user_learning.kbl`); a legacy `*.db` path is migrated to `user_learning.kbl` in the same directory; `None` means nothing is ever persisted |
| `initial_mode` | `Zh` | `InputMode::Zh` / `InputMode::En` |
| `fuzzy` | none enabled | `FuzzyConfig` flags: `zh_z`, `ch_c`, `sh_s`, `n_l`, `f_h`, `r_l`, `in_ing`, `en_eng`, `an_ang`, `ian_iang`, `uan_uang` (`FuzzyConfig::all()` / `none()`) |
| `page_size` | `5` | Candidates per page; digits `1..=page_size` pick a candidate |
| `max_candidates` | `50` | Hard cap on candidates after ranking |
| `enable_jianpin` | `true` | Initial-letter input such as `zg` |
| `enable_en_inline` | `true` | English completion candidates while typing letters |
| `enable_zh_punctuation` | `true` | ASCII to full-width Chinese punctuation |
| `enable_user_learning` | `true` | Record selections (also off while `sensitive_field`) |
| `snippet_capacity` | `200` | Explicit snippet store size (minimum 1) |
| `snippet_path` | `None` | Encrypted explicit-snippet file; `None` keeps snippets in memory only |
| `stats_path` | `None` | Encrypted daily aggregate counters file; `None` keeps counters in memory only |
| `enable_stats` | `true` | Local daily aggregate counters (no text, no cloud; inert until `set_current_day`, off in sensitive fields) |
| `sensitive_field` | `false` | Password-field mode; also settable with `set_sensitive_field` |
| `pinyin_scheme` | `Quanpin` | `PinyinScheme::{Quanpin, Microsoft, Xiaohe, NaturalCode}`; Double Pinyin when not `Quanpin`. Also `set_pinyin_scheme` (cancels the composition) / `pinyin_scheme()`; name/id helpers `from_name`, `name`, `from_id`, `id`. Module `shuangpin`: `encode_syllable`, `decode_pair`, `decode_keys`. |

### 1.3 Key handling: `Engine::process_key(KeyEvent) -> EngineOutput`

`KeyEvent { code: KeyCode, modifiers: Modifiers, is_key_down: bool }`; helpers `KeyEvent::char(c)`, `key_down(code)`, `key_up(code)`. `KeyCode` is `Char(char)`, `Digit(u8)`, `Backspace`, `Delete`, `Enter`, `Space`, `Tab`, `Escape`, `Shift`, `Left`, `Right`, `Up`, `Down`, `PageUp`, `PageDown`, `Home`, `End`.

Behavior (from `engine.rs`):

- **Shift tap**: Shift down then Shift up with no other key in between toggles ZH/EN on key-up. If a composition is in progress its raw ASCII is committed first. Any other key between the two cancels the toggle. A Shift-down while Ctrl/Alt/Meta is held does not arm the toggle.
- Key-ups of non-Shift keys and any key with Ctrl/Alt/Meta are not consumed (`consumed == false`): the host should pass them through.
- **EN mode**: keys are not consumed (host passes them through); typed characters are only tracked as context.
- **ZH mode, composing** (non-empty `raw_input`):
  - ASCII letters and `'` append to the composition; digits `1..=page_size` select that candidate on the current page. `Char('0'..='9')` out of range commits the top candidate followed by the digit; `Digit(n)` out of range is consumed and ignored. (Hosts using `kb-ffi`/`kb-jni` always send ASCII digits as `Digit`.)
  - `Space` commits the highlighted candidate; `Enter` commits the raw ASCII; `Escape` cancels; `Backspace` deletes the last character.
  - `-` / `[` and `PageUp` / `Left`: previous page. `=` / `]` and `PageDown` / `Right`: next page. `Up` / `Down` move the highlight within the page (wrapping).
  - Any other character (punctuation) commits the highlighted candidate followed by the mapped Chinese punctuation (or the character itself if unmapped).
- **ZH mode, not composing**: letters start a composition; mapped punctuation is committed directly (consumed); everything else is not consumed.
- Punctuation mapping (`punctuation.rs`) includes `, . ? ! : ; ( ) [ ] < > \ ^ _ ~ $` and paired smart quotes for `"` and `'`. `.` and `:` stay ASCII after a digit (`3.14`).
- Selecting a dictionary/user-history candidate records it in the user history (unless learning is disabled or the field is sensitive; emoji, inline-English, snippet, and raw-ASCII selections are not ZH learning signal — a raw ASCII term is learned only from its second scrub-clean commit, shape 2-32 chars of `[A-Za-z0-9_-]`). Learning is scrub-gated (see §1.5) and appends it to an internal context window (last 64 chars) used for bigram scoring. `set_context(text)` replaces that context.

`EngineOutput`:

| Field | Meaning |
|---|---|
| `consumed` | The engine handled the key; host must not forward it |
| `commit` | Text to insert into the application, if any |
| `preedit` | Display string with syllable separators (e.g. `zhong'guo`) |
| `raw_input` | Exact letters typed so far |
| `cursor_pos` | `preedit.len()` (UTF-8 bytes) |
| `candidates` | Full ranked candidate list (hosts scroll / dropdown) |
| `total_candidates` / `page` / `highlighted_index` | Paging state (`highlighted_index` is global: `page * page_size + index_in_page`) |
| `mode` | Current `InputMode` |

`Candidate { text, reading, annotation: Option<String>, score: f64, source }`. `CandidateSource` is `Dictionary`, `UserHistory`, `EnglishInline`, `RawAscii`, `Emoji`, `Snippet`. Annotations used by the decoder: `"EN"`, `"ASCII"`, `"typo"`, `"emoji"`, `"learned"`; snippet candidates carry their label as the annotation. The raw typed string is appended as the last candidate (score `-100`, `RawAscii`) if not already present, before the `max_candidates` cap is applied.

Other methods: `select_candidate(index_in_page)`, `select_candidate_global(index)`, `commit_raw()`, `next_page()`, `prev_page()`, `reset_composition()`, `mode()/set_mode()/toggle_mode()`, `set_fuzzy_config()` (recomputes live candidates), `set_sensitive_field()/is_sensitive_field()`, `config()`.

### 1.4 Emoji, symbols, kaomoji

`search_emoji(query, Option<EmojiCategory>)` and `all_emoji(category)` return `Vec<EmojiEntry { value, category, keywords, label }>`. Categories: `Emoji`, `Symbol`, `Kaomoji`. The built-in catalog is small (about 60 entries). When the file `data/raw/emoji_cldr.tsv` (or `../data/raw/emoji_cldr.tsv`) exists relative to the process working directory, its entries are added to the Emoji category (see `docs/DEVELOPMENT.md`). While composing, if the top candidate is a short Chinese word that is a keyword of an emoji, that emoji is inserted as a candidate (annotation `"emoji"`) at index 3 (fourth slot), or at the end if there are fewer candidates.

### 1.5 Explicit snippets, scrub, and daily aggregate stats

**Snippets / custom phrases** （自定义短语）: `snippet_add(trigger: Option<&str>, label, text) -> Result<u64, CoreError>`, `snippet_list() -> Vec<Snippet { id, trigger, label, text, pinned, priority }>`, `snippet_remove(id)`, `snippet_search(query)`. This explicit call is the only way phrase text is stored — clipboard content is never recorded. Adds are scrub-gated (below) and refused for empty/oversized text or malformed triggers (1-32 chars of `[A-Za-z0-9_;-']`, stored lowercase); re-adding a trigger updates it in place. When the raw composition exactly matches a trigger, the snippet surfaces as the top candidate (`CandidateSource::Snippet`), except in sensitive fields. With `snippet_path` set, snippets persist encrypted (same `secure_store` container as learning) and are saved on add/remove.

**Scrub** (`kb_core::scrub`): `classify(text) -> SensitiveKinds` (bitflags: private key, credential token, JWT, bearer token, secret assignment, token-bearing URL, payment card, OTP-with-context, high-entropy token, CN mobile, CN resident ID), `contains_sensitive(text)`, `redact(text)` (idempotent, `[REDACTED]` spans). Hand-written scanners, no dependencies. A bare 40/64-hex digest (git SHA) is deliberately not flagged alone. Learning records and snippet adds refuse flagged content; loading learning/snippet files purges flagged entries.

**Daily aggregate stats** (`kb_core::stats`): `set_current_day(day: i64)` (host-injected local day; counters are inert until set, retained 90 days), `stats_snapshot() -> Vec<DayStats>`, `stats_snapshot_json()` (per-day export), `stats_summary_json()` (aggregated today/last-7/last-30/retained windows for stats screens; hosts derive top-1 rate, corrections/100, etc. from the sums), `save_stats()`, plus host reports `note_external_backspace(count)` and `note_en_commit(chars)`. `DayStats` holds counters only — commits by mode/scheme/source, candidate-rank buckets, compositions started/cancelled, raw commits, backspaces, paging, composition/commit length buckets, fuzzy commits. No words, readings, app names, or sub-day timestamps. Sensitive fields record nothing. This is local-only by design (explicit user approval 2026-12-13 for local aggregates; no cloud path exists). **User report** (`kb_core::report`): `user_report_json(app, app_version, host_label, timestamp, platform, note, include_stats, secrets)` builds one incident-inbox bundle (schema_version 1, `trigger: "user:button"`) — note scrubbed, literal secrets (client key/endpoint/route) redacted verbatim, optional aggregate-stats state, no typed text/clipboard/learning data, fits the 8 KB cap. The core does no network I/O; hosts own the user-entered endpoint/route/client key (never baked into public builds) and POST only on explicit user action.

### 1.6 User learning

`UserHistory` (module `learning`) stores per-`(reading, word)` counts with a recency sequence, and `(previous word, word)` bigram counts. Persistence is explicit: call `Engine::save_user_history()`; it writes to `user_db_path` (no-op if `None`). **Format**: the file (`user_learning.kbl`) is encrypted with XChaCha20-Poly1305 (magic `KBLN`, version, algorithm, random 24-byte nonce, ciphertext+tag; written atomically, 0600 on Unix). The decrypted payload is tab-separated UTF-8 with lines `U\t<reading>\t<word>\t<count>\t<seq>` and `B\t<prev>\t<word>\t<count>`; it is not SQLite. The key lives in the OS keyring on Windows/macOS (default) or in `user_learning.key` next to the file on Linux/Android (see ARCHITECTURE §7). If the key source is temporarily unavailable while an encrypted file exists, nothing on disk is touched and saving is a no-op for that session; if no key and no encrypted file exist yet, the first key is created in the key file (migrated to the keyring later). `KeyProvider` has `existing_keys()` / `create_key()` (plus an optional `create_key_degraded()`, default `Err`); hosts should use `secure_store::key_for_write`. **Compatibility**: the frozen C ABI and JNI signatures are unchanged. A `user_db_path` ending in `.db` (e.g. old `user.db`) is treated as the legacy plain-text location: its contents are migrated to `user_learning.kbl` in the same directory and the plaintext is overwritten and deleted; subsequent saves write only the new file. Passing `<dir>/user_learning.kbl` also migrates a sibling `user.db` / `user_history.db`. Rust embedders can inject a key with `Engine::with_key_provider` and `secure_store::KeyProvider`.

### 1.7 `Dictionary` and the `KBDT` binary format

Build in code: `Dictionary::new()`, `insert_zh(word, pinyin, freq)` (pinyin is space-separated, lowercase, `ü` written `v`), `insert_bigram(prev, next, score)`, `insert_en(word, freq)`, then **`finalize()`** (sorts entries by frequency and the English list for prefix search; required before lookups and before `to_bytes()` for correct results). Then `to_bytes()` / `from_bytes(&[u8])`.

Lookups: `lookup_exact(pinyin)`, `lookup_jianpin(initials)` (up to 32 entries per key after `finalize`), `bigram_score(prev, next)`, `lookup_en_prefix(prefix, limit)`, and counts `zh_len()`, `en_len()`, `bigram_len()`.

`KBDT` v1 layout (all integers little-endian `u32`, floats `f32`, strings are a `u32` byte length plus UTF-8): magic `KBDT`; version `1`; ZH entries (`word`, `pinyin`, `freq`); trie nodes (child count, `(byte, child index)` pairs, entry count, entry indices); Jianpin index (key, count, indices); bigrams (`prev`, `next`, `score`); English words (`word`, `freq`). `from_bytes` rejects a wrong magic or version with `CoreError::InvalidFormat`. The file is fully deserialised into memory at load time (it is not memory-mapped).

`tools/dict-compiler` is the CLI producer of this format (see `docs/DEVELOPMENT.md`).

### 1.8 Pinyin utilities (`kb_core::pinyin`)

`segment_pinyin(input, enable_jianpin) -> (Vec<SyllableSpan>, preedit)`, `segment_pinyin_variants(input, enable_jianpin, max_variants)` (alternative `n`/`g`/`r` boundaries such as `fang'an` / `fan'gan`), `generate_typo_corrections(raw, max)` (transpositions, missing-`g` nasals, QWERTY-neighbor substitution; used only when no full-sentence decode exists), `expand_fuzzy_syllable`, `expand_fuzzy_initial`, `syllable_initial`, `is_valid_syllable`, `is_valid_initial`, and the tables `VALID_SYLLABLES`, `VALID_INITIALS`.

### 1.9 Errors

`CoreError::{Io(std::io::Error), InvalidFormat(String)}` implements `Display`, `Error`, and `From<io::Error>`.

---

## 2. C ABI: `kb-ffi` and `crates/kb-ffi/include/kb_ime.h`

`kb-ffi` builds `libkb_ffi.so` / `libkb_ffi.dylib` / `kb_ffi.dll` plus a static library. Include `kb_ime.h` (C99, `extern "C"` for C++). On Windows the header only adds `__declspec(dllexport)` when `KB_FFI_EXPORTS` is defined; consumers leave it undefined and link against the import library.

Rules:

- `KbEngine*` is opaque and **not thread-safe**; serialize calls per instance.
- Every `KbEngineOutput*` from `kb_engine_process_key`, `kb_engine_select_candidate`, `kb_engine_select_candidate_global`, `kb_engine_commit_raw` must be released with `kb_engine_output_free`. Strings and the candidate array inside it are owned by the output and are valid until it is freed. The same applies to `KbEmojiList` (`kb_emoji_list_free`) and `KbSnippetList` (`kb_snippet_list_free`); strings from `kb_engine_stats_snapshot_json` / `kb_engine_stats_summary_json` / `kb_engine_user_report_json` / `kb_scrub_redact` are freed with `kb_string_free`.
- Functions returning pointers return `NULL` on a `NULL` engine/event (or an unmappable key). All `free` functions accept `NULL`.
- All text is UTF-8, NUL-terminated.

Functions:

| Function | Notes |
|---|---|
| `kb_engine_default_config()` | `NULL` paths, `max_candidates = 50`, `enable_learning = true`, `enable_rerank = false`, no fuzzy flags |
| `kb_engine_new(const KbEngineConfig*)` | Returns `NULL` if the dictionary cannot be loaded; a `NULL` config uses core defaults. `dict_path` `NULL`/empty means **empty dictionary**. `user_db_path` `NULL`/empty means no persistence; the file is stored encrypted (see §1.6). |
| `kb_engine_free` | |
| `kb_engine_get_mode` / `set_mode` / `toggle_mode` | `KB_MODE_ZH = 0`, `KB_MODE_EN = 1` |
| `kb_engine_set_sensitive(engine, bool)` | Clears composition/context; disables learning, snippet surfacing, and stats |
| `kb_engine_reset` | Drops the composition without committing |
| `kb_engine_process_key(engine, const KbKeyEvent*)` | See key mapping below |
| `kb_engine_select_candidate(engine, index)` | `index` is **0-based within the current page** |
| `kb_engine_select_candidate_global(engine, index)` | `index` is **0-based across the full candidate list** |
| `kb_engine_commit_raw` | Commit typed ASCII |
| `kb_engine_get_emoji(engine, query, category)` | `query`/`category` may be `NULL`; category strings (case-insensitive): `emoji`, `symbol`, `kaomoji`; unknown means all |
| `kb_engine_snippet_add(engine, trigger, label, text)` | Returns snippet id, 0 on refusal (incl. scrub-flagged); `trigger` may be `NULL` |
| `kb_engine_snippet_list(limit)` / `kb_engine_snippet_remove(id)` | `limit = 0` lists all |
| `kb_engine_set_current_day(engine, day)` / `kb_engine_stats_snapshot_json` / `kb_engine_stats_summary_json` | Local daily aggregates JSON (per-day / aggregated windows); free with `kb_string_free` |
| `kb_engine_user_report_json(...)` | Incident-inbox bundle JSON for a user-initiated report; verbatim-redacts `client_key`/`endpoint`/`route`; free with `kb_string_free` |
| `kb_scrub_classify(text)` / `kb_scrub_redact(text)` | Sensitive-kind bitmask (0 = clean) / redacted copy (`kb_string_free`) |
| `kb_engine_save_user_data` | `false` on error or `NULL` engine |
| `kb_engine_version` | Static string, equals the crate version (`0.1.0`) |

Key mapping (`KbKeyEvent { key_code, codepoint, modifiers, is_press }`): a `key_code` listed in `KbKeyCode` (`KB_KEY_BACKSPACE` 0x08, `TAB` 0x09, `ENTER` 0x0D, `SHIFT` 0x10, `ESCAPE` 0x1B, `SPACE` 0x20, `PAGE_UP` 0x21, `PAGE_DOWN` 0x22, `LEFT` 0x25, `UP` 0x26, `RIGHT` 0x27, `DOWN` 0x28, `DELETE` 0x2E) maps to the named key. Anything else is a printable key: `codepoint` if non-zero, otherwise `key_code` is used as the scalar. ASCII digits without Ctrl/Alt/Meta become `Digit(n)`. Modifiers are a bitmask (`KB_MOD_SHIFT` 1, `CTRL` 2, `ALT` 4, `META` 8). Send Shift as separate key-down and key-up events (`is_press`) to get the tap-to-toggle behavior.

Output (`KbEngineOutput`): `consumed`, `commit_text` (`NULL` if none), `preedit_text`, `preedit_cursor`, `candidates` + `candidate_count` (full candidate list; `NULL` when empty), `highlighted_index`, `mode`. `KbCandidate` carries `text`, `reading`, `comment` (`NULL` if none), `score`, `kind` (`KB_CAND_ZH` 0 for dictionary and learned words, `KB_CAND_EN` 1, `KB_CAND_EMOJI` 2, `KB_CAND_RAW` 4, `KB_CAND_SNIPPET` 5). `KB_CAND_PUNCT` (3) is defined but never produced by the current engine.

Differences between the header, the engine, and what the FFI exposes today:

- `KbEngineConfig.enable_rerank`: when `true`, `kb_engine_new` installs the heuristic `kb_rerank::NeuralReranker` (no ONNX; on-device, deterministic). `kb_engine_default_config()` sets it to `false`, which behaves exactly as before.
- The FFI does not expose page navigation functions, `set_context`, fuzzy updates after creation, `page_size`, snippet search, or total candidate count. Paging is available only through keys (`PageUp`/`PageDown`, arrows, `-`/`=`, `[`/`]`). Fuzzy flags are fixed at `kb_engine_new` time, and `KbFuzzyConfig.ian_iang` / `uan_uang` were appended after `r_l` (they use former tail padding; zero-initialize the struct). `KbEngineConfig.snippet_path` / `stats_path` / `enable_stats` were appended after `enable_learning`; zero-initialize the struct (or use `kb_engine_default_config()`, which sets `enable_stats = true`).

`platforms/macos/Sources/CKbFfi/include/kb_ime_bridge.h` just `#include`s `kb_ime.h` for the SwiftPM `CKbFfi` module.

---

## 3. JNI: `kb-jni` and `KbEngineJni.kt`

Library `libkb_jni.so` (crate `kb-jni`, `cdylib`). Kotlin side: `platforms/android/app/src/main/java/com/kbime/jni/KbEngineJni.kt`, object `com.kbime.jni.KbEngineJni` (`System.loadLibrary("kb_jni")`; if loading fails `isNativeLoaded` stays `false` instead of throwing). The Rust symbols are `Java_com_kbime_jni_KbEngineJni_native*`, so the package, object name, and method names/signatures must stay in sync. The crate hand-rolls the few JNI vtable calls it needs (`NewStringUTF`, `GetStringUTFChars`, `ReleaseStringUTFChars`) instead of depending on a JNI crate.

The engine is addressed by a `Long` handle (a leaked `Box<Engine>` pointer). `0` means invalid; `nativeCreate` returns `0` on failure. Always call `nativeDestroy` exactly once.

| Kotlin method | Returns |
|---|---|
| `nativeCreate(dictPath: String?, userDbPath: String?, snippetPath: String?, statsPath: String?, maxCandidates: Int, enableRerank: Boolean, enableLearning: Boolean)` | handle (`enableRerank = true` installs the heuristic reranker) |
| `nativeDestroy(handle)` | |
| `nativeGetMode(handle)`, `nativeSetMode(handle, mode)`, `nativeToggleMode(handle)` | `0` = ZH, `1` = EN |
| `nativeSetSensitive(handle, Boolean)`, `nativeReset(handle)`, `nativeSaveUserData(handle): Boolean` | |
| `nativeSetPinyinScheme(handle, Int)` | 0 = Quanpin, 1 = Microsoft, 2 = Xiaohe, 3 = Natural Code Double Pinyin; unknown ids ignored; cancels the composition |
| `nativeSetFuzzy(handle, zhZ, chC, shS, nL, fH, inIng, enEng, anAng, rL, ianIang, uanUang)` | takes effect immediately |
| `nativeSetPageSize(handle, pageSize)` | candidates per page (engine clamps to `3..=9`; non-positive ignored) |
| `nativeSetStatsEnabled(handle, enable)` | toggle local daily aggregate counters on/off |
| `nativeProcessKey(handle, keyCode, codepoint, modifiers, isPress): String` | engine output JSON |
| `nativeSelectCandidate(handle, index): String` | engine output JSON (`index` page-relative) |
| `nativeSelectCandidateGlobal(handle, index): String` | engine output JSON (`index` global across the full candidate list) |
| `nativeCommitRaw(handle): String` | engine output JSON |
| `nativeGetEmoji(handle, query?, category?): String` | JSON array |
| `nativeEnSuggestions(handle, prefix, limit): String` | JSON array of English completions (`[]` in sensitive fields) |
| `nativePredictNext(handle, context, limit): String` | JSON array of next-word predictions (`[]` in sensitive fields) |
| `nativeSnippetAdd(handle, trigger, label, text): Long` | snippet id, 0 on refusal |
| `nativeSnippetList(handle): String`, `nativeSnippetRemove(handle, id): Boolean` | JSON `[{id,trigger,label,text,pinned}]` |
| `nativeSetCurrentDay(handle, day)`, `nativeStatsSnapshot(handle): String`, `nativeStatsSummary(handle): String` | local daily aggregates JSON (per-day / aggregated windows) |
| `nativeUserReport(handle, app, appVersion, hostLabel, timestamp, platform, note, includeStats, clientKey, endpoint, route): String` | incident-inbox bundle JSON (`trigger: "user:button"`); redacts `clientKey`/`endpoint`/`route` verbatim |
| `nativeAutoReport(handle, app, appVersion, hostLabel, timestamp, platform, stateType, tapSequence, stackJoined, clientKey, endpoint, route): String` | incident-inbox bundle JSON (`trigger: "auto:exception"`); tap types and normalized frames only |

Key codes and modifier bits are the same as the C header. Output JSON is built by hand in `kb-jni` (`output_to_json`, `emoji_to_json`, `snippets_to_json`); read those functions for the authoritative field list. Top-level keys of the engine output: `consumed`, `commitText`, `preeditText`, `preeditCursor`, `mode`, `highlightedIndex`, `candidates`. On a bad handle the bridge returns an inert JSON with `consumed:false`. The Kotlin parser is `model/EngineModels.kt`, covered by `EngineJsonParserTest`.

---

## 4. Which bridge exposes what

| Capability | `kb-core` | C ABI | JNI |
|---|---|---|---|
| Process key / select / commit raw | yes | yes | yes |
| Mode get/set/toggle | yes | yes | yes |
| Sensitive-field flag | yes | yes | yes |
| Fuzzy config at creation | yes | yes | no (use `nativeSetFuzzy`) |
| Fuzzy config update | yes | no | yes |
| Pinyin scheme (Double Pinyin) | yes | **no** (frozen header) | yes (`nativeSetPinyinScheme`) |
| Next/previous page, `set_context`, dictionary swap | yes | no | no |
| Emoji search | yes | yes | yes |
| Explicit snippets add/list/remove | yes | yes | yes |
| Snippet search | yes | no | no |
| Daily aggregate stats | yes | yes | yes |
| User report bundle | yes | yes | yes |
| Scrub classify/redact | yes | yes | no |
| Save user history | yes | yes | yes |
| Reranker | `set_reranker` (or `kb_rerank::new_engine`) | `enable_rerank` flag at creation (heuristic only) | `enableRerank` flag at creation (heuristic only) |

---

## 5. `kb-rerank`

`NeuralReranker` implements `kb_core::Reranker` (`fn rerank(&self, context: &str, pinyin: &str, candidates: &mut [Candidate])`). It is built with `NeuralReranker::new(RerankConfig)`.

```rust
use kb_rerank::{NeuralReranker, RerankConfig};
engine.set_reranker(Box::new(NeuralReranker::new(RerankConfig::new())));
```

- `RerankConfig { model_path, tokenizer_path, alpha }`. Use `RerankConfig::new()` (alpha `1.0`). `RerankConfig::default()` gives `alpha = 0.0`, which disables the heuristic bonuses.
- Always applied: a heuristic scorer adding bonuses scaled by `alpha`: `+1.2` when the candidate has one character per syllable (more than one syllable), `+0.8` for learned candidates when a context exists, `+1.5` for English candidates when the preedit contains an uppercase letter or digit. Raw-ASCII and emoji candidates keep their score. Candidates are then re-sorted. (Note that the engine appends the raw-ASCII fallback after reranking.)
- With the `onnx` Cargo feature and a valid model + tokenizer, `is_onnx_active()` is `true`; for inputs with at least 2 syllables the top 5 dictionary/learned candidates additionally get `avg_log_prob * alpha` added, computed with the last 12 characters of context. If the model or tokenizer is missing/invalid the reranker silently falls back to the heuristic only. The ONNX session is created with ONNX Runtime telemetry disabled (`with_telemetry(false)`).
- `kb_rerank::install(&mut engine, enable)` and `kb_rerank::new_engine(config, enable) -> Result<Engine, CoreError>` install the heuristic reranker when `enable` is true and do nothing when false. `kb-ffi` and `kb-jni` call `new_engine` with `enable_rerank` / `enableRerank`. They build `kb-rerank` without the `onnx` feature, so the C/JNI bridges only ever use the heuristic scorer (cheap, deterministic, no I/O, no network). The default is **off** (Rust: no reranker installed; C: `enable_rerank = false`; Android: preference `enable_rerank` = false). `kb-sim` does not use it.
