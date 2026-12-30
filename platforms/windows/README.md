# Windows x64 TSF IME (`platforms/windows/`)

> Target architecture: **Windows x64 (`x86_64`) only** per `AGENTS.md`.

## Architecture

1. **`ipc/`** — Length-prefixed binary Named-Pipe framing protocol (`\\.\pipe\kb-ime-<sid>-<session id>`), pure C++17 with unit tests runnable on both Linux and Windows.
2. **`tsf-dll/` (`kb_tsf.dll`)** — Thin in-process TSF COM DLL implementing `ITfTextInputProcessorEx`, `ITfThreadMgrEventSink`, `ITfKeyEventSink`, `ITfCompositionSink`, caret-rect query (`ITfContextView::GetTextExt`), and the Named-Pipe IPC client.
3. **`daemon/` (`kb-daemon.exe`)** — Per-user session daemon hosting `kb-ffi` (`crates/kb-ffi/include/kb_ime.h`), Named-Pipe server, and native Win32 + Direct2D/DirectWrite UI:
   - Candidate popup window (`#99aebb` accent highlight & border, `>= 14px` font)
   - Floating status bar (`中` / `EN`, emoji, snippets, stats)
   - Emoji/kaomoji popup panel and snippets panel (explicitly saved snippets, paste-current, clear clipboard). **Clipboard content is never recorded**: no clipboard format listener, no history. Paste-current synthesizes Ctrl+V without reading the clipboard; snippet/emoji insert copies the chosen text to the clipboard and synthesizes Ctrl+V (there is no daemon-initiated commit path over the IPC). Right-click a snippet row to delete it. The stats panel shows today/last-7/last-30 usefulness metrics (top-1 rate, corrections/100, rank distribution) from the local aggregate counters, with user-initiated export: copy the per-day JSON to the clipboard, or save it as `kb-stats-<timestamp>.json` in Documents (Explorer opens on the file). Nothing is uploaded automatically. The same panel has **Report a problem** (note + optional aggregate stats, scrubbed on-device by kb-core, sent only on explicit Send) and **Report settings**, which opens `%LOCALAPPDATA%\KbIme\diag.env` where the user enters `DIAG_ENDPOINT`, `DIAG_ROUTE` and `CF_INCIDENT_CLIENT_KEY` after install — none of it is baked into the public build

## IPC security model

The pipe carries every keystroke, so it is private to the session user (`ipc/include/kb_pipe_security.hpp`):

- **Name:** `\\.\pipe\kb-ime-<user SID>-<session id>` (session id from `ProcessIdToSessionId`), so each logon session of a user gets its own daemon. There is no shared fallback name: if the SID or session id can't be read, the daemon doesn't start and the TSF client doesn't connect.
- **DACL:** the daemon creates every instance with the protected SDDL `D:P(A;;GA;;;<user SID>)`, so only the current user can open the pipe or add instances. It also sets `PIPE_REJECT_REMOTE_CLIENTS`.
- **Squatting:** the first instance uses `FILE_FLAG_FIRST_PIPE_INSTANCE`. If the name is already held, `kb-daemon` retries (still with `FILE_FLAG_FIRST_PIPE_INSTANCE`) for about 4 seconds, which covers a previous daemon that is still shutting down. If something (another `kb-daemon` or a squatter) still holds it after that, `kb-daemon` exits with code 1 instead of joining that pipe. While running, the daemon always creates the next listening instance before handing off a connected one, and it reuses an instance with `DisconnectNamedPipe` after a failed connect, so the name normally never drops to zero instances. The exception: if creating a replacement instance fails and every connected client then disconnects, the name is briefly unheld; the daemon logs this and keeps retrying.
- **Client check (daemon):** on each connection's thread, after reading the first frame header (Windows only allows impersonation once data has been read) and before parsing or answering anything, the daemon calls `ImpersonateNamedPipeClient`, opens the thread token (`TOKEN_QUERY`, open-as-self), reads its `TokenUser` SID and always calls `RevertToSelf` (RAII guard). It serves the client only if that SID equals its own. This accepts elevated processes of the same user and rejects other users. Any error, including a failed `RevertToSelf`, drops the connection without serving it.
- **Server check (TSF client):** before sending any data, `kb_tsf.dll` gets `GetNamedPipeServerProcessId` and compares that process's token user SID with its own. Any error means it doesn't connect (fail closed).
- **Identification only:** the client opens the pipe with `SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION`. The daemon can read the client's identity but can't act as the host app.

Known limitations: the trust boundary is the user account, so other processes running as the same user are trusted. The pipe has no low-integrity mandatory label, so Low-IL and AppContainer host processes probably can't open it (not verified). These checks have not yet been exercised at runtime on Windows. They are only compile-checked (mingw `-fsyntax-only`), and the string builders are unit-tested.

## Password fields

`kb_tsf.dll` reads the focused context's `GUID_PROP_INPUTSCOPE` (active selection, else start; via an edit session) on focus change and before each key event. Password, PIN and private scopes (`IS_PASSWORD`, `IS_NUMERIC_PASSWORD`, `IS_NUMERIC_PIN`, `IS_ALPHANUMERIC_PIN`, `IS_ALPHANUMERIC_PIN_SET`, `IS_PRIVATE`) mark the field sensitive. The daemon then suppresses composition entirely: key events, candidate selection and commit-raw return unconsumed with no candidates/preedit/commit, so keystrokes never reach the engine and the host app receives them raw. It also calls `kb_engine_set_sensitive` as a second layer (disables learning/stats/snippets/context; clipboard content is never recorded regardless), and hides the candidate window. If the scope can't be read the field is treated as sensitive; only an explicitly unset scope is normal. The classification policy is in `ipc/include/kb_input_scope.hpp` and unit-tested (`test_kb_input_scope`). Not yet exercised at runtime on Windows. The daemon keeps one shared sensitive flag for all apps by design (per-app tracking was rejected on 5 Dec 2026 because it changes the daemon protocol); the DLL re-sends the flag on every key in a sensitive field, so another app can only clear it briefly.

## Building & Testing

### 1. Run IPC Protocol Unit Tests (Linux or Windows)

```bash
cmake -S platforms/windows -B build-win-ipc
cmake --build build-win-ipc
ctest --test-dir build-win-ipc --output-on-failure
```

### 2. Build `kb-ffi` for Windows x64

```bash
# On Windows MSVC:
cargo build --release -p kb-ffi

# Or cross-compiling from Linux (GNU toolchain):
cargo build --release --target x86_64-pc-windows-gnu -p kb-ffi
```

### 3. Build `kb_tsf.dll` and `kb-daemon.exe` (Windows x64)

```powershell
cmake -S platforms/windows -B build-win-x64 -A x64 `
  -DKB_FFI_LIBRARY="$PWD\target\release\kb_ffi.dll.lib"
cmake --build build-win-x64 --config Release
```

### 4. Register & Run (User Session)

```powershell
regsvr32 build-win-x64\tsf-dll\Release\kb_tsf.dll
start build-win-x64\daemon\Release\kb-daemon.exe
```

## Dictionary and user data

`kb-daemon` searches for `kb_dict.bin` at `$env:KB_IME_DICT_PATH` when set and the file exists (test/portable override), then beside the exe, then `%LOCALAPPDATA%\KbIme\kb_dict.bin`, then `%ProgramData%\KbIme\kb_dict.bin`, using the first that exists. `$env:KB_IME_DATA_DIR` likewise overrides the user-data directory (default `%LOCALAPPDATA%\KbIme`). Both default to the production behaviour when unset. If none exists the engine starts with an empty lexicon and only echoes raw ASCII (there is no built-in lexicon). User data lives in `%LOCALAPPDATA%\KbIme\` (created on start): `user_learning.kbl` (encrypted learning, enabled by default), `snippets.dat`, and `stats.dat`. The daemon saves user data every 60 seconds and on exit.

The IPC unit test is pure C++17 and can be built on Linux or Windows; the TSF DLL and daemon are `WIN32`-only. These builds were not run in the documentation pass (cmake was unavailable).

## Optional reranker

`kb-daemon` sets `KbEngineConfig.enable_rerank` from the registry value `HKCU\Software\KbIme\EnableRerank` (`REG_DWORD`, non-zero = on). Missing or unreadable means **off** (the default). It enables the on-device heuristic reranker in `kb-ffi`; there is no settings UI. Read at daemon start, so restart the daemon after changing it. Not built or run in this pass (Windows).

## Simulated-event runtime test (`kb-win-sim`)

`sim/kb_win_sim.cpp` builds `kb-win-sim.exe`, a runtime harness that starts the real `kb-daemon.exe` with a test dictionary and isolated data dir (the env overrides above), then:

1. **IPC phase** — speaks the exact Named-Pipe protocol `kb_tsf.dll` uses (owner-checked pipe, `kb_ipc` framing, per-frame timeouts): pinyin composition/candidates, candidate selection, space/digit commit, backspace/escape/enter, zh punctuation, Ctrl-shortcut passthrough, EN/ZH toggle (IPC and Shift tap), sensitive-field suppression (no candidates/commit for pinyin or PIN digits, recovery afterwards, mid-composition entry), reset/blur, unknown message types, a second concurrent client, malformed frames (bad magic / oversized / truncated) on throwaway connections, and a deterministic 500-event random fuzz after which composition must still work.
2. **Desktop phase** — registers `kb_tsf.dll` via its `DllRegisterServer` entry point (the same one `regsvr32` calls, in-process so the HRESULT is captured), verifies the CLSID `InprocServer32` registry value, creates a real Win32 EDIT control, `SendInput`-types ASCII as a baseline, attempts TSF profile activation for the process (`ITfInputProcessorProfileMgr::ActivateProfile`), types `nihao` + space and reads committed text back with `WM_GETTEXT`. If the session cannot grant foreground input or TSF activation (e.g. zh-CN language not installed on a CI runner), those checks report `SKIP` with the HRESULT and read-back evidence instead of faking a pass. When activation works, Shift-tap EN toggle and raw digits in an `ES_PASSWORD` EDIT are also checked.
3. **Shutdown + privacy scan** — graceful `WM_CLOSE` shutdown (exit code 0), then every file the daemon wrote is scanned: the committed phrase, the sensitive PIN digits, the raw pinyin and a clipboard marker set by the harness must not appear as plaintext, and the clipboard must be untouched.

CI entrypoint: `scripts/ci/windows-sim.ps1` (pwsh, windows-latest; assumes checkout + Rust + `data/kb_dict.bin` already provided by the workflow, like the `build.yml` windows job). It builds kb-ffi, configures/builds CMake, runs ctest, then runs the harness under a hard timeout, writing logs to `artifacts/windows-sim/`. The harness prints `SIM SUMMARY pass=<n> fail=<n> skip=<n>` and exits non-zero on any FAIL.
