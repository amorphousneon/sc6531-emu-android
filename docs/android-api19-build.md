# Android API 19 / ARMv7 build guide

This guide covers the legacy module in `android-app-legacy/` on Linux or Debian WSL2. It does not change the modern Android application's Gradle setup.

## 1. Toolchain

| Component | Version used / required |
|---|---|
| Rust | Nightly with `rust-src` |
| Rust compiler in validated build | 1.103.0-nightly |
| Android NDK | r25c / 25.2.9519653 |
| Android SDK Platform | 35 (package version 2.0.0) |
| Android Build Tools | 35.0.0 |
| Android Gradle Plugin | 8.7.3 |
| Legacy Gradle wrapper | 8.9 |
| Java | JDK 17+; validated with Java 21.0.13 |
| Python | 3.11+ |
| Android CLI | 1.1.17205650 in the validated setup |

The vendor preparation helper uses only the Python standard library.

## 2. Rust nightly and rust-src

On Debian, install Rustup if necessary and install nightly with the source component:

```bash
sudo apt update
sudo apt install -y rustup
rustup toolchain install nightly --profile minimal --component rust-src
rustup default nightly
rustc --version
cargo --version
rustup component list --installed
```

The validated compiler was `rustc 1.103.0-nightly (528ecff3e 2026-12-30)`.

The Rust source vendor directory is detected from the active nightly sysroot. In the validated Rust 1.103.0 installation it is under `lib/rustlib/src/rust/library/vendor`, not the older `lib/rustlib/src/rust/vendor` layout.

## 3. Android NDK r25c

Official Linux archive:

`https://dl.google.com/android/repository/android-ndk-r25c-linux.zip`

Recorded SHA-1:

`53af80a1cce9144025b81c78c8cd556bff42bd0e`

First-time installation:

```bash
mkdir -p "$HOME/Downloads" "$HOME/Android/ndk"
cd "$HOME/Downloads"
wget -c -O android-ndk-r25c-linux.zip \
  https://dl.google.com/android/repository/android-ndk-r25c-linux.zip
echo "53af80a1cce9144025b81c78c8cd556bff42bd0e  android-ndk-r25c-linux.zip" \
  | sha1sum -c -
unzip -q android-ndk-r25c-linux.zip -d "$HOME/Android/ndk"
mv "$HOME/Android/ndk/android-ndk-r25c" \
   "$HOME/Android/ndk/25.2.9519653"
rm -f android-ndk-r25c-linux.zip
```

Set environment variables:

```bash
export ANDROID_NDK_HOME="$HOME/Android/ndk/25.2.9519653"
export NDK_HOME="$ANDROID_NDK_HOME"
export PATH="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin:$PATH"
```

Verify the revision and API 19 linker:

```bash
grep 'Pkg.Revision' "$ANDROID_NDK_HOME/source.properties"
test -x "$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin/armv7a-linux-androideabi19-clang"
echo "NDK r25c and API 19 ARMv7 linker: OK"
```

The build script also accepts `SC6531_API19_NDK_HOME` as its explicit NDK override.

## 4. Android SDK Platform 35 and Build Tools 35.0.0

The verified setup used the Android CLI rather than the deprecated `sdkmanager` command.

```bash
export ANDROID_HOME="$HOME/Android"
export ANDROID_SDK_ROOT="$ANDROID_HOME"
ANDROID="$HOME/Android/cmdline-tools/latest/bin/android"
SDK="$HOME/Android"

"$ANDROID" --no-metrics --sdk="$SDK" sdk install platforms/android-35@2.0.0
"$ANDROID" --no-metrics --sdk="$SDK" sdk install build-tools/35.0.0@35.0.0
```

Verify installed files:

```bash
test -f "$ANDROID_HOME/platforms/android-35/android.jar"
test -x "$ANDROID_HOME/build-tools/35.0.0/aapt"
test -x "$ANDROID_HOME/build-tools/35.0.0/zipalign"
test -x "$ANDROID_HOME/build-tools/35.0.0/apksigner"
echo "Android SDK Platform 35 and Build Tools 35.0.0: OK"
```

Android Studio is not required for the command-line build.

## 5. Prepare the combined offline Cargo vendor cache

From the repository root:

```bash
cd "$HOME/sc6531-emu-android"
RUSTUP_TOOLCHAIN=nightly python3 android-app-legacy/prepare-api19-vendor.py
```

Default local paths:

- Vendor directory: `~/.cache/sc6531-api19-vendor`
- Cargo config: `~/.cache/sc6531-api19-cargo-config.toml`

The helper detects the active nightly sysroot and `rust-src` vendor directory, reads `android/Cargo.lock` without modifying it, reuses available Rust source packages and verified registry dependencies, and downloads only missing registry archives. Registry archives are checked against the lockfile SHA-256. Package extraction is guarded against unsafe archive paths and the Cargo directory-source metadata is generated locally.

The cache and Cargo config are outside the checkout. Repeated runs preserve verified packages and a matching existing Cargo config. A fresh machine may need network access for missing registry packages; the Rust build itself remains offline and locked.

## 6. Build the ARMv7 native library

```bash
cd "$HOME/sc6531-emu-android/android-app-legacy"
export SC6531_API19_NDK_HOME="$HOME/Android/ndk/25.2.9519653"
export SC6531_API19_CARGO_CONFIG="$HOME/.cache/sc6531-api19-cargo-config.toml"
RUSTUP_TOOLCHAIN=nightly ./build-legacy-rust.sh
```

The script uses direct Cargo with:

- Target: `armv7-linux-androideabi`
- Linker: `armv7a-linux-androideabi19-clang`
- `-Z build-std=std,panic_unwind`
- `-Z build-std-features=panic-unwind`
- `--offline --locked --release`
- 16 KB ELF maximum page-size alignment

Panic unwinding is required by the existing `std::panic::catch_unwind` use. Do not change this build to `panic=abort`.

The default Cargo target directory is `~/.cache/sc6531-api19-build`. After a successful build, the script checks that the resulting library does not have an undefined `dl_iterate_phdr` reference before installing it at `app/src/main/jniLibs/armeabi-v7a/libsc6531_android.so`.

Supported overrides:

| Variable | Purpose |
|---|---|
| `SC6531_API19_NDK_HOME` | NDK r25c directory |
| `SC6531_API19_CARGO_TARGET_DIR` | External Cargo build directory |
| `SC6531_API19_CARGO_CONFIG` | User-local Cargo config |

Gradle does not invoke this Rust build script. Do not run it merely to assemble the APK when you intend to package the already verified native library.

## 7. Assemble the debug APK

The legacy module has an independent Gradle 8.9 wrapper. The modern app's Gradle wrapper remains separate.

```bash
cd "$HOME/sc6531-emu-android/android-app-legacy"
./gradlew :app:assembleDebug
```

Output: `app/build/outputs/apk/debug/app-debug.apk`.

The wrapper pins the Gradle 8.9 distribution SHA-256:

`d725d707bfabd4dfdc958c624003b3c80accc03f7037b5122c4b1d0ef15cecab`

## 8. Inspect the APK

```bash
APK="$PWD/app/build/outputs/apk/debug/app-debug.apk"
"$ANDROID_HOME/build-tools/35.0.0/aapt" dump badging "$APK" \
  | grep -E 'package:|sdkVersion|targetSdkVersion'
unzip -l "$APK" | grep 'lib/.*/libsc6531_android.so'
"$ANDROID_HOME/build-tools/35.0.0/apksigner" \
  verify --verbose --print-certs "$APK"
sha256sum "$APK"
```

Expected native entries:

```text
lib/armeabi-v7a/libsc6531_android.so
lib/arm64-v8a/libsc6531_android.so
```

## 9. Install the debug APK alongside the release

Debug package ID: `com.amorphn.sc6531emu.legacy.debug`.

Release package ID: `com.amorphn.sc6531emu.legacy`.

```bash
adb install -r "$APK"
```

The distinct application IDs allow both builds to be installed at once. Their app-private files and preferences are separate. Do not uninstall the release to install the debug build.

## 10. Keep generated files out of the source contribution

Do not commit local Cargo caches, Cargo build output, Gradle caches/build output, Android SDK/NDK installations, generated APKs, signing files, private credentials, or supplied firmware/game assets. The local vendor cache and native build target directory are outside the repository; the legacy Gradle build directories are ignored by `.gitignore`.
