#!/usr/bin/env bash
# Package the Android IME's native library and dictionary.
#
# Places:
#   platforms/android/app/src/main/jniLibs/<abi>/libkb_jni.so
#   platforms/android/app/src/main/assets/dict.bin
#
# Inputs (environment overrides):
#   KB_JNI_SO    prebuilt libkb_jni.so to copy instead of building
#                (single-ABI default mode only)
#   KB_DICT_BIN  compiled KBDT dictionary to copy (default: data/kb_dict.bin)
#   KB_ALLOW_STARTER_DICT=1
#                if no dictionary exists, build the small starter dictionary
#                from data/raw/*.tsv instead of failing (much weaker IME)
#   KB_ANDROID_ABIS
#                space-separated ABIs to package (default: "arm64-v8a").
#                The emulator instrumentation job sets
#                KB_ANDROID_ABIS="arm64-v8a x86_64" for a test-only
#                x86_64 library; release builds must keep the default
#                (arm64-v8a only, AGENTS.md) and the Gradle side also
#                gates x86_64 behind -PkbTestX86=true.
#
# Fails loudly (non-zero, message on stderr) if either artifact cannot be
# produced. It never installs toolchains or downloads datasets: build the
# full dictionary first with scripts/build-dict.sh, and install the Android
# Rust target + NDK linker setup (or cargo-ndk) to cross-compile kb-jni.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
ANDROID_DIR="$ROOT/platforms/android"
JNI_BASE_DIR="$ANDROID_DIR/app/src/main/jniLibs"
ASSETS_DIR="$ANDROID_DIR/app/src/main/assets"
ABIS="${KB_ANDROID_ABIS:-arm64-v8a}"

die() {
    echo "package-android: ERROR: $*" >&2
    exit 1
}

# ABI -> Rust target triple / `file` architecture pattern.
abi_target() {
    case "$1" in
        arm64-v8a) echo "aarch64-linux-android" ;;
        x86_64)    echo "x86_64-linux-android" ;;
        *) die "unsupported ABI: $1 (supported: arm64-v8a, x86_64)" ;;
    esac
}
abi_file_pattern() {
    case "$1" in
        arm64-v8a) echo "aarch64" ;;
        x86_64)    echo "x86-64" ;;
        *) die "unsupported ABI: $1" ;;
    esac
}

# --- dictionary -------------------------------------------------------------
DICT_SRC="${KB_DICT_BIN:-$ROOT/data/kb_dict.bin}"
if [[ ! -s "$DICT_SRC" ]]; then
    if [[ "${KB_ALLOW_STARTER_DICT:-}" == "1" ]]; then
        command -v cargo >/dev/null 2>&1 || die "cargo not found; cannot build starter dictionary"
        echo "package-android: WARNING: building STARTER dictionary (small lexicon);" >&2
        echo "package-android: run scripts/build-dict.sh for the full dictionary" >&2
        mkdir -p "$(dirname "$DICT_SRC")"
        (cd "$ROOT" && cargo run --release -p dict-compiler -- \
            --zh data/raw/zh_starter.tsv \
            --bigram data/raw/zh_bigrams.tsv \
            --en data/raw/en_starter.tsv \
            --out "$DICT_SRC")
    else
        die "dictionary not found at $DICT_SRC
  Build the full dictionary with scripts/build-dict.sh, point KB_DICT_BIN at a
  compiled KBDT file, or set KB_ALLOW_STARTER_DICT=1 for the starter lexicon."
    fi
fi
[[ -s "$DICT_SRC" ]] || die "dictionary at $DICT_SRC is empty"

# --- native libraries ---------------------------------------------------------
# KB_JNI_SO is a single prebuilt library; it only makes sense for the
# default single-ABI packaging.
if [[ -n "${KB_JNI_SO:-}" && "$ABIS" != "arm64-v8a" ]]; then
    die "KB_JNI_SO cannot be combined with KB_ANDROID_ABIS='$ABIS'"
fi

INSTALLED=()
for ABI in $ABIS; do
    TARGET="$(abi_target "$ABI")"
    JNI_DEST_DIR="$JNI_BASE_DIR/$ABI"
    SO_SRC="${KB_JNI_SO:-}"
    if [[ -z "$SO_SRC" ]]; then
        BUILT_SO="$ROOT/target/$TARGET/release/libkb_jni.so"
        if command -v cargo-ndk >/dev/null 2>&1; then
            echo "package-android: building kb-jni with cargo-ndk ($ABI / $TARGET)"
            (cd "$ROOT" && cargo ndk -t "$ABI" build --release -p kb-jni)
        elif command -v cargo >/dev/null 2>&1 && \
             rustup target list --installed 2>/dev/null | grep -qx "$TARGET"; then
            echo "package-android: building kb-jni with cargo ($TARGET)"
            echo "package-android: note: this needs an NDK linker configured for the target" >&2
            (cd "$ROOT" && cargo build --release -p kb-jni --target "$TARGET")
        elif [[ -s "$BUILT_SO" ]]; then
            echo "package-android: using existing $BUILT_SO"
        else
            die "cannot build libkb_jni.so for $ABI: no cargo-ndk, and Rust target $TARGET is not installed
  Install the Android NDK and cargo-ndk, or:
    rustup target add $TARGET   (plus NDK linker config in .cargo/config.toml)
  or point KB_JNI_SO at a prebuilt arm64-v8a libkb_jni.so."
        fi
        SO_SRC="$BUILT_SO"
    fi
    [[ -s "$SO_SRC" ]] || die "native library not found or empty: $SO_SRC"

    # Sanity: the .so must match the ABI, not a host build copied by mistake.
    if command -v file >/dev/null 2>&1; then
        file "$SO_SRC" | grep -qi "$(abi_file_pattern "$ABI")" \
            || die "$SO_SRC is not a $ABI shared library: $(file "$SO_SRC")"
    fi

    mkdir -p "$JNI_DEST_DIR"
    cp "$SO_SRC" "$JNI_DEST_DIR/libkb_jni.so"
    INSTALLED+=("$JNI_DEST_DIR/libkb_jni.so")
done

# --- install ----------------------------------------------------------------
mkdir -p "$ASSETS_DIR"
cp "$DICT_SRC" "$ASSETS_DIR/dict.bin"

# Third-party notices must ship inside the APK (permissive attribution +
# GPL-3.0 text for the rime-ice layer). Prefer the file generated by
# scripts/build-dict.sh alongside the dictionary; generate a fallback
# from ASSETS_ATTRIBUTION.md when packaging a starter/prebuilt dict.
NOTICES_SRC="${KB_NOTICES:-$ROOT/data/THIRD-PARTY-NOTICES.txt}"
if [[ ! -s "$NOTICES_SRC" ]]; then
    command -v python3 >/dev/null 2>&1 || die "notices not found at $NOTICES_SRC and python3 unavailable to generate them"
    python3 "$ROOT/tools/generate_notices.py" --out "$NOTICES_SRC"
fi
[[ -s "$NOTICES_SRC" ]] || die "third-party notices missing or empty: $NOTICES_SRC"
cp "$NOTICES_SRC" "$ASSETS_DIR/THIRD-PARTY-NOTICES.txt"

# Dictionary input manifest (pinned URLs/revisions/hashes), when the
# dictionary build produced one, ships alongside the notices.
MANIFEST_SRC="${KB_DICT_MANIFEST:-$ROOT/data/dict-inputs-manifest.tsv}"
if [[ -s "$MANIFEST_SRC" ]]; then
    cp "$MANIFEST_SRC" "$ASSETS_DIR/dict-inputs-manifest.tsv"
fi

echo "package-android: installed"
for SO in "${INSTALLED[@]}"; do
    echo "  $SO ($(stat -c%s "$SO") bytes)"
done
echo "  $ASSETS_DIR/dict.bin ($(stat -c%s "$ASSETS_DIR/dict.bin") bytes)"
echo "  $ASSETS_DIR/THIRD-PARTY-NOTICES.txt ($(stat -c%s "$ASSETS_DIR/THIRD-PARTY-NOTICES.txt") bytes)"
if [[ -s "$ASSETS_DIR/dict-inputs-manifest.tsv" ]]; then
    echo "  $ASSETS_DIR/dict-inputs-manifest.tsv ($(stat -c%s "$ASSETS_DIR/dict-inputs-manifest.tsv") bytes)"
fi
if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "${INSTALLED[@]}" "$ASSETS_DIR/dict.bin" "$ASSETS_DIR/THIRD-PARTY-NOTICES.txt"
fi
echo "package-android: next: (cd platforms/android && ./gradlew :app:assembleDebug)"
