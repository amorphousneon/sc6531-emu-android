#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"
JNILIBS_DIR="${SCRIPT_DIR}/app/src/main/jniLibs"

TARGETS=("arm64-v8a")
if [[ "${1:-}" == "--armv7" ]]; then
    TARGETS=("arm64-v8a" "armeabi-v7a")
fi

echo "==> Checking Android build prerequisites"
for cmd in rustup cargo cargo-ndk; do
    if ! command -v "$cmd" >/dev/null 2>&1; then
        echo "ERROR: missing '$cmd'. Install cargo-ndk with: cargo install cargo-ndk" >&2
        exit 1
    fi
done

if [[ -z "${ANDROID_NDK_HOME:-}" ]]; then
    if [[ -n "${ANDROID_HOME:-}" && -d "${ANDROID_HOME}/ndk" ]]; then
        LATEST_NDK="$(ls -1 "${ANDROID_HOME}/ndk" | sort -V | tail -n 1 || true)"
        if [[ -n "${LATEST_NDK}" ]]; then
            export ANDROID_NDK_HOME="${ANDROID_HOME}/ndk/${LATEST_NDK}"
        fi
    fi
fi

if [[ -z "${ANDROID_NDK_HOME:-}" || ! -d "${ANDROID_NDK_HOME}" ]]; then
    echo "ERROR: ANDROID_NDK_HOME is not set or missing. Install NDK via:" >&2
    echo "  sdkmanager \"platforms;android-35\" \"build-tools;35.0.0\" \"ndk;27.2.12479018\"" >&2
    exit 1
fi

echo "==> Using ANDROID_NDK_HOME=${ANDROID_NDK_HOME}"
mkdir -p "${JNILIBS_DIR}"

NDK_ARGS=()
for abi in "${TARGETS[@]}"; do
    NDK_ARGS+=("-t" "$abi")
done

# 16 KB page-size alignment is enforced in android/.cargo/config.toml as well.
export RUSTFLAGS="${RUSTFLAGS:-} -C link-arg=-Wl,-z,max-page-size=16384"

echo "==> Building libsc6531_android.so (${TARGETS[*]})"
(cd "${REPO_ROOT}/android" && cargo ndk "${NDK_ARGS[@]}" -o "${JNILIBS_DIR}" build --release)

if [[ -x "${SCRIPT_DIR}/gradlew" ]]; then
    echo "==> Building debug APK via ./gradlew assembleDebug -PskipRust=true"
    (cd "${SCRIPT_DIR}" && ./gradlew assembleDebug -PskipRust=true)
elif command -v gradle >/dev/null 2>&1; then
    echo "==> Building debug APK via gradle assembleDebug -PskipRust=true"
    (cd "${SCRIPT_DIR}" && gradle assembleDebug -PskipRust=true)
else
    echo "NOTE: libsc6531_android.so built cleanly in ${JNILIBS_DIR}."
    echo "Open ${SCRIPT_DIR} in Android Studio (or install Gradle + JDK 17) to run assembleDebug."
fi
