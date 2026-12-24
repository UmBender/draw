#!/usr/bin/env bash
# Single entry point for Android cross-compilation, APK assembly, device
# installation, and logcat inspection (T227, ADR-T227-1).
set -euo pipefail

ABI="arm64-v8a"
MIN_SDK="26"
PINNED_NDK="27.2.12479018"

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd -- "${SCRIPT_DIR}/.." && pwd)"
ANDROID_DIR="${REPO_ROOT}/packaging/android"
JNILIBS_DIR="${ANDROID_DIR}/app/src/main/jniLibs"
DEFAULT_APK="${ANDROID_DIR}/app/build/outputs/apk/debug/app-debug.apk"

usage() {
    printf '%s\n' \
        'Usage: scripts/android.sh <subcommand> [args...]' \
        '' \
        'Subcommands:' \
        '  check      Cross-check libdraw for aarch64-linux-android (arm64-v8a, API 26)' \
        '  build      Build an optimised libdraw.so via cargo-ndk and assemble app-debug.apk' \
        '             with Gradle; --debug first builds it without optimisation' \
        '  install    Install the debug APK on a connected device via adb' \
        '  log        Stream device logs via adb logcat' \
        '  --help     Show this help message' \
        '' \
        'Environment:' \
        '  ANDROID_HOME       Android SDK root (auto-detected if unset)' \
        '  ANDROID_NDK_HOME   Android NDK root (defaults to $ANDROID_HOME/ndk/27.2.12479018)' \
        '  RUSTFLAGS          Rust compiler flags (defaults to "-D warnings")' \
        '  DRAW_ANDROID_APK   Override APK path for `install`'
}

die() {
    printf 'error: %s\n' "$*" >&2
    exit 1
}

detect_android_env() {
    if [[ -z "${ANDROID_HOME:-}" ]]; then
        if [[ -n "${ANDROID_SDK_ROOT:-}" && -d "${ANDROID_SDK_ROOT}" ]]; then
            ANDROID_HOME="${ANDROID_SDK_ROOT}"
        else
            for candidate in \
                "${HOME}/.local/share/android-sdk" \
                "${HOME}/Android/Sdk" \
                "/usr/local/lib/android/sdk"; do
                if [[ -d "${candidate}" ]]; then
                    ANDROID_HOME="${candidate}"
                    break
                fi
            done
        fi
    fi

    if [[ -n "${ANDROID_HOME:-}" ]]; then
        export ANDROID_HOME
    fi

    if [[ -z "${ANDROID_NDK_HOME:-}" ]]; then
        if [[ -n "${ANDROID_NDK_ROOT:-}" && -d "${ANDROID_NDK_ROOT}" ]]; then
            ANDROID_NDK_HOME="${ANDROID_NDK_ROOT}"
        elif [[ -n "${ANDROID_HOME:-}" && -d "${ANDROID_HOME}/ndk/${PINNED_NDK}" ]]; then
            ANDROID_NDK_HOME="${ANDROID_HOME}/ndk/${PINNED_NDK}"
        fi
    fi

    if [[ -z "${ANDROID_NDK_HOME:-}" || ! -d "${ANDROID_NDK_HOME}" ]]; then
        die "ANDROID_NDK_HOME is not set or does not exist. Install NDK ${PINNED_NDK} under ANDROID_HOME (e.g. ~/.local/share/android-sdk/ndk/${PINNED_NDK}) or export ANDROID_NDK_HOME."
    fi

    export ANDROID_NDK_HOME
}

require_cargo_ndk() {
    command -v cargo >/dev/null 2>&1 || die "cargo not found on PATH. Install Rust via rustup."
    command -v cargo-ndk >/dev/null 2>&1 || die "cargo-ndk not found on PATH. Install it with: cargo install cargo-ndk --version 4.1.2 --locked"
}

find_gradle() {
    if [[ -x "${ANDROID_DIR}/gradlew" && -f "${ANDROID_DIR}/gradle/wrapper/gradle-wrapper.jar" ]]; then
        printf '%s\n' "${ANDROID_DIR}/gradlew"
        return 0
    fi
    if command -v gradle >/dev/null 2>&1; then
        printf '%s\n' "gradle"
        return 0
    fi
    die "gradle not found on PATH and ${ANDROID_DIR}/gradlew (with gradle-wrapper.jar) is unavailable. Install Gradle 8.11.1 or generate the local wrapper."
}

require_adb() {
    if command -v adb >/dev/null 2>&1; then
        printf '%s\n' "adb"
        return 0
    fi
    if [[ -n "${ANDROID_HOME:-}" && -x "${ANDROID_HOME}/platform-tools/adb" ]]; then
        printf '%s\n' "${ANDROID_HOME}/platform-tools/adb"
        return 0
    fi
    die "adb not found on PATH. Install Android platform-tools (adb)."
}

cmd_check() {
    require_cargo_ndk
    detect_android_env
    export RUSTFLAGS="${RUSTFLAGS:--D warnings}"
    cd -- "${REPO_ROOT}"
    cargo ndk -t "${ABI}" -P "${MIN_SDK}" check --lib "$@"
}

cmd_build() {
    require_cargo_ndk
    detect_android_env
    local gradle_cmd
    gradle_cmd="$(find_gradle)"
    export RUSTFLAGS="${RUSTFLAGS:--D warnings}"
    # Without optimisation a book of many pages is too slow to use (ADR-T274-1).
    local profile=(--release)
    if [[ "${1:-}" == "--debug" ]]; then
        profile=()
        shift
    fi
    mkdir -p -- "${JNILIBS_DIR}"
    cd -- "${REPO_ROOT}"
    cargo ndk -t "${ABI}" -P "${MIN_SDK}" -o "${JNILIBS_DIR}" build --lib ${profile[@]+"${profile[@]}"} "$@"
    (
        cd -- "${ANDROID_DIR}"
        "${gradle_cmd}" :app:assembleDebug
    )
}

cmd_install() {
    local adb_cmd apk
    adb_cmd="$(require_adb)"
    apk="${DRAW_ANDROID_APK:-${DEFAULT_APK}}"
    if [[ ! -f "${apk}" ]]; then
        die "APK not found at ${apk}. Run 'scripts/android.sh build' first or set DRAW_ANDROID_APK."
    fi
    "${adb_cmd}" install -r "${apk}" "$@"
}

cmd_log() {
    local adb_cmd
    adb_cmd="$(require_adb)"
    "${adb_cmd}" logcat -v time "$@"
}

if (($# == 0)); then
    usage >&2
    exit 1
fi

subcmd="$1"
shift

case "${subcmd}" in
    -h|--help|help)
        usage
        ;;
    check)
        cmd_check "$@"
        ;;
    build)
        cmd_build "$@"
        ;;
    install)
        cmd_install "$@"
        ;;
    log)
        cmd_log "$@"
        ;;
    *)
        printf 'error: unknown subcommand %q\n\n' "${subcmd}" >&2
        usage >&2
        exit 1
        ;;
esac
