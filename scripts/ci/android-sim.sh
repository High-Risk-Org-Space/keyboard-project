#!/usr/bin/env bash
# Android simulated-event test entrypoint for GitHub-hosted runners.
#
# What it does: builds the starter dictionary, packages the native
# engine for arm64-v8a + test-only x86_64, runs the Robolectric JVM
# tests, verifies the x86_64 gate (debug test APK contains x86_64,
# release APK stays arm64-v8a only), and runs the UIAutomator
# instrumentation tests on an already-booted emulator.
#
# Usage:
#   scripts/ci/android-sim.sh [unit|emulator|all]   (default: all)
#
#   unit      dictionary + native packaging + Robolectric/unit tests
#             + APK ABI gate checks. No device needed.
#   emulator  instrumentation tests only; expects a booted API 34
#             x86_64 emulator on adb (the workflow's
#             reactivecircus/android-emulator-runner step provides
#             it and calls this phase as its script). Re-runs the
#             packaging step first so it also works standalone.
#   all       unit, then emulator.
#
# The workflow owns checkout + toolchain setup (Java 17, Android
# SDK/NDK, Rust targets, cargo-ndk); this script owns everything
# after that. See the job spec in docs/ANDROID_SIM_TESTING.md.
#
# Test reports (upload with retention-days: 1):
#   platforms/android/app/build/test-results/testDebugUnitTest/
#   platforms/android/app/build/reports/tests/testDebugUnitTest/
#   platforms/android/app/build/outputs/androidTest-results/
#   platforms/android/app/build/reports/androidTests/
set -euo pipefail

PHASE="${1:-all}"
case "$PHASE" in
    unit|emulator|all) ;;
    *) echo "android-sim: unknown phase '$PHASE' (unit|emulator|all)" >&2; exit 2 ;;
esac

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
ANDROID_DIR="$ROOT/platforms/android"
cd "$ROOT"

log() { echo "android-sim: $*"; }
die() { echo "android-sim: ERROR: $*" >&2; exit 1; }

command -v java >/dev/null 2>&1 || die "java not found (workflow must set up Java 17)"
command -v cargo >/dev/null 2>&1 || die "cargo not found (workflow must set up Rust)"
[[ -n "${ANDROID_HOME:-}" ]] || die "ANDROID_HOME is not set"
if [[ -z "${ANDROID_NDK_HOME:-}" && -d "$ANDROID_HOME/ndk/26.3.11579264" ]]; then
    export ANDROID_NDK_HOME="$ANDROID_HOME/ndk/26.3.11579264"
fi
[[ -n "${ANDROID_NDK_HOME:-}" ]] || die "ANDROID_NDK_HOME is not set and no NDK 26.3.11579264 under ANDROID_HOME"

# --- starter dictionary + native packaging -----------------------------------
# Starter dictionary only: fast, deterministic, no dataset downloads.
# (The full dictionary is the build workflow's dictionary job; the
# simulated-event tests assert against starter entries ni->你, wo->我.)
if [[ ! -s data/kb_dict.bin ]]; then
    log "building starter dictionary"
    cargo run --release -p dict-compiler -- \
        --zh data/raw/zh_starter.tsv \
        --bigram data/raw/zh_bigrams.tsv \
        --en data/raw/en_starter.tsv \
        --out data/kb_dict.bin
fi
[[ -s data/kb_dict.bin ]] || die "starter dictionary build produced no data/kb_dict.bin"

log "packaging native libraries (arm64-v8a + test-only x86_64) and dictionary"
KB_ANDROID_ABIS="arm64-v8a x86_64" scripts/package-android.sh

for abi in arm64-v8a x86_64; do
    so="platforms/android/app/src/main/jniLibs/$abi/libkb_jni.so"
    [[ -s "$so" ]] || die "missing packaged native library: $so"
done
[[ -s platforms/android/app/src/main/assets/dict.bin ]] \
    || die "missing packaged dictionary asset"

gradle() {
    (cd "$ANDROID_DIR" && ./gradlew --console=plain --stacktrace "$@")
}

apk_listing() {
    # List entries of an APK (a zip) without extra tooling assumptions.
    if command -v unzip >/dev/null 2>&1; then
        unzip -l "$1"
    else
        jar tf "$1"
    fi
}

# --- unit phase ----------------------------------------------------------------
run_unit() {
    log "running Robolectric/unit tests"
    if ! gradle :app:testDebugUnitTest; then
        # Surface failure messages in the log; artifact upload can
        # fail (storage quota) and then reports are unreachable.
        log "unit test failures:"
        grep -h -A 3 '<failure' \
            "$ANDROID_DIR"/app/build/test-results/testDebugUnitTest/*.xml \
            2>/dev/null | head -n 100 || true
        exit 1
    fi

    log "building debug + instrumentation APKs with -PkbTestX86=true"
    gradle -PkbTestX86=true :app:assembleDebug :app:assembleDebugAndroidTest

    local debug_apk
    debug_apk="$(ls "$ANDROID_DIR"/app/build/outputs/apk/debug/*.apk | head -1)"
    log "verifying test APK contents: $debug_apk"
    apk_listing "$debug_apk" | grep -q "lib/x86_64/libkb_jni.so" \
        || die "debug test APK lacks lib/x86_64/libkb_jni.so"
    apk_listing "$debug_apk" | grep -q "lib/arm64-v8a/libkb_jni.so" \
        || die "debug test APK lacks lib/arm64-v8a/libkb_jni.so"
    apk_listing "$debug_apk" | grep -q "assets/dict.bin" \
        || die "debug test APK lacks assets/dict.bin"

    # The gate that matters: a default (release) build must remain
    # arm64-v8a only even though an x86_64 .so is sitting in jniLibs.
    log "building release APK (no kbTestX86) to verify the ABI gate"
    gradle :app:assembleRelease
    local release_apk
    release_apk="$(ls "$ANDROID_DIR"/app/build/outputs/apk/release/*.apk | head -1)"
    log "verifying release APK is arm64-v8a only: $release_apk"
    apk_listing "$release_apk" | grep -q "lib/arm64-v8a/libkb_jni.so" \
        || die "release APK lacks lib/arm64-v8a/libkb_jni.so"
    if apk_listing "$release_apk" | grep -q "lib/x86_64/"; then
        die "release APK contains x86_64 native libraries (gate broken)"
    fi
    log "unit phase OK"
}

# --- emulator phase --------------------------------------------------------------
run_emulator() {
    command -v adb >/dev/null 2>&1 || die "adb not found (expected from the Android SDK)"
    log "waiting for emulator device"
    adb wait-for-device
    local boot=""
    for _ in $(seq 1 60); do
        boot="$(adb shell getprop sys.boot_completed 2>/dev/null | tr -d '\r' || true)"
        [[ "$boot" == "1" ]] && break
        sleep 5
    done
    [[ "$boot" == "1" ]] || die "emulator did not finish booting (sys.boot_completed='$boot')"
    adb shell getprop ro.build.version.sdk
    adb shell getprop ro.product.cpu.abi

    # Dismiss keyguard / first-run setup: run 52645607006 booted
    # but every test saw only [android, com.android.systemui]
    # packages, i.e. the host activity was never foreground.
    adb shell wm dismiss-keyguard || true
    adb shell input keyevent KEYCODE_WAKEUP || true
    # Run 52653930814: mCurrentFocus was a SystemUI ANR dialog
    # covering the host activity in every test. Hide error
    # dialogs so an ANR cannot steal focus from instrumentation.
    adb shell settings put global hide_error_dialogs 1 || true
    adb shell input keyevent KEYCODE_BACK || true
    adb shell settings put secure user_setup_complete 1 || true
    adb shell settings put global device_provisioned 1 || true
    # Wait out a wedged SystemUI: runs 52653930814/52665153567 had
    # an ANR window holding focus before tests, host activity never
    # foreground. Poll focus, BACK each round, restart SystemUI
    # once midway.
    for i in $(seq 1 24); do
        if ! adb shell dumpsys window 2>/dev/null | \
            grep -q 'Application Not Responding: com.android.systemui'; then
            break
        fi
        log "SystemUI ANR window present, waiting ($i/24)"
        adb shell input keyevent KEYCODE_BACK || true
        if [[ $i -eq 6 ]]; then
            adb shell am force-stop com.android.systemui || true
        fi
        sleep 5
    done
    adb shell dumpsys activity activities 2>/dev/null | grep -m 5 \
        'topResumedActivity\|ResumedActivity' || true
    adb shell dumpsys window 2>/dev/null | grep -i -m 5 'focus' || true
    adb shell settings get secure user_setup_complete || true
    adb shell settings get global device_provisioned || true

    # Deterministic UI: no animations during UIAutomator runs.
    adb shell settings put global window_animation_scale 0 || true
    adb shell settings put global transition_animation_scale 0 || true
    adb shell settings put global animator_duration_scale 0 || true

    log "running instrumentation tests (connectedDebugAndroidTest)"
    # The tests enable/select the IME themselves via the shell `ime`
    # commands (same route as `adb shell ime enable/set`) and reset
    # app state in-process (instrumentation runs in the target app's
    # process, so `pm clear` would kill the test runner), so no
    # pre-install step is needed here.
    local rc=0
    gradle -PkbTestX86=true :app:connectedDebugAndroidTest || rc=$?
    if [[ $rc -ne 0 ]]; then
        log "instrumentation failed rc=$rc; logcat tail (crashes + app):"
        adb logcat -d -t 400 2>/dev/null | grep -i \
            'AndroidRuntime\|FATAL\|com.kbime' | tail -n 80 || true
        adb shell dumpsys activity activities 2>/dev/null | grep -m 5 \
            'topResumedActivity\|ResumedActivity' || true
        return $rc
    fi
    log "emulator phase OK"
}

case "$PHASE" in
    unit) run_unit ;;
    emulator) run_emulator ;;
    all) run_unit; run_emulator ;;
esac
