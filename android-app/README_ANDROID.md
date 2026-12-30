# sc6531-emu Android Port (`feat/android`)

Thin **Kotlin + Jetpack Compose + Material 3** shell over the headless Rust emulator core (`android/` JNI `cdylib`, zero `egui`/`eframe`/`image` dependencies, zero external `jni` crate).

## Architecture
- `../src/runtime.rs`: Headless worker loop (`Machine`, `BootBytes`, `WorkerCommand`, `FramePacket`).
- `../android/`: Zero-dep JNI `cdylib` (`libsc6531_android.so`) with 16 KB page-size alignment (`-Wl,-z,max-page-size=16384`).
- `app/`: Jetpack Compose UI featuring:
  - Nearest-neighbor LCD canvas (`128×160`, `160×128`, `240×320`) preserving aspect ratio.
  - **True multi-touch keypad** using a single `pointerInput` (`awaitEachGesture` / `awaitPointerEvent`) over the whole keypad container, tracking `Map<PointerId, HwCode>`, supporting simultaneous holds, thumb sliding, `ACTION_CANCEL` & `onPause` full latch release, `>= 52–56dp` hitboxes, generous gaps, and haptic feedback.
  - Profiles & **Storage Access Framework (`OpenDocument`)** file picker for `flash.bin`, optional `sdboot1`/`fpmenu`, SD image, and custom JSON/TOML keymap imports with live hot-reload.

## One-Time Toolchain Setup (Host)
```bash
# 1. Add Android Rust target(s)
rustup target add aarch64-linux-android
# Optional 32-bit:
# rustup target add armv7-linux-androideabi

# 2. Install cargo-ndk
cargo install cargo-ndk

# 3. Install JDK 17 + Android SDK platform 35 + NDK r27
#    (Arch Linux example: sudo pacman -S jdk17-openjdk)
export JAVA_HOME=/usr/lib/jvm/java-17-openjdk
export ANDROID_HOME=/opt/android-sdk
sdkmanager "platforms;android-35" "build-tools;35.0.0" "ndk;27.2.12479018"
export ANDROID_NDK_HOME="$ANDROID_HOME/ndk/27.2.12479018"
```

## Build
```bash
cd android-app
chmod +x build-android.sh
./build-android.sh          # arm64-v8a
./build-android.sh --armv7  # arm64-v8a + armeabi-v7a
```

## Notes
- `build-android.sh` enforces `-Wl,-z,max-page-size=16384` (also configured in `android/.cargo/config.toml`).
- ROM files picked via SAF are copied read-only into app-private storage (`filesDir/roms/`) so originals are never modified.
- Desktop `egui` build and all `127/127` tests remain untouched in the root crate (`cargo test --offline`).
