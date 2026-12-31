# Legacy Android app: API 19 / ARMv7

This module provides the Java/XML frontend for the SC6531 emulator on older Android devices. It supports Android API 19 and packages the ARMv7 native library alongside the existing ARM64 library.

## Compatibility and packaging

| Property | Configuration |
|---|---|
| Minimum Android version | API 19 / Android 4.4 |
| Compile SDK | Android 35 |
| Target SDK | 36 |
| ARMv7 ABI | `armeabi-v7a` |
| ARM64 ABI | `arm64-v8a` |
| Android Gradle Plugin | 8.7.3 |
| Legacy Gradle wrapper | 8.9 |
| Native toolchain | Rust nightly and NDK r25c (25.2.9519653) |
| Rust target | `armv7-linux-androideabi` |

The APK packages these native libraries:

| APK entry | Source |
|---|---|
| `lib/armeabi-v7a/libsc6531_android.so` | `android-app-legacy/app/src/main/jniLibs/armeabi-v7a/` |
| `lib/arm64-v8a/libsc6531_android.so` | `android-app/app/src/main/jniLibs/arm64-v8a/` |

The ARM64 library is reused from the modern application. This legacy module does not modify the modern application or its Gradle wrapper.

Gradle packages the existing native libraries; it does not automatically compile the Rust core. Run the native build helper separately when you intend to rebuild ARMv7.

## Build

See [the complete Linux/WSL guide](../docs/android-api19-build.md), [physical-device validation](../docs/android-api19-validation.md), and [third-party notices](../docs/third-party-notices.md).

Quick path, assuming prerequisites are installed:

```bash
cd "$HOME/sc6531-emu-android"
RUSTUP_TOOLCHAIN=nightly python3 android-app-legacy/prepare-api19-vendor.py
RUSTUP_TOOLCHAIN=nightly android-app-legacy/build-legacy-rust.sh
cd android-app-legacy
./gradlew :app:assembleDebug
```

Debug APK output:

```text
app/build/outputs/apk/debug/app-debug.apk
```

## Debug installation

Debug application ID:

```text
com.amorphn.sc6531emu.legacy.debug
```

Published release application ID:

```text
com.amorphn.sc6531emu.legacy
```

Install the debug APK alongside the release with:

```bash
adb install -r app/build/outputs/apk/debug/app-debug.apk
```

Do not uninstall the release to install the debug build. The application IDs differ, so their private storage and preferences are separate.

## Runtime validation

The rebuilt ARMv7 library was tested on physical Android 4.4.2 / API 19 hardware. It loaded successfully; the tested SC6531E configuration and fPDoom menu worked, and Doom 1 launched. Observed Doom 1 performance was approximately 4 FPS on the test device. This is an observation, not a benchmark.

Only Doom 1 was tested. See the validation report for device details, hashes, exact test scope, and limitations.

## Offline dependencies

The vendor preparation helper combines the active Rust nightly `rust-src` vendor packages with registry dependencies pinned by `android/Cargo.lock`. It stores the cache and Cargo configuration outside the repository. Native Cargo compilation uses `--offline --locked`.

The helper is safe to rerun and preserves already verified packages. A first-time setup on another machine may need network access for registry archives that are not already available.

## Licensing

See the repository-root `LICENSE` and [third-party notices](../docs/third-party-notices.md). Existing project copyright and attribution notices remain authoritative.
