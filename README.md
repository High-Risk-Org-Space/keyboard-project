# Keyboard Project

A fully on-device bilingual (English / Simplified Chinese Pinyin) input method in the spirit of Sogou / Baidu IME. One shared Rust engine drives a **desktop** IME (physical keyboard) and a **mobile** soft keyboard.

> Read [`AGENTS.md`](AGENTS.md) first: privacy rules, target list, branch policy, and CI policy.

## Targets

Linux x64, Windows x64, macOS ARM64, Android arm64-v8a. Nothing else (no 32-bit, no Intel macOS; iOS is out of scope). An IBus host is planned but not built; Linux uses Fcitx5.

## Status (version 0.1.0, pre-release)

The architecture is decided (see [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md)) and the first implementation of every layer is in the tree. Verified by running on Linux: the Rust workspace builds and its tests pass (`cargo test --workspace`). Native host code for each platform exists, but it has **not** been verified in the docs pass that produced this README (the toolchains were unavailable); see [`docs/DEVELOPMENT.md`](docs/DEVELOPMENT.md).

| Layer | Location | State |
|---|---|---|
| Engine (Pinyin segmentation, Jianpin, fuzzy Pinyin, Double Pinyin (Microsoft / Xiaohe / Natural Code; engine, JNI and `kb-sim` only), typo correction, beam-Viterbi decoder, inline English, punctuation, user learning (scrub-gated), emoji/kaomoji, explicit snippets/custom phrases, sensitive-content scrub, local daily aggregate stats; clipboard is never recorded) | `crates/kb-core` | Implemented, unit/integration tested |
| Optional sentence reranker (heuristic; ONNX behind `onnx` feature) | `crates/kb-rerank` | Implemented; heuristic scorer wired to the C ABI and JNI via `enable_rerank` (default off); ONNX feature not wired (see [API docs](docs/API.md#5-kb-rerank)) |
| C ABI (`kb_ime.h`) | `crates/kb-ffi` | Implemented, tested |
| Android JNI bridge | `crates/kb-jni` | Implemented, tested (JSON + key mapping only) |
| CLI simulator / benchmark / eval | `crates/kb-sim` | Implemented |
| Dictionary compiler | `tools/dict-compiler` | Implemented |
| Linux Fcitx5 addon | `platforms/linux` | Source present; not built in the docs pass |
| Windows TSF DLL + daemon | `platforms/windows` | Source present; not built in the docs pass |
| macOS InputMethodKit app | `platforms/macos` | Source present; not built in the docs pass |
| Android IME app | `platforms/android` | Source present; not built in the docs pass |

Known gaps are listed in [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md#7-implementation-status-and-known-gaps). The most important one: **the engine has no built-in dictionary**, and none of the platform hosts currently pass a dictionary path (except Android, which expects `assets/dict.bin`, not committed). Without a compiled dictionary the engine only echoes raw ASCII.

## Quick start (Rust workspace, any supported dev host)

Requirements: a recent stable Rust toolchain (workspace uses edition 2021; verified with cargo 1.100.0). No other dependencies for the default build.

```bash
# Build and test everything (verified: all tests pass)
cargo test --workspace

# Compile the small in-repo starter lexicons into a dictionary
cargo run -p dict-compiler -- \
  --zh data/raw/zh_starter.tsv \
  --bigram data/raw/zh_bigrams.tsv \
  --en data/raw/en_starter.tsv \
  --out /tmp/starter.bin

# Try the engine interactively (type `nihao`, then Enter in line mode)
cargo run -p kb-sim -- --dict /tmp/starter.bin

# Keystroke latency benchmark
cargo run --release -p kb-sim -- --bench --dict /tmp/starter.bin
```

For the full dictionary (downloads open-licensed datasets, see [`ASSETS_ATTRIBUTION.md`](ASSETS_ATTRIBUTION.md)) use `scripts/build-dict.sh`. Details, platform builds, and test commands: [`docs/DEVELOPMENT.md`](docs/DEVELOPMENT.md).

## kb-sim reference

```bash
cargo run -p kb-sim -- [--dict PATH] [--raw] [--bench] [--eval PATH] [--help]
```

| Flag | Behavior |
|---|---|
| `--dict PATH` | Load a compiled `KBDT` dictionary (for example `data/kb_dict.bin`). Without it the engine starts with an **empty dictionary**. |
| (none) | Line mode. Prompt `kb>`. Text you type is sent as key presses. Space commits the highlighted candidate, digits 1–5 pick a candidate on the current page, and Enter commits the raw ASCII. |
| `--raw` | Unbuffered keystroke mode on a TTY (uses `stty raw -echo`). Ctrl+C or Ctrl+D exits. The `:` commands are not available in this mode. |
| `--bench` | Latency benchmark: 8 fixed sequences, 5 warm-up rounds, then 50 measured rounds. Prints avg, p50, p95, p99, and max per keystroke, then runs a few smoke checks. Uses `--dict` if given. |
| `--eval PATH` | Scores a TSV evaluation file and exits. Format: `kind<TAB>pinyin<TAB>expected`. `#` lines and blank lines are skipped. Kinds starting with `fuzzy` run with all fuzzy flags on; all other kinds run with fuzzy off. Reports top-1 and top-5 accuracy for `clean_long` and `fuzzy_long`. |
| `--help`, `-h` | Print the command list. |

**`--eval` without `--dict` scores 0%**, because the engine starts with an empty dictionary and produces no dictionary candidates. Always pass `--dict` when evaluating.

Line-mode commands (type them at the `kb>` prompt):

| Command | Effect |
|---|---|
| `:mode` | Toggle ZH / EN mode. |
| `:scheme <name>` | Typing scheme: `quanpin` (default), `microsoft`, `xiaohe`, `natural` (Double Pinyin). Clears the current composition. |
| `:fuzzy <flag>` | Toggle one fuzzy rule: `zh_z`, `ch_c`, `sh_s`, `n_l`, `f_h`, `r_l`, `in_ing`, `en_eng`, `an_ang`, `ian_iang`, `uan_uang`. `all` enables every rule and `none` disables every rule. |
| `:emoji [query]` | Search the emoji, symbol, and kaomoji catalog. Lists up to 20 hits. |
| `:snippet add <trigger|-> <text>` | Add an explicit snippet/custom phrase (scrub-gated). |
| `:snippet rm <id>` | Remove a snippet. |
| `:snippets` | List explicit snippets. Clipboard content is never recorded. |
| `:stats` | Show local daily aggregate counters as JSON. |
| `:stats-summary` | Show aggregated today/7d/30d/retained counters as JSON. |
| `:scrub <text>` | Classify/redact sensitive content. |
| `:sens` | Toggle sensitive-field mode (clears composition/context; disables learning, snippet surfacing, and stats). |
| `:next` / `:prev` | Page through candidates. |
| `:raw` | Commit the raw ASCII buffer. |
| `:bench` | Run the latency benchmark in the current process. |
| `:help` | Show the command list. |
| `:quit` / `:q` | Exit. |

The simulator does not set `user_db_path`, so anything it learns during a session is kept in memory and is not saved.

Example:

```bash
cargo run -p kb-sim -- --dict data/kb_dict.bin --eval crates/kb-sim/tests/fixtures/eval_small.tsv
```

The checked-in fixture `crates/kb-sim/tests/fixtures/eval_small.tsv` has 21 hand-written cases and is the one `cargo test` uses. The ChineseHP-derived set is generated, not checked in. To run it after `build-dict.sh`:

```bash
cargo run --release -p kb-sim -- --dict data/kb_dict.bin --eval data/eval/chinesehp_eval.tsv
```

## Documentation

- [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md): design decisions, repo layout, platform designs, roadmap, implementation status.
- [`docs/API.md`](docs/API.md): `kb-core` Rust API, C ABI (`kb_ime.h`), JNI bridge, `kb-rerank`.
- [`docs/DEVELOPMENT.md`](docs/DEVELOPMENT.md): setup, build, run, test, data pipeline.
- Platform READMEs: [Linux](platforms/linux/README.md), [Windows](platforms/windows/README.md), [macOS](platforms/macos/README.md), [Android](platforms/android/README.md).
- [`CHANGELOG.md`](CHANGELOG.md), [`ASSETS_ATTRIBUTION.md`](ASSETS_ATTRIBUTION.md).

## Privacy and policy (summary; `AGENTS.md` is authoritative)

- All processing is on-device. No cloud sync and no network calls for typed content. Clipboard content is never recorded; the only stored phrases are explicit, scrub-gated snippets. Daily typing counters are local aggregates only (explicit user approval 2026-12-13): no words, readings, app names, or sub-day timestamps, retained 90 days, encrypted at rest, with no cloud path. Diagnostics go through the incident inbox, not keyboard storage: Android and Windows hosts have a user-initiated report function whose endpoint/route/client key are entered by the user after install (never baked into public builds), scrubbed on-device before sending, with no typed text included. Automatic crash/unexpected-state reporting is also enabled (user decision 2026-12-14): on an uncaught exception the Android host sends a scrubbed bundle containing only the last ~20 tap TYPES (letter/digit/symbol/space/backspace/enter/mode-switch/candidate-select/... — never the exact key, typed text, candidate text, or app names) plus class.method stack frames, via the same manually entered endpoint/route/key; unconfigured means silent no-op, sensitive fields record nothing at all, and sends are deduped/rate-limited locally.
- Network is used only at *development/build time* to fetch datasets (`scripts/build-dict.sh`) and, with the optional `onnx` feature, the ONNX Runtime binaries (`ort` crate `download-binaries`).
- No automated CI on push; any cloud workflow must be `workflow_dispatch` only and run only with explicit consent.
- Work on feature branches off `dev`; `main` is for milestones.
- Every external asset or dataset must be recorded in `ASSETS_ATTRIBUTION.md`.

## Licence

Third-party datasets and dependencies remain under their own licences, recorded in [`ASSETS_ATTRIBUTION.md`](ASSETS_ATTRIBUTION.md); the default dictionary build additionally contains a separable GPL-3.0 dictionary data layer (rime-ice), with the licence text in `licenses/GPL-3.0.txt`.
