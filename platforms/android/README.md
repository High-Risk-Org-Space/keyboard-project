# Android IME (`platforms/android`)

Kotlin `InputMethodService` for **Android `arm64-v8a` only** (`minSdk 26`, `compileSdk`/`targetSdk 34`), talking to `libkb_jni.so` through `com.kbime.jni.KbEngineJni`. Application id: `com.kbime.android`. Display name: **KB IME** / **KB Bilingual IME**.

Typed text stays on device. The manifest declares `INTERNET` for exactly one thing: a user-initiated incident report (Stats tab → Report a problem) to a destination the user enters after install (Report settings: endpoint, route, client key, stored only in app-private preferences). Nothing is baked into the public build, nothing is sent automatically, and the bundle is scrubbed on-device by kb-core before sending.

This README was written from the Gradle files and sources. The Android build was **not** run in the documentation pass (no JDK or Android SDK on the machine).

## What is in the tree

- `KbInputMethodService` — IME entry point, candidate bar (with prev/next paging), QWERTY view, emoji/kaomoji/paste/stats drawer. The Stats tab shows today/last-7/last-30 usefulness metrics (top-1 rate, corrections/100, rank distribution) from the local aggregate counters, exports the per-day JSON via the system share sheet on explicit tap, and hosts the report function + report settings described above.
- Custom Canvas keyboard (`QwertyKeyboardView`) with flick-up digit/symbol hints on letter keys (not Jetpack Compose).
- Password/sensitive-field policy (`PasswordFieldPolicy`) so learning is disabled on password fields (`EditorInfo` variation); a null `EditorInfo` is treated as sensitive (fail closed).
- **Clipboard content is never recorded.** There is no clip-change listener and no clipboard history. The Paste tab only pastes the current clipboard on explicit tap (read then, committed immediately, never cached/logged/previewed, sensitive-flagged clips included), clears the clipboard, and manages snippets the user explicitly saved (add/delete, tap to insert; hidden in sensitive fields). Snippets go through the engine JNI (`nativeSnippetAdd/List/Remove`).
- Unit tests (JVM): `PasswordFieldPolicyTest`, `EngineJsonParserTest`, `KeyboardLayoutTest`, `StatsSummaryTest`, `ReportSettingsTest`, `EnglishAutocorrectTest`, `KbSettingsTest`.

## Prerequisites

- JDK 17 (Gradle `sourceCompatibility` / Kotlin `jvmTarget` 17).
- Android SDK with API 34 and NDK/CMake only if you need them for other reasons — this project does **not** compile Rust from Gradle.
- A recent stable Rust toolchain, to cross-compile `kb-jni` for Android yourself.

## Native library and dictionary (not in git)

Gradle will not produce `libkb_jni.so` or `dict.bin`. Package both with:

```bash
scripts/package-android.sh
```

That installs `app/src/main/jniLibs/arm64-v8a/libkb_jni.so` and
`app/src/main/assets/dict.bin`, and fails loudly if either cannot be
produced. It builds `kb-jni` via cargo-ndk if present, else plain cargo if
the `aarch64-linux-android` target is installed (NDK linker config is the
packager's job), else uses `KB_JNI_SO` if pointed at a prebuilt arm64-v8a
library. The dictionary comes from `data/kb_dict.bin` (build it with
`scripts/build-dict.sh`) or `KB_DICT_BIN`; `KB_ALLOW_STARTER_DICT=1` builds
the small starter lexicon instead, with a loud warning. It never installs
toolchains or downloads datasets.

At runtime the service hashes the packaged `dict.bin` asset on every start
and replaces the `filesDir/dict.bin` copy whenever it differs, so a new
dictionary in an updated APK is never shadowed by a stale copy. If the
dictionary asset or the native engine is missing, the keyboard shows a
visible error banner instead of silently echoing raw ASCII.

Settings: ⚙ in the candidate bar, or system keyboard settings (`SettingsActivity` declared via `android:settingsActivity`). Keyboard height (90–140% of 224dp, default 115%), candidates per page, English autocorrect/auto-capitalize/double-space period, typing scheme (0 Quanpin, 1 Microsoft, 2 Xiaohe, 3 Natural Code), fuzzy-pinyin toggles, local counters, reranker. 📋 in the candidate bar opens the Clipboard tab (paste-current/clear/snippets; clipboard content never recorded). English mode shows a suggestion bar (literal word, autocorrect fix, dictionary completions; tap to commit + space). 🌐 in the bottom row switches keyboard. Taps in key gaps resolve to the nearest key — no dead zones.

User history is stored encrypted at `filesDir/user_learning.kbl`, with its random key in `filesDir/user_learning.key` (app-private storage; Android Keystore is a possible later improvement). An older plain-text `filesDir/user_history.db` is migrated automatically. See [`docs/API.md`](../../docs/API.md). Reranking (the on-device heuristic `kb-rerank` scorer) is off by default; toggle it in settings (`enable_rerank` in `kb_ime_prefs`, passed as `enableRerank` to `nativeCreate`, applies next keyboard start). Snippets and aggregate counters persist encrypted in `filesDir/snippets.dat` / `filesDir/stats.dat`. Untested on a device.

## Build and test

```bash
# From this directory
./gradlew :app:testDebugUnitTest     # JVM unit tests
./gradlew :app:assembleDebug         # APK (run scripts/package-android.sh first)
```

The wrapper pins Gradle **9.3.1**. Android Gradle Plugin **8.13.1**, Kotlin **2.3.0**.

Install the debug APK, then enable **KB Bilingual IME** in the system keyboard settings. Subtypes: 中文 (拼音) and English (US).

## Related docs

- [`docs/DEVELOPMENT.md`](../../docs/DEVELOPMENT.md) — workspace and data pipeline.
- [`docs/API.md`](../../docs/API.md) — JNI method list and JSON output.
- [`docs/ARCHITECTURE.md`](../../docs/ARCHITECTURE.md) — design and implementation status.
