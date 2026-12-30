# macOS InputMethodKit Host (`platforms/macos`)

Swift `IMKInputController` + AppKit candidate panel for **Apple Silicon (ARM64) macOS 13+**, calling `libkb_ffi.dylib` via [`crates/kb-ffi/include/kb_ime.h`](../../crates/kb-ffi/include/kb_ime.h).

## Design & Policy Compliance

- **Architecture**: `arm64` / `aarch64-apple-darwin` only (no Intel `x86_64` slice).
- **UI Branding**: `#99aebb` accent border & active candidate highlight, `>= 14pt` desktop fonts, no instructional clutter.
- **Privacy**: 100% on-device; clipboard content is never recorded (no clipboard capture in this host); checks `IsSecureEventInputEnabled()` to disable learning in password fields.

## Build & Install (on Apple Silicon macOS)

```bash
chmod +x platforms/macos/build.sh
./platforms/macos/build.sh

# Install for current user
cp -R platforms/macos/build/KBIME.app ~/Library/Input\ Methods/
```

Then enable **KB IME** in **System Settings → Keyboard → Input Sources → Edit → +**.

## Dictionary and user data

`KbImeInputController` constructs `KbEngineBridge()` with the default `dictPath: nil`, so the shipped app currently starts with an **empty dictionary** (raw ASCII only) until a path is passed in. User history, when enabled, is written to `~/Library/Application Support/KbIme/user_learning.kbl` (encrypted; an older plain-text `user.db` is migrated automatically; see [`docs/API.md`](../../docs/API.md)). Not built or run on this Linux machine..

`swift test --package-path platforms/macos` needs a built `libkb_ffi` on Apple Silicon. This build was not run in the documentation pass.

## Optional reranker

`KbEngineBridge(enableRerank:)` defaults to the `UserDefaults` boolean `enableRerank` (default **off**), e.g. `defaults write <bundle-id> enableRerank -bool true`, then restart the input method. It enables the on-device heuristic reranker in `kb-ffi`. There is no settings UI. Not built or run in this pass (macOS).
