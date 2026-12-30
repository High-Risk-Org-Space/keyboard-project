#!/usr/bin/env bash
# Linux simulated-event test entrypoint (GitHub-hosted ubuntu-latest).
#
# Stages:
#   1. apt: fcitx5 daemon + dev headers, Xvfb, dbus, python dbus/gi
#   2. cargo: build kb-ffi + starter dictionary (real dict, not a mock)
#   3. cmake: build fcitx5 addon + adapter unit test + sim harness
#   4. ctest: existing adapter unit test (mock FFI, kept for coverage)
#   5. kb_ime_sim_test: real engine/adapter/kb-ffi/dict driven through
#      real fcitx InputContext objects with synthetic key events
#   6. install addon to /usr, run real fcitx5 under Xvfb + session bus,
#      drive it over the DBus frontend protocol (fcitx5_dbus_sim.py)
#
# Env knobs:
#   KB_CI_SKIP_APT=1     skip apt installs (packages already present)
#   KB_CI_SKIP_DAEMON=1  skip stage 6 (daemon/DBus leg)
#   KB_CI_LOG_DIR=dir    where stage logs go (default build/linux-sim-logs)
#
# Exit code is non-zero if any stage fails. Logs are kept for artifact
# upload (retention-days: 1 in the workflow).
set -uo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$REPO_ROOT"

BUILD_DIR="$REPO_ROOT/build/linux-sim"
LOG_DIR="${KB_CI_LOG_DIR:-$REPO_ROOT/build/linux-sim-logs}"
mkdir -p "$BUILD_DIR" "$LOG_DIR"

if [ "$(id -u)" -eq 0 ]; then SUDO=""; else SUDO="sudo"; fi

declare -a STAGE_RESULTS=()
FAILURES=0

run_stage() {
    local name="$1"; shift
    echo "=== stage: $name ==="
    if "$@" 2>&1 | tee "$LOG_DIR/$name.log"; then
        STAGE_RESULTS+=("PASS $name")
    else
        STAGE_RESULTS+=("FAIL $name")
        FAILURES=$((FAILURES + 1))
    fi
}

stage_apt() {
    if [ "${KB_CI_SKIP_APT:-0}" = "1" ]; then
        echo "skipping apt (KB_CI_SKIP_APT=1)"
        return 0
    fi
    export DEBIAN_FRONTEND=noninteractive
    $SUDO apt-get update
    $SUDO apt-get install -y --no-install-recommends \
        fcitx5 \
        libfcitx5core-dev \
        libfcitx5config-dev \
        libfcitx5utils-dev \
        xvfb \
        dbus-x11 \
        python3-dbus \
        python3-gi \
        cmake \
        g++ \
        pkg-config
}

stage_cargo() {
    cargo build --release -p kb-ffi -p dict-compiler || return 1
    ./target/release/dict-compiler \
        --zh data/raw/zh_starter.tsv \
        --bigram data/raw/zh_bigrams.tsv \
        --en data/raw/en_starter.tsv \
        --out "$BUILD_DIR/kb_dict.bin" || return 1
    ls -l "$BUILD_DIR/kb_dict.bin" target/release/libkb_ffi.so
}

stage_cmake() {
    # Install prefix/libdir match the distro fcitx5 layout so the daemon
    # stage can `cmake --install` the addon where fcitx5 looks for it
    # (/usr/lib/<triplet>/fcitx5 + /usr/share/fcitx5/{addon,inputmethod}).
    local triplet
    triplet="$(dpkg-architecture -qDEB_HOST_MULTIARCH 2>/dev/null || echo x86_64-linux-gnu)"
    cmake -S platforms/linux -B "$BUILD_DIR/cmake" \
        -DCMAKE_BUILD_TYPE=Release \
        -DCMAKE_INSTALL_PREFIX=/usr \
        -DCMAKE_INSTALL_LIBDIR="lib/$triplet" \
        -DCMAKE_INSTALL_DATADIR=share || return 1
    cmake --build "$BUILD_DIR/cmake" --parallel
}

stage_ctest() {
    ctest --test-dir "$BUILD_DIR/cmake" --output-on-failure
}

stage_sim() {
    local data_dir
    data_dir="$(mktemp -d)"
    echo "user data dir: $data_dir"
    "$BUILD_DIR/cmake/kb_ime_sim_test" "$BUILD_DIR/kb_dict.bin" "$data_dir/user"
    local rc=$?
    echo "--- user data files after sim ---"
    find "$data_dir" -type f -exec ls -l {} \;
    return $rc
}

stage_daemon() {
    if [ "${KB_CI_SKIP_DAEMON:-0}" = "1" ]; then
        echo "skipping daemon leg (KB_CI_SKIP_DAEMON=1)"
        return 0
    fi

    # Install the addon where the distro fcitx5 looks for it.
    $SUDO cmake --install "$BUILD_DIR/cmake" --prefix /usr || return 1
    echo "--- installed addon files ---"
    ls -l /usr/lib/*/fcitx5/kb-ime.so \
          /usr/share/fcitx5/addon/kb-ime.conf \
          /usr/share/fcitx5/inputmethod/kb-ime.conf || return 1

    # CapabilityFlag bit positions from the installed header, so the
    # DBus client sends exactly what this fcitx5 version expects.
    local header
    header="$(find /usr/include -name capabilityflags.h -path '*fcitx*' | head -1)"
    echo "capabilityflags.h: $header"
    grep -A 30 'enum class CapabilityFlag' "$header" || true
    cap_bit() {
        # Prints 1<<n for "Name = 1 << n" / "Name = (1 << n)" in the header.
        local n
        n="$(grep -E "^\s*$1\s*=" "$header" | grep -oE '<<\s*[0-9]+' \
             | grep -oE '[0-9]+' | head -1)"
        if [ -n "$n" ]; then echo $((1 << n)); else echo "$2"; fi
    }
    export KB_CAP_CLIENT_SIDE_UI="$(cap_bit ClientSideUI 1)"
    export KB_CAP_PREEDIT="$(cap_bit Preedit 2)"
    export KB_CAP_PASSWORD="$(cap_bit Password 8)"
    echo "KB_CAP_CLIENT_SIDE_UI=$KB_CAP_CLIENT_SIDE_UI KB_CAP_PREEDIT=$KB_CAP_PREEDIT KB_CAP_PASSWORD=$KB_CAP_PASSWORD"

    # Isolated HOME/XDG with a profile that selects kb-ime, plus the env
    # overrides pointing the engine at the starter dict + scratch data.
    local home_dir
    home_dir="$(mktemp -d)"
    mkdir -p "$home_dir/.config/fcitx5" "$home_dir/.local/share" \
             "$home_dir/user-data"
    cat > "$home_dir/.config/fcitx5/profile" <<'EOF'
[Groups/0]
Name=Default
Default Layout=us
DefaultIM=kb-ime

[Groups/0/Items/0]
Name=keyboard-us
Layout=

[Groups/0/Items/1]
Name=kb-ime
Layout=

[GroupOrder]
0=Default
EOF
    cat > "$home_dir/.config/fcitx5/config" <<'EOF'
[Hotkey]
TriggerKeys=
[Behavior]
ShareInputState=All
# Default fcitx5 switches to the keyboard layout in password fields,
# which would mask whether our engine itself suppresses composition.
# Allow the IM in password fields so the daemon leg proves engine-level
# suppression (keys pass through, no candidates, no commits).
AllowInputMethodForPassword=True
ShowPreeditForPassword=False
EOF

    export HOME="$home_dir"
    export XDG_CONFIG_HOME="$home_dir/.config"
    export XDG_DATA_HOME="$home_dir/.local/share"
    export XDG_RUNTIME_DIR="$home_dir/run"
    mkdir -p "$XDG_RUNTIME_DIR" && chmod 700 "$XDG_RUNTIME_DIR"
    export KB_IME_DICT_PATH="$BUILD_DIR/kb_dict.bin"
    export KB_IME_USER_DATA_DIR="$home_dir/user-data"
    # The engine links libkb_ffi from the cargo target dir; the daemon
    # process needs it on the loader path.
    export LD_LIBRARY_PATH="$REPO_ROOT/target/release${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"

    echo "home: $home_dir"
    timeout 180 dbus-run-session -- bash -c '
        set -uo pipefail
        Xvfb :99 -screen 0 1280x800x24 &
        XVFB_PID=$!
        export DISPLAY=:99
        sleep 1
        fcitx5 --disable=xim,wayland,notifications >"$1" 2>&1 &
        FCITX_PID=$!
        echo "fcitx5 pid: $FCITX_PID"
        python3 "$2"
        RC=$?
        echo "--- fcitx5 log ---"
        cat "$1" || true
        kill "$FCITX_PID" 2>/dev/null || true
        kill "$XVFB_PID" 2>/dev/null || true
        exit $RC
    ' _ "$LOG_DIR/fcitx5-daemon.log" \
        "$REPO_ROOT/platforms/linux/tests/fcitx5_dbus_sim.py"
}

run_stage apt stage_apt
run_stage cargo stage_cargo
run_stage cmake stage_cmake
run_stage ctest stage_ctest
run_stage sim stage_sim
run_stage daemon stage_daemon

echo "=== linux-sim summary ==="
printf '%s\n' "${STAGE_RESULTS[@]}"
grep -hE 'checks passed' "$LOG_DIR"/*.log 2>/dev/null || true
if [ "$FAILURES" -ne 0 ]; then
    echo "linux-sim: $FAILURES stage(s) FAILED (logs in $LOG_DIR)"
    exit 1
fi
echo "linux-sim: all stages passed (logs in $LOG_DIR)"
