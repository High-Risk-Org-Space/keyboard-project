#!/usr/bin/env bash
set -euo pipefail

# ARM64-only macOS InputMethodKit build script (Apple Silicon M-series)
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/../.." && pwd)"

if [[ "$(uname -s)" != "Darwin" ]]; then
    echo "Error: macOS build must run on Darwin (Apple Silicon ARM64)." >&2
    exit 1
fi

if [[ "$(uname -m)" != "arm64" ]]; then
    echo "Error: Only Apple Silicon (arm64) is supported per AGENTS.md." >&2
    exit 1
fi

echo "==> Building Rust kb-ffi (aarch64-apple-darwin)..."
cargo build --release --target aarch64-apple-darwin -p kb-ffi --manifest-path "${REPO_ROOT}/Cargo.toml"

echo "==> Building SwiftPM package (arm64)..."
swift build --package-path "${SCRIPT_DIR}" --arch arm64 -c release

APP_DIR="${SCRIPT_DIR}/build/KBIME.app"
rm -rf "${APP_DIR}"
mkdir -p "${APP_DIR}/Contents/MacOS" "${APP_DIR}/Contents/Frameworks"

cp "${SCRIPT_DIR}/.build/arm64-apple-macosx/release/KBIME" "${APP_DIR}/Contents/MacOS/KBIME"
cp "${SCRIPT_DIR}/Info.plist" "${APP_DIR}/Contents/Info.plist"
cp "${REPO_ROOT}/target/aarch64-apple-darwin/release/libkb_ffi.dylib" "${APP_DIR}/Contents/Frameworks/libkb_ffi.dylib"

install_name_tool -add_rpath "@executable_path/../Frameworks" "${APP_DIR}/Contents/MacOS/KBIME" 2>/dev/null || true

echo "==> Built ${APP_DIR}"
echo "    To install: cp -R \"${APP_DIR}\" ~/Library/Input\\ Methods/"
