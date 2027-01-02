#!/usr/bin/env bash
# Build the Android API 19 (KitKat) armeabi-v7a `libsc6531_android.so` for the
# legacy app, reproducing the verified direct-Cargo + NDK r25c build:
#
#   cargo --config <user-local offline config> \
#       -Z build-std=std,panic_unwind -Z build-std-features=panic-unwind \
#       build --offline --locked --release \
#       --target armv7-linux-androideabi --manifest-path android/Cargo.toml
#
# Requirements (see android-app-legacy/README.md for the full walkthrough):
#   - Rust nightly with the `rust-src` component (`-Z build-std` support).
#   - Android NDK r25c (25.2.9519653) — the last NDK line supporting API 19.
#   - NDK API 19 linker: armv7a-linux-androideabi19-clang.
#   - A user-local combined offline vendor cache + Cargo config, prepared once
#     by `prepare-api19-vendor.py`.
#
# This script deliberately does NOT use `cargo ndk`; the verified build drives
# Cargo directly with the NDK's API 19 clang wrapper as the linker.
# `std::panic::catch_unwind` is used by the emulator core, so the standard
# library is rebuilt from source with panic unwinding enabled — do not replace
# this with panic=abort.
#
# Environment overrides (all optional):
#   SC6531_API19_NDK_HOME          NDK r25c root
#                                  (fallback: $ANDROID_NDK_HOME,
#                                   default: $HOME/Android/ndk/25.2.9519653)
#   SC6531_API19_CARGO_TARGET_DIR  external Cargo build dir, kept outside the
#                                  repository (default: $HOME/.cache/sc6531-api19-build)
#   SC6531_API19_CARGO_CONFIG      user-local offline vendor Cargo config
#                                  (default: $HOME/.cache/sc6531-api19-cargo-config.toml)
#
# The build is strictly offline and locked; nothing is downloaded and neither
# lockfile is ever touched. The finished .so is copied into this module's
# jniLibs directory only after a successful build.

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"
MANIFEST="${REPO_ROOT}/android/Cargo.toml"
LOCK_FILE="${REPO_ROOT}/android/Cargo.lock"
JNI_DIR="${SCRIPT_DIR}/app/src/main/jniLibs"
TARGET="armv7-linux-androideabi"
API="19"
NDK_REVISION_EXPECTED="25.2.9519653"   # NDK r25c

NDK_HOME="${SC6531_API19_NDK_HOME:-${ANDROID_NDK_HOME:-$HOME/Android/ndk/25.2.9519653}}"
CARGO_TARGET_DIR="${SC6531_API19_CARGO_TARGET_DIR:-$HOME/.cache/sc6531-api19-build}"
CARGO_CONFIG="${SC6531_API19_CARGO_CONFIG:-$HOME/.cache/sc6531-api19-cargo-config.toml}"

die() { echo "error: $*" >&2; exit 1; }
info() { echo "==> $*"; }

[ -f "${MANIFEST}" ] || die "missing ${MANIFEST}"
[ -f "${LOCK_FILE}" ] || die "missing ${LOCK_FILE} (the build runs with --locked)"

# --- Nightly Rust toolchain with rust-src ------------------------------------
command -v cargo >/dev/null 2>&1 || die "cargo not found in PATH (install a Rust nightly via rustup)"
command -v rustc >/dev/null 2>&1 || die "rustc not found in PATH (install a Rust nightly via rustup)"
CARGO_VERSION="$(cargo --version 2>/dev/null || true)"
RUSTC_VERSION="$(rustc --version 2>/dev/null || true)"
case "${CARGO_VERSION}" in
    *-nightly*|*"nightly"*) : ;;
    *) die "active cargo is not nightly: ${CARGO_VERSION} — -Z build-std requires a nightly toolchain" ;;
esac
case "${RUSTC_VERSION}" in
    *-nightly*|*"nightly"*) : ;;
    *) die "active rustc is not nightly: ${RUSTC_VERSION} — -Z build-std requires a nightly toolchain" ;;
esac
SYSROOT="$(rustc --print sysroot 2>/dev/null || true)"
[ -n "${SYSROOT}" ] || die "rustc --print sysroot failed"
if [ ! -d "${SYSROOT}/lib/rustlib/src/rust/library" ]; then
    die "rust-src standard library sources not found under ${SYSROOT} — run: rustup component add rust-src"
fi
info "${RUSTC_VERSION} (sysroot: ${SYSROOT})"

# --- NDK r25c and the API 19 linker ------------------------------------------
if [ ! -d "${NDK_HOME}" ]; then
    die "NDK not found at ${NDK_HOME} — install NDK r25c (25.2.9519653) or set SC6531_API19_NDK_HOME / ANDROID_NDK_HOME"
fi
NDK_REVISION="$(sed -n 's/^Pkg.Revision *= *//p' "${NDK_HOME}/source.properties" 2>/dev/null | tr -d '\r' || true)"
if [ -z "${NDK_REVISION}" ]; then
    die "cannot read 'Pkg.Revision' from ${NDK_HOME}/source.properties — is this an NDK root directory?"
fi
if [ "${NDK_REVISION}" != "${NDK_REVISION_EXPECTED}" ]; then
    die "NDK revision ${NDK_REVISION} at ${NDK_HOME}, expected ${NDK_REVISION_EXPECTED} (r25c, the last NDK supporting API ${API})"
fi
LINKER="${NDK_HOME}/toolchains/llvm/prebuilt/linux-x86_64/bin/armv7a-linux-androideabi${API}-clang"
if [ ! -x "${LINKER}" ]; then
    die "API ${API} linker not found or not executable: ${LINKER} (this helper targets Linux/WSL2 hosts)"
fi
info "NDK r25c (${NDK_REVISION}), linker: ${LINKER}"

# --- Offline vendor configuration ---------------------------------------------
if [ ! -f "${CARGO_CONFIG}" ]; then
    die "offline Cargo config not found: ${CARGO_CONFIG} — run 'python3 prepare-api19-vendor.py' once (see README.md), or set SC6531_API19_CARGO_CONFIG"
fi

mkdir -p "${CARGO_TARGET_DIR}"

export ANDROID_NDK_HOME="${NDK_HOME}"
export CARGO_TARGET_ARMV7_LINUX_ANDROIDEABI_LINKER="${LINKER}"
# 16 KB ELF segment alignment (Android 15+); matches android/.cargo/config.toml.
export CARGO_TARGET_ARMV7_LINUX_ANDROIDEABI_RUSTFLAGS="-C link-arg=-Wl,-z,max-page-size=16384"

info "Building ${TARGET} (Android API ${API}, panic-unwind std) into ${CARGO_TARGET_DIR}"
(
    cd "${REPO_ROOT}"
    cargo --config "${CARGO_CONFIG}" \
        -Z build-std=std,panic_unwind \
        -Z build-std-features=panic-unwind \
        build \
        --offline \
        --locked \
        --release \
        --target "${TARGET}" \
        --manifest-path android/Cargo.toml \
        --target-dir "${CARGO_TARGET_DIR}"
)

SO="${CARGO_TARGET_DIR}/${TARGET}/release/libsc6531_android.so"
[ -f "${SO}" ] || die "build reported success but ${SO} was not produced"

# --- Post-build guard: the API 19 killer symbol must stay absent --------------
# dl_iterate_phdr does not exist on Android 4.4 (API 19); an undefined reference
# is exactly what made the original release library unloadable on the HP 7 VoiceTab.
READELF="${NDK_HOME}/toolchains/llvm/prebuilt/linux-x86_64/bin/llvm-readelf"
[ -x "${READELF}" ] || die "NDK llvm-readelf not found or not executable: ${READELF}"
command -v awk >/dev/null 2>&1 || die "awk is required for the native symbol check"
SYMBOL_TABLE="$("${READELF}" --dyn-syms "${SO}")" || die "failed to inspect dynamic symbols in ${SO}"
if printf '%s\n' "${SYMBOL_TABLE}" | awk '$7 == "UND" && $8 ~ /^dl_iterate_phdr(@|$)/ { found = 1 } END { exit !found }'; then
    die "${SO} has an undefined dl_iterate_phdr reference (absent on API ${API}) — refusing to install this library"
fi
info "no undefined dl_iterate_phdr reference in the built library"

# --- Install into this module's jniLibs (only after a successful build) --------
INSTALL_DST="${JNI_DIR}/armeabi-v7a/libsc6531_android.so"
mkdir -p "${JNI_DIR}/armeabi-v7a"
cp -- "${SO}" "${INSTALL_DST}.tmp"
mv -f -- "${INSTALL_DST}.tmp" "${INSTALL_DST}"
info "installed ${INSTALL_DST}"
sha256sum "${INSTALL_DST}"
