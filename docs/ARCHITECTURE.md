# Keyboard Project — Architecture & Design Spec

> **Status:** Updated 27 Nov 2026 to describe the Milestone 1 tree (branch `claude/autonomous-2026-11-27`, which is `dev` plus the test, lint, and script fixes). Earlier baseline: 26 Nov 2026.
> **Goal:** A private, fully on-device, Sogou/Baidu-style bilingual (English + Simplified Chinese Pinyin) input method targeting both **desktop** (physical keyboard) and **mobile** (on-screen software keyboard).
> **Current targets** (per `AGENTS.md`, rule 4): Linux x64, Windows x64, macOS ARM64, Android arm64-v8a. iOS is out of scope (owner decision, 5 Dec 2026).

---

## 1. Core Decisions

| Area | Decision |
|---|---|
| **Shared Engine** | Custom **Rust** core from scratch (`crates/kb-core`), exposed via C-ABI (`crates/kb-ffi`) and Android JNI (`crates/kb-jni`) |
| **Decoding & Ranking** | Beam-pruned Viterbi-style segmentation decoder over an in-memory byte trie built from a compiled binary dictionary (`KBDT`). Per-keystroke work is bounded by small beam and span limits. An **optional** reranker hook (`kb-rerank`) can adjust candidates; a heuristic version ships, and an ONNX version is behind a feature flag. See §6 and §8. |
| **Desktop Priority** | **Windows x64 (TSF)** first, followed by **Linux x64** (Fcitx5) and **macOS ARM64** (InputMethodKit). IBus is still planned but not built yet; only the Fcitx5 host exists (see §7). |
| **Mobile Priority** | **Android `arm64-v8a`** (`InputMethodService`). iOS is out of scope. |
| **UX Model** | Classic Sogou/Baidu: `Shift` toggles EN/ZH, `Enter` commits raw ASCII in ZH mode, `Space` commits top candidate, inline English word detection & completion in ZH mode |
| **Privacy** | 100% on-device processing; zero cloud sync of typed text; clipboard content is never recorded. Local daily aggregate counters only (explicit user approval 2026-12-13; no text, no cloud path). Diagnostics go through the incident inbox, not keyboard storage. Learning/snippet/stats files are encrypted at rest (see §7). |
| **Visual Branding** | Subtle `#99aebb` (slate/steel blue-grey) accent for active candidate highlight / focus borders; `>= 14px` desktop, `>= 12px` mobile |

---

## 2. Must-Have v1 Features

1. **Pinyin Input**:
   - Full Pinyin (`quanpin`), Jianpin (`zg` → `中国`), and configurable Fuzzy Pinyin (see the table below).
   - Double Pinyin (`shuangpin`): Microsoft, Xiaohe and Natural Code layouts, selected with `EngineConfig::pinyin_scheme` / `Engine::set_pinyin_scheme` (default Quanpin). See “Double Pinyin” in §2.
   - Typo correction when no full-sentence decode is found (see §8.6).
2. **Bilingual & English**:
   - `Shift` quick-toggle between ZH and EN modes.
   - Seamless inline English detection & completion inside ZH mode (e.g., `vscode`, `wifi`, `iPhone`), plus `Enter` to commit raw ASCII.
   - Chinese/English punctuation pairing (`，。！？` vs `,.!?`) with auto-context (e.g., decimal numbers `3.14` stay `.`).
3. **Local User-Habit Learning**:
   - On-device user dictionary & recency/frequency adaptation, never leaving the device. **Implemented** as an in-memory store persisted as an AEAD-encrypted file `user_learning.kbl` (formerly the plain-text `user.db` / `user_history.db`); it is not SQLite and not a memory-mapped log (see §7).
4. **Rich Input Utilities**:
   - Emoji / symbol / kaomoji catalog with `search` (built-in catalog plus optional CLDR keywords).
   - Explicit snippets / custom phrases with typed triggers (scrub-gated, encrypted at rest). Clipboard content is never recorded — there is no clipboard history.
   - Local daily aggregate counters (commits/rank/corrections buckets; no words, readings, app names, or sub-day timestamps; sensitive fields record nothing).

### Fuzzy Pinyin rules (`FuzzyConfig`)

All rules are off by default. Each one lets a syllable match its partner, with a penalty of 0.35 per variant during full-syllable lookup (0.25 for Jianpin initials).

| Flag | Rule | Kind |
|---|---|---|
| `zh_z` | zh ↔ z | initial |
| `ch_c` | ch ↔ c | initial |
| `sh_s` | sh ↔ s | initial |
| `n_l` | n ↔ l | initial |
| `f_h` | f ↔ h | initial |
| `r_l` | r ↔ l | initial |
| `in_ing` | in ↔ ing | final |
| `en_eng` | en ↔ eng | final |
| `an_ang` | an ↔ ang | final |
| `ian_iang` | ian ↔ iang | final |
| `uan_uang` | uan ↔ uang | final |

Variants must be valid syllables. The simulator's `:fuzzy all` turns all eleven rules on.

---

### Double Pinyin (`shuangpin`)

`PinyinScheme` (`Quanpin` default, `Microsoft`, `Xiaohe`, `NaturalCode`) is set in `EngineConfig::pinyin_scheme` or at runtime with `Engine::set_pinyin_scheme` (switching cancels the current composition). Each syllable is two keys; all three layouts put consonants on their own letter and `zh`/`ch`/`sh` on `v`/`i`/`u`.

- **Xiaohe / Natural Code**: zero-initial syllables are the first letter + final key as in the official layouts: `a`/`e`/`o` doubled (`aa`), two-letter ones typed as themselves (`ai`, `an`, `ao`, `ei`, `en`, `er`, `ou`), three-letter ones as first letter + final key (`ang` = `ah`, `eng` = `eg`). The layout-key spellings (`ad`/`al` for `ai`, `oz`/`ob` for `ou`, …) are still accepted when decoding.
- **Microsoft**: zero-initial syllables always start with `o` (`a` = `oa`, `ai` = `ol`); `;` is the `ing` key and is only a syllable key right after an initial (otherwise it is punctuation); `ue`/`ve` are on `t` (`v` also accepted), `ü` on `y`. Rime-style first-letter zero-initial spellings (`aa`, `al`, `ee`) are accepted as alternates. All three key maps were verified against Rime's official double-pinyin schemas; alternates such as Xiaohe `jv` for `ju` are decoded too.
- `y`/`w` are ordinary initials (`you` = `y`+`ou` key, `wei` = `w`+`ei` key, `yuan` = `y`+`uan` key).
- Behaviour: the key buffer (`raw_input`) only ever holds valid pairs plus at most one pending initial. A key that cannot continue the syllable is swallowed (consumed, no change). Preedit shows decoded syllables (`zhong'guo`), then the pending initial (`sh`) or a lone zero-initial key as itself (`a`/`e`/`o`, so the decoder never sees an empty pinyin string; `nio` shows and decodes as `ni'o`). `'` is ignored while composing. Backspace removes one key. Inline English completion is off, and the Enter / ASCII fallback commits the typed keys.
- Ambiguous pairs resolve to the common spelling: `luo` over `lo`; `lve`/`nve` over `lue`/`nue` (all three layouts). `m`, `n`, `ng`, `hm`, `hng` cannot be typed.
- Not implemented: Sogou, Ziguang, ABC, Pinyin++; custom user layouts.

## 3. Repository Structure (Monorepo)

```text
keyboard-project/
├── Cargo.toml                  # Rust workspace (kb-core, kb-rerank, kb-ffi, kb-jni, kb-sim, dict-compiler)
├── AGENTS.md                   # Project rules for contributors and agents
├── ASSETS_ATTRIBUTION.md       # Licenses and sources for all external data
├── crates/
│   ├── kb-core/                # Platform-agnostic engine: Pinyin segmentation, dictionary, decoder, user learning, EN completion, emoji, snippets, scrub, stats, punctuation
│   ├── kb-rerank/              # Optional reranker: heuristic by default; ONNX behind the `onnx` feature
│   ├── kb-ffi/                 # C-ABI library (.dll / .so / .dylib) for desktop hosts; header in include/kb_ime.h
│   ├── kb-jni/                 # Android JNI bridge (.so for arm64-v8a)
│   └── kb-sim/                 # Line-mode CLI simulator, raw keystroke mode, latency benchmark, and TSV eval (no TUI yet)
├── tools/
│   ├── dict-compiler/          # Compiles TSV lexicons and bigrams into the binary KBDT dictionary
│   └── import_datasets.py      # Merges downloaded lexicons, extracts bigrams, writes the eval set (stdlib only)
├── data/
│   ├── raw/                    # Checked-in starter lexicons; external downloads go to raw/external/ (gitignored)
│   ├── eval/                   # Generated eval sets (gitignored)
│   └── kb_dict.bin             # Built dictionary (gitignored; produced by scripts/build-dict.sh)
├── scripts/
│   └── build-dict.sh           # Downloads datasets and builds the dictionary (needs network)
├── platforms/
│   ├── windows/                # Thin TSF COM DLL + Named-Pipe IPC + Win32/Direct2D candidate UI & daemon
│   ├── android/                # Kotlin InputMethodService + custom View keyboard, candidate bar, and utility drawer
│   ├── linux/                  # Fcitx5 addon (no IBus host in tree)
│   └── macos/                  # Swift IMKInputController + AppKit candidate panel
└── docs/
    ├── ARCHITECTURE.md         # This document
    ├── API.md                  # Public Rust / C ABI / JNI / reranker interfaces
    └── DEVELOPMENT.md          # Setup, build, run, test
```

---

## 4. Platform Architectures

### 4.1 Windows x64 (Priority #1 Desktop)
- **Thin In-Process TSF COM DLL** (`ITfTextInputProcessor`, `ITfKeyEventSink`, `ITfCompositionSink`):
  - Runs inside target applications, intercepts keystrokes, updates the inline composition string (`ITfComposition`), and queries caret screen coordinates.
  - Communicates over a local **Named Pipe** (`\\.\pipe\kb-ime-<sid>-<session id>`) with a per-user session daemon.
- **User-Session Daemon (`kb-daemon.exe`)**:
  - Hosts `kb-core` (+ optional `kb-rerank`), loads the dictionary, holds the user-learning state (saved to a local file, see §7). (Clipboard content is never recorded; host clipboard capture has been removed — paste-current/clear actions and explicit snippets only.)
  - Renders the candidate window, status bar, and emoji/snippet popup using **native Win32 + Direct2D/DirectWrite** for sub-frame latency and crisp DPI scaling.

### 4.2 Android `arm64-v8a` (Priority #1 Mobile)
- Kotlin `InputMethodService` loading `libkb_jni.so`.
- Custom low-latency Canvas QWERTY keyboard view with flick-up digit/symbol hints, candidate strip, and emoji/kaomoji/snippet drawers (not Jetpack Compose).
- Respects `EditorInfo.TYPE_TEXT_VARIATION_PASSWORD` (sensitive fields clear composition/context and disable learning, snippet surfacing, and stats).

### 4.3 Linux x64 & macOS ARM64
- **Linux**: Fcitx5 C++ addon calling `kb-ffi` (Fcitx5 handles Wayland/X11 candidate positioning natively). Source is in `platforms/linux`. An IBus host is planned but not implemented.
- **macOS**: Swift `IMKInputController` + AppKit candidate panel calling `kb-ffi`. Source is in `platforms/macos`.

---

## 5. Phased Roadmap

1. **Milestone 1 — Rust Core + Simulator (`kb-core`, `dict-compiler`, `kb-sim`)** — *implemented; covered by `cargo test --workspace`.*
   - Pinyin syllable parser (full + Jianpin + fuzzy + typo), compiled trie dictionary, beam decoder, inline EN completion, local user learning, emoji/snippet/scrub/stats/punctuation utilities, and a line-mode simulator with a latency benchmark and TSV evaluation.
2. **Milestone 2 — Windows TSF Prototype (`platforms/windows`)** — *source present; not verified on Windows in this tree.*
   - Named-pipe daemon + thin TSF COM DLL + Direct2D candidate popup, cross-compiled & verified.
3. **Milestone 3 — Android IME (`platforms/android`)** — *source and JVM unit tests present; not verified on a device in this tree.*
   - `kb-jni` + Android `InputMethodService` APK (`arm64-v8a`) with candidate bar and emoji/kaomoji (clipboard content is never recorded; paste-current/clear plus explicit snippets only).
4. **Milestone 4 — Optional Neural Reranker (`kb-rerank`) + Linux/macOS** — *heuristic reranker is wired to the C ABI and JNI (default off); the ONNX feature exists but is not wired into any host. Linux and macOS source present, not verified.*
   - Feature-flagged on-device ONNX sentence reranker + Fcitx5 and InputMethodKit hosts.
5. **Planned — IBus host (`platforms/linux`)** — *not started.* Still planned (owner decision, 5 Dec 2026); Fcitx5 remains the only Linux host until then.

Out of scope: **iOS** (owner decision, 5 Dec 2026). Double Pinyin, a v1 must-have, is implemented in the engine (see §2 and §7).

---

## 6. Engine data flow (as implemented)

1. Host translates a platform key into `KeyEvent` / `KbKeyEvent` and calls `Engine::process_key` (directly, via `kb-ffi`, or via `kb-jni`).
2. In ZH mode, ASCII letters accumulate as `raw_input`. `pinyin` segments the string into syllables (full Pinyin, optional Jianpin, typo-correction variants, configurable fuzzy pairs). In Double Pinyin mode (`EngineConfig::pinyin_scheme` ≠ `Quanpin`) `raw_input` holds the typed *keys*; `shuangpin::decode_keys` turns each key pair into a full syllable, and the `'`-joined result goes through the same segmentation/decoder (dictionary, fuzzy, learning, paging). See “Double Pinyin” in §2.
3. `decoder` runs a beam-Viterbi search over the compiled `KBDT` v1 dictionary (unigrams + bigrams), user-history boosts, and optional inline English completions, then (if installed) a `Reranker`. The raw-ASCII fallback is appended after reranking.
4. The host shows `EngineOutput` (preedit, current page of candidates, optional commit text). Space commits the highlight; Enter commits raw ASCII; Shift tap toggles ZH/EN.
5. Committed words can be recorded in `UserHistory` and later written, encrypted, to `user_db_path` (never leaves the device). Explicit snippets are scrub-gated and optionally persisted encrypted; daily aggregate counters are local-only and text-free; emoji search is an in-memory utility; emoji can also be suggested from a built-in catalog, optionally extended by `data/raw/emoji_cldr.tsv` if that relative path is visible from the process working directory.

The compiled dictionary is **not** built into the engine. Hosts must pass `dict_path` (or Android `assets/dict.bin`). See [`DEVELOPMENT.md`](DEVELOPMENT.md) for how to compile one, and [`API.md`](API.md) for the interfaces.

---

## 7. Implementation status and known gaps (0.1.0)

This section describes the tree as of version `0.1.0` on `dev`. It does not change the design decisions above; where design and code disagree, the mismatch is listed and left for the owner to decide.

| Component | In tree? | Notes |
|---|---|---|
| `kb-core` | yes | Pinyin segmentation (including ambiguous n/g/r splits and typo correction), Jianpin, fuzzy Pinyin, beam-Viterbi decoder, inline English, punctuation, user learning (scrub-gated), emoji/kaomoji, explicit snippets, scrub, local daily aggregate stats. Unit/integration tests pass (`cargo test --workspace`). |
| `kb-sim` | yes | Line mode, raw TTY mode, `--bench`, `--eval`. |
| `dict-compiler` + `scripts/build-dict.sh` | yes | Starter TSVs are in git; full lexicon build downloads attributed datasets (not run in the docs pass). |
| `kb-ffi` / `kb-jni` | yes | C ABI and JNI bridges, with tests. |
| `kb-rerank` | yes | Heuristic reranker always; ONNX behind the `onnx` feature. Constructed by `kb-ffi` / `kb-jni` (heuristic only) when `KbEngineConfig.enable_rerank` / JNI `enableRerank` is set (default off); not by `kb-sim`. |
| Windows TSF + daemon | source yes | Not built in the docs pass (no Windows toolchain). |
| Linux Fcitx5 addon | source yes | Not built in the docs pass (no cmake / Fcitx5 headers). |
| macOS IMK app | source yes | Not built in the docs pass (not Darwin). |
| Android IME | source yes | Not built in the docs pass (no JDK / Android SDK). |
| IBus host | **planned** | Still planned (owner decision, 5 Dec 2026); not built. No `platforms/linux` IBus code yet. |
| Double Pinyin | **yes (engine)** | `kb-core::shuangpin`: Microsoft, Xiaohe, Natural Code. Selectable in the engine config, JNI (`nativeSetPinyinScheme`) and `kb-sim` (`:scheme`). No C ABI field yet, so the Linux/Windows/macOS hosts cannot select it (see CHANGELOG / open questions). |
| iOS | **out of scope** | Owner decision, 5 Dec 2026. Targets are only Linux x64, Windows x64, macOS ARM64, and Android arm64-v8a. |

**Dictionary wiring (important):** without a compiled dictionary the engine only offers raw ASCII. As of this tree:

- Linux Fcitx5 constructs `KbImeAdapter("", resolveUserDbPath(), 9)` — empty dict path, user file at `$XDG_DATA_HOME/kb-ime/user_learning.kbl` (or `~/.local/share/kb-ime/user_learning.kbl`).
- macOS `KbImeInputController` constructs `KbEngineBridge()` with the default `dictPath: nil`. User file: `~/Library/Application Support/KbIme/user_learning.kbl`.
- Windows `kb-daemon` calls `kb_engine_new(&kb_engine_default_config())` — no dict path and no user-db path (learning cannot be persisted).
- Android copies `assets/dict.bin` into the app files dir when present, and uses `filesDir/user_learning.kbl`. **`assets/dict.bin` and `libkb_jni.so` are not in the repo**; both must be placed by the packager (`app/src/main/assets/dict.bin` and `app/src/main/jniLibs/arm64-v8a/libkb_jni.so`). Gradle does not build the Rust library.

**Other code-vs-design notes:**

- User history is a UTF-8 TSV file (`U\t...` / `B\t...` lines), not SQLite, despite several hosts using a `.db` filename.
- `FuzzyConfig` in Rust includes `ian_iang` and `uan_uang`. The C ABI `KbFuzzyConfig` and JNI `nativeSetFuzzy` carry them too (appended last). `kb-sim` `:fuzzy` can toggle every flag individually, plus `all`/`none`.
- The Android keyboard implements flick-up on letter keys for digit/symbol labels, as designed.

Build and test commands: [`DEVELOPMENT.md`](DEVELOPMENT.md). Public APIs: [`API.md`](API.md).

---

## 8. Ranking Pipeline

The engine calls `decode_candidates` (in `crates/kb-core/src/decoder.rs`) on each keystroke that changes the composition. The steps below are in the order the code runs them. Constants are the values in the code at this commit.

### 8.1 Segmentation variants
- The primary segmentation (`segment_pinyin`) is variant 0. Contiguous spans (no apostrophe) are split into the primary plus up to three alternatives (`segment_pinyin_variants(raw, jianpin, 4)`). An alternative moves a trailing `n`, `g`, or `r` from one syllable to the start of the next, and is kept only if both new syllables are valid.
- Variant 0 is the only one that produces prefix and partial-sentence candidates (6.5 and 6.4).

### 8.2 Span lookup
- Every span of 1 to 4 syllables is looked up (`i..i+4`).
- **Full-syllable spans:** each syllable expands through the fuzzy rules (§2 table). Key combinations are capped at 16. For each key, the engine takes user-learned words first, then up to 10 exact dictionary entries. Each span keeps its top 8 items.
- **Jianpin spans** (when a span contains Jianpin initials): initials expand through the fuzzy initial rules, with keys capped at 8. Each key takes up to 12 dictionary entries whose syllable count matches the span. Entries score with an extra fixed −0.8 on top of the initial-fuzzy penalty.
- An entry's score is its dictionary frequency, plus a user unigram boost if the user has picked that word before, minus any fuzzy penalty.

### 8.3 Beam search
- Dynamic programming over syllable positions. Each position keeps at most **8** states (**6** in the typo pass), deduplicated by text.
- Each transition adds: the span item's score; a **word-length bonus of 12 per extra syllable** (rewarding multi-syllable words over single characters); and the **bigram score** between the previous word and the next (`dict.bigram_score`, plus `user.bigram_boost`). The previous word comes from the host's committed context (`extract_last_word`).
- Reading strings are carried along so every candidate reports its pinyin.

### 8.4 Full-sentence and partial-sentence candidates
- Each variant whose beam reaches the end of the input emits its states with a **+5.0 full-sentence bonus**.
- Variant 0 also emits **partial sentences**: the top 3 states at the longest non-empty position below the full length. Each missing syllable costs **0.25**.

### 8.5 Prefix-span candidates
- Variant 0 only. For each prefix length from `n-1` down to 1, the top 5 single-span words are emitted with a penalty of **0.5 per missing syllable**. This keeps useful words available when the full sentence is not yet complete.

### 8.6 Typo correction (fallback)
- Runs only if no variant reached the end of the input, and the raw input is at least 3 bytes long.
- `generate_typo_corrections(raw, 4)` produces at most 4 corrected strings:
  - adjacent transposition, penalty **2.2**;
  - missing `g` in `in`/`en`/`an` (→ `ing`/`eng`/`ang`), penalty **1.8**;
  - one-edit QWERTY neighbour substitution, penalty **2.8** (only when the input contains Jianpin syllables).
- Each corrected string is decoded with a beam of 6. Its top 2 states are emitted with score `state + 4.0 − penalty` and the annotation `typo`.

### 8.7 Direct Jianpin matches
- If Jianpin is enabled and the raw input is all letters, the top 6 dictionary Jianpin matches are added with score `freq + user boost + 1.0`.

### 8.8 Inline English
- Runs when inline English is enabled and the raw input is ASCII letters, digits, `_`, or `-`.
- The top 6 English prefix matches are added (`EnglishInline` source, annotation `EN`), with score `freq + bonus − 0.1 × rank`. The bonus is **+8.0** if the input contains an uppercase letter or a digit, or if no Chinese candidates exist; otherwise it is **−1.5**.

### 8.9 Sort, rerank, and raw fallback
1. Sort all candidates by score (descending).
2. Call the optional reranker (`Reranker::rerank`) with the previous context and preedit. Its output is re-sorted (see §10).
3. Append the raw ASCII input as the last candidate, score **−100**, annotation `ASCII`, unless it is already present.
4. Truncate to `max_candidates` (default **50**). Pages are `page_size` (default **5**) candidates each.

### 8.10 Emoji suggestion (engine, after decode)
- If the top candidate is exactly an emoji keyword of 1 to 4 characters, an emoji candidate (score 0) is inserted at position `min(len, 3)`, meaning index 3 or earlier when there are fewer candidates. It is not inserted if the same glyph is already present.

---

## 9. Local User-Habit Learning

- **Source of signal:** a candidate the user selects (not raw ASCII commits). Recording is skipped when learning is disabled or the field is marked sensitive.
- **Data kept (`UserHistory` in `crates/kb-core/src/learning.rs`):**
  - unigram: (lowercased reading, word) → (count, sequence number of last use);
  - bigram: (previous word, word) → count.
- **Boosts used by the decoder:**
  - unigram: `3.0 + 1.5·ln(1 + count) + 2.0·recency`, where `recency = 1 / (1 + 0.05·(seq − last_seq))`;
  - bigram: `1.2·ln(1 + count)`.
- **Plaintext model:** tab-separated lines `U<TAB>reading<TAB>word<TAB>count<TAB>seq` and `B<TAB>prev<TAB>word<TAB>count`. Unparseable lines are skipped on load. It is **not SQLite and not a memory-mapped log**.
- **Storage (`kb-core::secure_store`):** the file is named `user_learning.kbl` (the old `.db` name was misleading: it was a TSV, not a database). Layout: `"KBLN"`, version byte (1), algorithm byte (1 = XChaCha20-Poly1305), 24-byte random nonce, ciphertext, 16-byte tag. The 6-byte header is authenticated as associated data; a new random nonce is used on every write. Writes are atomic (0600 temp file in the same directory, fsync, rename, directory fsync); the file is 0600 on Unix.
- **When it is saved:** only when the host calls `save_user_history` (the FFI call `kb_engine_save_user_data`, or the JNI equivalent). The simulator does not set a learning path, so its learning lasts only for the session.
- **Keys (`KeyProvider`):** a random 256-bit key, resolved deterministically so a flapping key source can never destroy data.
  - **Windows / macOS:** the OS credential store (Credential Manager / Keychain, service `kb-ime`) is used by default (Cargo `keyring` crate, target-specific dependency; no system libraries needed). **Linux / Android:** a per-user key file `user_learning.key` next to the data file (0600 on Unix, published atomically via temp file + hard link, so a concurrent process never sees a partial key). Linux deliberately has no Secret Service/D-Bus dependency: a Fcitx5 addon must never block on a keyring unlock prompt. On Windows the key file (fallback only) inherits the ACL of the user-profile directory. On Android the file lives in app-private `filesDir`; Android Keystore wrapping is a possible later improvement (no JNI path exists today).
  - **Lookup order (keyring platforms):** keyring has the key → use it (a different key-file key is still tried for decryption; an identical one is deleted). Keyring empty and a key file exists → copy the key into the keyring, and delete the key file **only after** a verified write + read-back. Keyring unavailable/locked/erroring → use the key file if it exists, otherwise, if an encrypted file exists, **no key is minted and no file is touched**: learning runs in memory only for that session (`UserHistory::persistence_disabled`) with a non-sensitive warning. If *no* key and *no* encrypted file exist anywhere, the first key is minted into the 0600 key file (`KeyProvider::create_key_degraded`, used by `key_for_write`) so persistence works, and it migrates into the keyring later as above. An invalid keyring entry or an unreadable key file never triggers a mint.
  - **Minting:** a new key is created only when no key exists in any source **and** no encrypted learning file exists.
  - **Threat model:** the key file (next to the data file, 0600) protects against the data file leaking *alone* (backups, sync, copying, casual disclosure). It does **not** protect against same-user malware or anything that can read both files. The OS keyring raises that bar on Windows/macOS only to the extent the OS isolates it from other processes of the same user.
- **Migration:** if `user.db` / `user_history.db` (plain text) exists and `user_learning.kbl` does not, it is loaded, written encrypted, then overwritten with zeros, synced and deleted (best effort; journaling or flash wear-levelling may keep old blocks). A configured path ending in `.db` is treated as the legacy location and the new file is created next to it, so hosts that still pass `user.db` keep working (the frozen C ABI/`nativeCreate` signatures are unchanged).
- **Recovery:** a file that fails authentication with **every** available key (tampering, truncation, or the key is truly gone) never crashes the engine: the file is renamed to `<name>.bak`, a non-sensitive warning (no paths, keys or contents) is written to stderr, and learning starts empty. The `.bak` is still ciphertext. A merely *unavailable* key (locked keyring, unreadable key file) never triggers this: the file stays in place and saving is skipped for the session. An unreadable (I/O error) file is still returned as an error from `Engine::new`.

---

## 10. Optional Reranker (`kb-rerank`)

`kb-core` defines a `Reranker` trait with one method, `rerank(context, preedit, candidates)`. The engine calls it once per decode (§8.9) if one has been set with `Engine::set_reranker`. `kb-rerank` provides `NeuralReranker`.

### 10.1 Heuristic scorer (default build)
Applied to every candidate except `RawAscii` and `Emoji`, using a weight `α` (the `alpha` field):

| Condition | Bonus |
|---|---|
| Multi-syllable reading (≥ 2) and the candidate has exactly one character per syllable | `+1.2·α` |
| Non-empty context and the candidate comes from user history | `+0.8·α` |
| English inline candidate whose reading contains an uppercase letter or a digit | `+1.5·α` |

The result is re-sorted. `RerankConfig::new()` sets `α = 1.0`. **`RerankConfig::default()` (derived) sets `α = 0.0`**, which disables the heuristic. This difference is a known gap (§12).

### 10.2 ONNX scorer (`--features onnx`)
- Loaded only if `model_path` is an existing file and a `tokenizer.json` is found (given explicitly, or next to the model). Loading failures fall back silently to the heuristic.
- Runs on the **top 5** candidates, only when the input has ≥ 2 syllables and the candidate source is `Dictionary` or `UserHistory`.
- Input is `[CLS]` + up to the last 12 context characters + the candidate's characters + `[SEP]`. The score adds `α × mean per-character log-probability` of the candidate's characters, read from the output logits at those positions. The ONNX model is `Xenova/bert-base-chinese` (int8), fetched by `build-dict.sh --with-onnx`.
- **Note:** the candidate characters are fed to the model unmasked, so the scoring reads how confident the model is in tokens it has already seen. Whether this measures fluency well is open; see §12.
- The ONNX runtime is pulled in by the `ort` crate (`download-binaries`) at build time.

### 10.3 Wiring status
`kb-ffi` and `kb-jni` construct the heuristic `NeuralReranker` (via `kb_rerank::new_engine`) when `enable_rerank` / `enableRerank` is set; the default is off, and they build `kb-rerank` without the `onnx` feature. `kb-sim` runs without a reranker. Frontends toggle it through per-platform config: Linux `settings.conf`, Windows registry `HKCU\Software\KbIme\EnableRerank`, macOS `UserDefaults` `enableRerank`, Android SharedPreferences `enable_rerank`.

---

## 11. Data Pipeline and Evaluation

### 11.1 Dictionary build
1. `scripts/build-dict.sh` downloads external datasets into `data/raw/external/` (gitignored). Each download is skipped if the file already exists. Sources are listed in `ASSETS_ATTRIBUTION.md`: pinyin-pro complete lexicon (MIT), English frequency list (MIT), ChineseHP aishell-1 test and train (Apache-2.0), THUOCL domain lexicons (MIT), Duyu/Pinyin-Hanzi slice (Apache-2.0), CSL abstracts (Apache-2.0), and Unicode CLDR annotations (Unicode-3.0).
2. `tools/import_datasets.py` (stdlib Python) merges the lexicons into `zh_merged.tsv` and `en_merged.tsv` and extracts bigrams from the sentence corpora into `zh_bigrams_merged.tsv`. Bigram scores are `min(4.8, 0.8 + log10(count))`, merged with curated bigrams.
3. `dict-compiler` writes `data/kb_dict.bin`, a `KBDT` version-1 file containing the ZH entries, a byte trie keyed by space-separated pinyin, Jianpin index, bigrams, and English words.
4. At runtime `Dictionary::from_bytes` reads the whole file into memory. It is not memory-mapped.

Checked-in starter data (`data/raw/zh_starter.tsv`, `zh_bigrams.tsv`, `en_starter.tsv`) is all-rights-reserved project data and is enough to compile a small dictionary without network access.

### 11.2 Emoji catalog
The emoji catalog is built in. If `data/raw/emoji_cldr.tsv` exists when the engine starts, its CLDR keywords are added. The path is relative to the working directory (`data/raw/` or `../data/raw/`), so behaviour depends on where the host runs. See §12.

### 11.3 Evaluation
- **`cargo test` (default):** `crates/kb-sim/tests/fixtures/eval_small.tsv` is a hand-written fixture with 21 cases (12 `clean_*`, 9 `fuzzy_*`) that uses only starter-lexicon words. `sim_tests.rs` asserts minimum accuracy on it: clean top-1 ≥ 80%, clean top-5 ≥ 90%, fuzzy top-5 ≥ 70%. The starter dictionary is loaded in-process for these tests.
- **Not run by `cargo test`:** the ChineseHP-derived long-sentence set. `import_datasets.py` writes it to `data/eval/chinesehp_eval.tsv` (gitignored) from the aishell-1 test split, with a deterministic seed. The generator stops after 300 rows, so the file has 300 or 301 cases. `ASSETS_ATTRIBUTION.md` says 301. It is run manually: `kb-sim --dict data/kb_dict.bin --eval data/eval/chinesehp_eval.tsv`.
- The eval file format is `kind<TAB>pinyin<TAB>expected`. Kinds starting with `fuzzy` run with all fuzzy rules on.

---

## 12. Known Gaps (as of this commit)

- **Learning file** is encrypted at rest (§7) but still rewritten in full on save. The key file (Linux/Android) does not defend against same-user file access, and the Windows/macOS keyring backend compiles (checked with `cargo check`) but has not been run against a real Credential Manager/Keychain.
- **Reranker** is wired into `kb-ffi` and `kb-jni` (heuristic only, default off); not into `kb-sim`; the ONNX scorer is not reachable from any host.
- **`RerankConfig::default()` has `α = 0.0`**, while `RerankConfig::new()` has `α = 1.0`.
- **ONNX scoring reads unmasked logits** (§10.2). This may not measure candidate fluency. Needs review before it is relied on.
- **Emoji CLDR file is loaded from a relative path** at engine start, so its effect depends on the working directory.
- **Double Pinyin (`shuangpin`)** is implemented in `kb-core` for Microsoft, Xiaohe and Natural Code only (Sogou, Ziguang, ABC, Pinyin++ are not). The frozen C ABI has no way to select a scheme, so C hosts stay on Quanpin. Key maps were checked against Rime's double-pinyin schemas (not against vendor software).
- **Platform front-ends** (Windows, Linux, macOS, Android) are source only in this tree; none has been device-tested here.
- **iOS** is out of scope (owner decision, 5 Dec 2026; `AGENTS.md`, rule 4).
- **IBus** host is still planned and not built; Linux has the Fcitx5 addon only.
- **Sensitive-field flag is shared by design.** The engine (and the Windows daemon) keeps one sensitive flag, not one per app. Per-app tracking was considered and rejected (5 Dec 2026): it would change the daemon/app protocol. Accepted trade-off: another app focusing a normal field can briefly clear the flag; the Windows TSF DLL re-sends the flag on every key in a sensitive field to limit this.
