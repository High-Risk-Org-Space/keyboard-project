# Linux Fcitx5 Addon (`platforms/linux`)

Fcitx5 C++17 input method addon for **x86_64** Linux, calling `libkb_ffi` via [`crates/kb-ffi/include/kb_ime.h`](../../crates/kb-ffi/include/kb_ime.h).

## Prerequisites

- `x86_64` Linux
- `cmake >= 3.16`, C++17 compiler (`g++` or `clang++`)
- `fcitx5` development headers (`Fcitx5Core`)
- Built `kb-ffi` library (`cargo build --release -p kb-ffi` from repo root)

## Build & Install

```bash
# 1. Build Rust FFI library from repo root
cargo build --release -p kb-ffi

# 2. Configure & build Fcitx5 addon
cmake -B platforms/linux/build -S platforms/linux -DCMAKE_BUILD_TYPE=Release
cmake --build platforms/linux/build

# 3. Run standalone adapter unit tests
ctest --test-dir platforms/linux/build --output-on-failure

# 4. Install addon & config (or pass -DCMAKE_INSTALL_PREFIX=~/.local)
sudo cmake --install platforms/linux/build
```

## Features

- Key event translation (`BackSpace`, `Return`, `Escape`, `Space`, `Tab`, arrows, `PageUp`/`PageDown`, `Delete`, Unicode codepoints)
- Solo-`Shift` tap EN/ZH mode toggle (ignoring `Shift+<key>` chords)
- Inline preedit & horizontal candidate list with click/number selection
- Automatic sensitive/password field detection via `fcitx::CapabilityFlag::Password`: keys pass straight through to the application — no composition, preedit, candidates, or mode toggle — and nothing is learned/recorded (enforced in `KbImeEngine`, since kb-core alone would still compose)
- On-device, encrypted user-learning persistence in `$XDG_DATA_HOME/kb-ime/user_learning.kbl` (key in `user_learning.key` beside it, 0600; no Secret Service so the addon never blocks on an unlock prompt; old `user.db` is migrated). The key file only protects against the data file leaking alone, not against same-user malware
- Explicitly saved snippets (`snippets.dat`) and daily aggregate stats (`stats.dat`) beside the learning file. Snippets surface as core trigger candidates while typing; there is no snippet management UI on Linux yet
- **Clipboard content is never recorded.** This host has no clipboard capture or history; use your desktop's clipboard manager for paste history
- Optional on-device heuristic candidate reranker, **off by default**. Enable with `enable_rerank=true` in `$XDG_CONFIG_HOME/kb-ime/settings.conf` (default `~/.config/kb-ime/settings.conf`; `#` comments, values `1/true/yes/on`), then restart Fcitx5. The adapter test covers the flag and the parser (mock FFI); the real ranking effect is covered by Rust tests.
- Fuzzy-pinyin toggles in the same settings file: `fuzzy_zh_z`, `fuzzy_ch_c`, `fuzzy_sh_s`, `fuzzy_n_l`, `fuzzy_f_h`, `fuzzy_r_l`, `fuzzy_in_ing`, `fuzzy_en_eng`, `fuzzy_an_ang`, `fuzzy_ian_iang`, `fuzzy_uan_uang` (same value syntax; all off by default), then restart Fcitx5

IBus: still planned, not built; this directory only contains the Fcitx5 addon.

## Tests without Fcitx5 headers

The addon itself needs `Fcitx5Core`. The adapter unit test does not: it compiles `kb_ime_adapter.cpp` with a stub and does not link `libkb_ffi`.

```bash
cmake -S platforms/linux -B build-linux -DBUILD_FCITX5_ADDON=OFF
cmake --build build-linux
ctest --test-dir build-linux --output-on-failure
```

## Simulated-event tests (real engine, real dictionary)

`scripts/ci/linux-sim.sh` is the CI entrypoint (ubuntu-latest): it installs
fcitx5 + dev headers + Xvfb, builds kb-ffi and the starter dictionary,
builds the addon, then runs two simulated-event legs — no mock FFI:

1. `tests/kb_ime_sim_test.cpp` — real `KbImeEngine`/`KbImeAdapter`/
   `libkb_ffi`/dictionary driven through real `fcitx::InputContext`
   objects with synthetic key events (pinyin composition, candidate
   selection by space/digit/click/arrow, solo-Shift EN/ZH toggle,
   password-field suppression incl. unchanged user-data files/sizes,
   clipboard-shortcut pass-through, 3000-event random fuzz).
   Run manually: `kb_ime_sim_test <kb_dict.bin> <fresh-user-data-dir>`.
2. `tests/fcitx5_dbus_sim.py` — installs the addon to `/usr`, runs a real
   `fcitx5` daemon under Xvfb + a session bus, and drives it over the
   DBus frontend protocol (`CreateInputContext`, `ProcessKeyEvent`,
   `CommitString`/`UpdateClientSideUI` signals), the same protocol the
   GTK/Qt/XIM frontends funnel into.

Neither leg exercises a real GTK/Qt widget, XIM, Wayland text-input, or
candidate-window rendering; leg 2 is the closest headless approximation
of a real user session. Knobs: `KB_CI_SKIP_APT=1`, `KB_CI_SKIP_DAEMON=1`,
`KB_CI_LOG_DIR=dir`.

## Dictionary and user data

Test/non-standard-install overrides (unset in production; defaults below
are unchanged when unset):

- `KB_IME_DICT_PATH=/path/kb_dict.bin` — use exactly this dictionary; if
  the file is missing the engine starts with an empty lexicon instead of
  falling back to the search below, so tests know which dict is in use.
- `KB_IME_USER_DATA_DIR=/path/dir` — keep `user_learning.kbl`,
  `snippets.dat`, `stats.dat` directly in this directory instead of
  `$XDG_DATA_HOME/kb-ime` (must be absolute), so tests never touch real
  user data.

Otherwise `KbImeEngine` searches for `kb_dict.bin` in this order and uses the first regular file found:

1. `$XDG_DATA_HOME/kb-ime/kb_dict.bin`
2. `~/.local/share/kb-ime/kb_dict.bin`
3. `kb-ime/kb_dict.bin` and `fcitx5/kb-ime/kb_dict.bin` under each `$XDG_DATA_DIRS` entry
4. The same two under `/usr/local/share` and `/usr/share`

Install the compiled dictionary to one of those locations (per-user: `~/.local/share/kb-ime/kb_dict.bin`). If none exists the engine starts with an empty lexicon and only echoes raw ASCII. User data (`user_learning.kbl`, `snippets.dat`, `stats.dat`) lives in `$XDG_DATA_HOME/kb-ime/` (falling back to `~/.local/share/kb-ime/`), created on start. The learning file is encrypted (see [`docs/API.md`](../../docs/API.md)); a legacy plain-text `user.db` in the same directory is migrated and deleted on first start. Candidates are capped at 5 to match kb-core's page size (digit selection 1–5).

Verified locally on Ubuntu 24.04 with fcitx5 5.1.7: addon builds, adapter test passes, `kb_ime_sim_test` 57/57 checks, DBus daemon leg 25/25 checks (`scripts/ci/linux-sim.sh`).
