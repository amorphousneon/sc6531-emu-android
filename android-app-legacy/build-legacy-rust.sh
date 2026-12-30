#!/usr/bin/env bash
set -euo pipefail

# Helper script to cross-compile `libsc6531_android.so` for the HP 7 VoiceTab (MT8382, API 19, armeabi-v7a).
# Requirements:
#   - API 19 (Android 4.4 KitKat): Android NDK r25c LTS (last NDK supporting API 19)
#   - Rust target: `rustup target add armv7-linux-androideabi`
#   - `cargo install cargo-ndk`
#
# Note: Only NDK 27.2.12479018 (min API 21) and `aarch64-linux-android` are installed locally,
# so `android-app-legacy` currently reuses the existing arm64-v8a .so until NDK r25c is installed.

NDK_PLATFORM="${NDK_PLATFORM:-19}"
SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"
OUT_DIR="${SCRIPT_DIR}/app/src/main/jniLibs"

echo "Building armv7-linux-androideabi for Android API ${NDK_PLATFORM}..."
cd "${REPO_ROOT}/android"
cargo ndk -t armeabi-v7a --platform "${NDK_PLATFORM}" -o "${OUT_DIR}" build --release
echo "Built ${OUT_DIR}/armeabi-v7a/libsc6531_android.so"
