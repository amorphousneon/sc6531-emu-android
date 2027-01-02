<div align="center">

# sc6531-emu-android

**Pure-Rust Spreadtrum / UNISOC SC6531E & SC6531BA/DA feature-phone emulator with a native Android (Kotlin + Jetpack Compose + JNI) shell and desktop `eframe`/`egui` front-end.**

ARM926EJ-S · ARMv5TE + Thumb-1 + VFPv2 · MOCOR / ThreadX · Android (`arm64-v8a`, 16 KB page-aligned) · Linux desktop

[![Rust](https://img.shields.io/badge/Rust-2024_edition-DEA584?style=flat-square&logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![Android](https://img.shields.io/badge/Android-API_26--35_%7C_Compose-3DDC84?style=flat-square&logo=android&logoColor=white)](android-app/)
[![JNI](https://img.shields.io/badge/JNI-zero_extra_crates-4B8BBE?style=flat-square)](android/)
[![Tests](https://img.shields.io/badge/tests-139_core_%2B_3_jni-2EA44F?style=flat-square)](#testing)
[![License](https://img.shields.io/badge/license-AGPL--3.0-blue?style=flat-square)](LICENSE)

**[Highlights](#highlights) · [Architecture](#architecture) · [Android App](#android-app) · [Building Android APK](#building-the-android-apk) · [Desktop Build & CLI](#desktop-build--cli) · [Testing](#testing) · [Project Layout](#project-layout)**

</div>

---

> [!NOTE]
> **No proprietary firmware, ROMs, WADs, JARs, or game files are bundled.** You supply your own dumps. Firmware and extra binaries are always opened **read-only**; only app profiles/keymaps (and an explicitly attached SD card image) are ever written.

## Highlights

- **Pure-Rust ARM926EJ-S emulation core (`default = ["desktop"]` feature-gated):** reusable headless core (`src/runtime.rs`) shared by both the native Android JNI library and the desktop `eframe`/`egui` app — no Unicorn, no QEMU, no Python bindings.
- **Zero-dependency Android JNI bridge (`android/`):** compiles to `libsc6531_android.so` (`arm64-v8a`, `-Wl,-z,max-page-size=16384` for Android 15+ 16 KB page-size alignment) with no external JNI crates (`jni` bindings verified directly against `jni.h`).
- **Stage 1 — bare-metal `fpdoom` ecosystem:** full chain-boot **`sdboot1.bin → fpmenu.bin → fpdoom.bin / fpj2me.bin`**, running `retris.bin`, Doom 1, and J2ME games (*Blur Racing*, *Assassin's Creed*, *God of War*) with write-through FAT32 SDIO0 persistence and dynamic `128×160 ↔ 160×128` LCD geometry.
- **Stage 2 — stock MOCOR / ThreadX cold boot (`SC6531E` & `SC6531BA/DA`):**
  - **itel it2163 (`SC6531E`):** cold-boots an unmodified 4 MiB `flash.bin` through CP15 MMU, demand-paged ZIPDEC LZMA, SFC/LCDC/`OSD1`, and live keypad IRQs into the interactive home screen, 3×3 Menu, Contacts, and dialer.
  - **iPro (`SC6531BA`):** cold-boots through shifted ADI/PMIC/RTC/ADC/EIC maps, `0x1000_0000` DSP SHM, `OSD1..OSD3` compositing, and pure-Rust **hardware JPEG decoding** into the live wallpapered home screen.
  - **MIXX (`SC6531BA`, 16 MiB dump):** boots through **pure-Rust VFPv2** (`s0..s31`, lazy `FPEXC.EN` trapping) and **dynamic `240×320`/`320×240` QVGA** LCDC geometry.
- **Native Jetpack Compose Android UI (`android-app/`):**
  - **Material You dynamic color** (`dynamicDarkColorScheme`) on Android 12+, with a matte-graphite + `#3B82F6` fallback on Android 11 and below.
  - **Edge-to-edge safe insets** (`statusBarsPadding`, `navigationBarsPadding`, `displayCutoutPadding`, `WindowInsets.safeDrawing`).
  - **Portrait resizable split:** draggable divider between the LCD/telemetry and keypad with persisted ratio (`SharedPreferences`) and proportional button/font scaling.
  - **3-column handheld landscape mode** + **top-right Portrait/Landscape toggle:** sculpted D-pad/`OK` + `MENU`/`BACK` on the left, maximum-height LCD + telemetry centered, `CALL`/`END` + full 3×4 numeric keypad on the right, powered by a dual-zone shared multi-touch tracker.
  - **Dedicated full-screen Hamburger Menu (`MenuScreen.kt`):** houses **Profiles**, **Visual Keymap Editor**, and **Pure-Kotlin MBR + FAT32 SD Image Builder** inside one screen (pausing emulation and releasing latched keys while open).
  - **Unlimited custom profiles & custom keymaps:** Material 3 `ExposedDropdownMenuBox` selectors with Create, Duplicate, Rename, and Delete (built-in keymap presets protected from deletion/shadowing), live keymap hot-reload via `nativeSetKeymap`, and atomic async persistence on `Dispatchers.IO`.
  - **Non-debuggable `perf` build type:** AOT/ART-profile-friendly build signed with the debug keystore (`adb install -r` upgrades in place without wiping `filesDir`), zero window overdraw, and `@Immutable` Compose models.

## Architecture

```mermaid
flowchart LR
    subgraph Android["android-app/ (Kotlin + Jetpack Compose)"]
        EMU["EmulatorScreen<br/>Portrait split · 3-col landscape"]
        KPD["MultiTouchKeypad<br/>Dual-zone SharedMultiTouchState"]
        MENU["MenuScreen (Full-screen)<br/>Profiles · Keymap Editor · SD Builder"]
        FAT["Fat32Builder.kt<br/>Pure-Kotlin MBR + FAT32 (LFN + 8.3)"]
        EMU <--> KPD
        MENU --> FAT
    end

    subgraph JNI["android/ (cdylib, zero extra deps)"]
        SO["libsc6531_android.so<br/>arm64-v8a · 16 KB aligned"]
    end

    subgraph Core["sc6531e-emu core (no_default_features)"]
        RT["src/runtime.rs<br/>Headless worker + WakeupCallback"]
        CPU["ARM926EJ-S · ARMv5TE<br/>Thumb-1 · VFPv2 · Block cache"]
        BUS["SC6531E / SC6531BA bus<br/>LCDC · JPEG · SFC · SDIO · DSP · ADI"]
        RT --> CPU <--> BUS
    end

    EMU -- "NativeCore JNI<br/>ByteBuffer RGBA8888 · telemetry" --> SO
    KPD -- "nativeSetRawKey / ReleaseAll" --> SO
    MENU -- "nativeBoot / nativeSetKeymap" --> SO
    SO <--> RT
```

## Android App

### Controls & Layout

- **Portrait mode:** compact top header bar (`Menu`, profile/status badge, Pause, Reset, Rotate LCD, **Landscape toggle**), scrollable control pills (`Layout`, `D-Pad`, `Rot`, `Haptics`), aspect-preserved nearest-neighbor LCD, monospace telemetry strip, draggable **LCD ↔ Keypad split slider**, and tactile multi-touch keypad.
- **Landscape handheld mode:** single compact top bar with inline control pills and **Portrait toggle** on the top right; below it, a 3-column layout:
  - **Left column:** D-pad (`▲`, `▼`, `◀`, `▶`) with Material You `OK` center button, plus `MENU` (`LSOFT`) and `BACK` (`RSOFT`) side-by-side.
  - **Center column:** maximum-height LCD with compact telemetry (`MIPS · FPS · PC · K`).
  - **Right column:** `CALL` (muted green) and `END`/`PWR` (muted crimson) above a full 3×4 numeric grid (`1–9`, `*`, `0`, `#`).
  - Simultaneous multi-touch works across both columns without `ACTION_CANCEL` on one thumb dropping keys held on the other.

### Full-Screen Menu (`MenuScreen.kt`)

Opening the hamburger menu pauses the emulator, releases any latched keys, and stops the 60 Hz frame/telemetry polling loop so there are zero background recompositions while editing.

1. **Profiles:** `ExposedDropdownMenuBox` switcher supporting unlimited custom profiles (**New**, **Copy**, **Edit/Rename**, **Delete** with safe active-profile clamping), Boot Mode (`Stage 1` / `Stage 2`), Chip Variant (`SC6531E` / `SC6531BA/DA`), Realtime SYST toggle, keymap dropdown, SAF file pickers (`flash.bin`, `sdboot1.bin`, `fpmenu/fpdoom`, SD `.img`), and **Boot / Reboot Active Profile** (ROM reads run on `Dispatchers.IO`).
2. **Keymap Editor:** `ExposedDropdownMenuBox` listing built-in presets (`SC6531E`, `IPRO`, `MIXX`) and all custom keymaps in `filesDir/keymaps/`. Create copies, rename, delete (built-ins protected), tap any button on the visual phone keypad to edit `(row, col)`, hex `sc_code`, label, and optional `host_key`, highlight slot/`sc_code` conflicts inline, and save + hot-reload live onto the running emulator via `nativeSetKeymap`.
3. **SD Builder:** pure-Kotlin MBR (type `0x0C`, LBA start `2048`) + FAT32 (VFAT LFN + unique 8.3 names, backup boot/FSInfo, dual FATs) image builder streaming directly via `RandomAccessFile` on `Dispatchers.IO`. Presets: `32 MB`, `64 MB`, `128 MB`, or custom `32–2048 MB`. Stage files (`OpenMultipleDocuments`), import folder trees recursively (`OpenDocumentTree` via `DocumentsContract`), mkdir, rename, delete, attach directly to the active profile, or export via `CreateDocument`.
   - *Note:* `36–2048 MiB` satisfy strict FAT32 `>= 65,525` clusters. At exactly `32 MiB` with LBA `2048`, `spc=1` produces `62,478` clusters (usable by `fpdoom`/most tools; pick `64 MB`+ for strict `fsck.vfat` checks).

## Building the Android APK

**Requirements**

- Rust + `cargo-ndk` + `aarch64-linux-android` target (only needed when rebuilding `libsc6531_android.so`)
- Android SDK (`compileSdk = 35`, `build-tools 35.0.0`), NDK, JDK 17, and Gradle

**1. Build the Rust JNI library (`arm64-v8a`):**

```bash
cd android-app
./build-android.sh
```

This compiles `android/` with `cargo ndk` and copies the 16 KB page-aligned `libsc6531_android.so` into `android-app/app/src/main/jniLibs/arm64-v8a/`.

**2. Build the APKs (skipping Rust if `.so` is already built):**

```bash
cd android-app

# Non-debuggable perf APK (recommended for smooth Compose UI on device; debug-signed)
gradle assemblePerf -PskipRust=true --offline

# Debug APK
gradle assembleDebug -PskipRust=true --offline
```

> [!TIP]
> On this host environment, pass `GRADLE_USER_HOME=/mnt/linux_ext4/cache/gradle-home` if `~/.gradle` is not pointing to the cached Gradle home.

Install without wiping saved profiles, keymaps, or imported ROMs:

```bash
adb install -r android-app/app/build/outputs/apk/perf/app-perf.apk
```

## Legacy Android App (`android-app-legacy/`, API 19 / ARMv7)

A standalone pure-Java/XML Views frontend (`com.amorphn.sc6531emu.legacy`, zero Compose/Material 3/AndroidX) targets **Android 4.4 KitKat (API 19)** through **Android 16 (API 36)**, bundling both `armeabi-v7a` (built from source with Rust nightly + `rust-src` + `-Z build-std=std,panic_unwind` + NDK r25c `25.2.9519653` to avoid KitKat's missing `dl_iterate_phdr` symbol) and the reused `arm64-v8a` library from `android-app/`.

- **`debug`** uses `applicationIdSuffix = ".debug"` (`com.amorphn.sc6531emu.legacy.debug`) so it installs alongside **`perf`/`release`** (`com.amorphn.sc6531emu.legacy`), with **v1 + v2** APK signing enabled for KitKat compatibility.
- Includes an independent Gradle 8.9 wrapper, an offline vendor cache helper (`android-app-legacy/prepare-api19-vendor.py`), and a post-build `llvm-readelf` guard ensuring `dl_iterate_phdr` is absent from `armeabi-v7a/libsc6531_android.so`.
- See **[`android-app-legacy/README.md`](android-app-legacy/README.md)**, **[`docs/android-api19-build.md`](docs/android-api19-build.md)**, **[`docs/android-api19-validation.md`](docs/android-api19-validation.md)**, and **[`docs/third-party-notices.md`](docs/third-party-notices.md)**.

## Desktop Build & CLI

The desktop `eframe`/`egui` binary stays intact alongside the Android port:

```bash
# Headless core compile check (no egui/eframe)
cargo check --offline --no-default-features --lib

# Full desktop check & release build
cargo check --offline --all-targets
cargo build --offline --release

# Launch GUI (uses ~/.config/sc6531e-emu/profiles.toml)
./target/release/sc6531e-emu

# Stage 2 cold-boot headless smoke check
./target/release/sc6531e-emu --flash /path/to/flash.bin --recon --steps 150000000 --dump-fb /tmp/fb.ppm
```

Supported CLI flags include `--bin`, `--load-addr`, `--entry`, `--flash`, `--sd`, `--chip <e|ba|da>`, `--keymap <preset|path>`, `--headless`, `--recon`, `--steps`, `--stop-pc`, `--dump-fb`, and `--verbose`.

## Testing

```bash
# Core + desktop suites (139 tests)
cargo test --offline

# Android JNI crate tests (3 tests)
cargo test --offline --manifest-path android/Cargo.toml
```

| Crate / Suite | Tests | Covers |
| :--- | ---: | :--- |
| `sc6531e-emu` `lib` | 57 | CPU/cache/VFP helpers, atomic profile persistence + corrupt backup, keymap JSON/TOML/delete-guard, input filters, worker boot/reboot/publish, virtual body, dialogs, SD editor |
| `armv5te` | 16 | ARMv5TE/Thumb decoding, DSP ops, CP15 MMU/abort semantics, block-cache execution/IRQ/self-mod regressions |
| `sc6531e_bus` | 65 | Peripherals, LCDC/CAP/`OSD1..3`, dynamic QVGA panel, HW JPEG decode/convert, SFC, SDIO/SDHC/CMD6/IRQ/R1b/4 KiB/streaming `File`, ZIPDEC `0x5A` short final chunk, keypad queues/IRQs, chip-variant keymaps, reversible `ADI`, timers, AON/DSP handshakes, audit Batch 1 safety/cap regressions |
| `single_step` | 1 | Optional `SingleStepTests/ARM7TDMI` harness |
| `sc6531-android` | 3 | Preset & inline JSON/TOML keymap resolution, strict schema rejection + failed-boot guard, session boot/frame-pull/live hot-swap |

## Project Layout

```text
sc6531-emu-android/
├── src/
│   ├── cpu/          ARM926EJ-S core, CP15 MMU, barrel shifter, Thumb, VFPv2, block cache
│   ├── bus/          SC6531E / SC6531BA memory map & bus wiring
│   ├── periph/       LCDC/GC9106, HW JPEG picture block, SFC, SDIO, keypad, timers, ADI/PMIC, DSP, ZIPDEC…
│   ├── config/       Profile store (`profiles.rs`) + decoupled keymaps (`keymap.rs`)
│   ├── runtime.rs    Headless worker thread with `WakeupCallback` shared by Android & desktop
│   ├── ui/           Desktop `eframe`/`egui` front-end + thin worker wrapper (behind `desktop` feature)
│   └── main.rs       Desktop CLI & GUI entry point
├── android/          Zero-dep Rust JNI `cdylib` (`libsc6531_android.so`)
├── android-app/      Kotlin + Jetpack Compose Android project (`app/` + `build-android.sh`)
│   └── app/src/main/java/com/sc6531emu/
│       ├── MainActivity.kt      Activity lifecycle, edge-to-edge, orientation toggle, polling control
│       ├── Theme.kt             Material You `dynamicDarkColorScheme` + fallback dark palette
│       ├── EmulatorScreen.kt    Portrait split + 3-column landscape handheld UI
│       ├── MultiTouchKeypad.kt  Single- & dual-zone `SharedMultiTouchState` + tactile keycaps
│       ├── MenuScreen.kt        Full-screen menu: Profiles, Keymap Editor, SD Builder
│       ├── Fat32Builder.kt      Pure-Kotlin streaming MBR + FAT32 (LFN + 8.3) builder
│       ├── ModelsAndStore.kt    `@Immutable` models, `ProfileRepository`, SharedPreferences
│       └── NativeCore.kt        Direct JNI declarations
├── android-app-legacy/  Pure Java + XML Views app (API 19–36, `armeabi-v7a` + `arm64-v8a`)
│   ├── prepare-api19-vendor.py  Offline combined `rust-src` + lockfile vendor cache builder
│   └── build-legacy-rust.sh     Direct Cargo + `-Z build-std` + NDK r25c + `dl_iterate_phdr` guard
├── docs/             API 19 build guide, validation report, and third-party notices
└── tests/            ARMv5TE, bus/peripheral, and single-step integration tests
```

See **[DEVLOG.md](DEVLOG.md)** for the full chronological engineering log (including all `feat/android` entries `#53`–`#59`) and **[AGENTS.md](AGENTS.md)** for engineering guardrails.

## Legal and Credits

- **No proprietary firmware, ROMs, WADs, JARs, or game files are included** in this repository. Users must supply their own firmware dumps and game files.
- **Hardware references:**
  - [`ilyakurdyukov/fpdoom`](https://github.com/ilyakurdyukov/fpdoom) & `spreadtrum_flash` — bare-metal SC6531E bring-up, timer/SPI/LCDC behavior, and test payloads.
  - [`rohit746/nokia105-emu`](https://github.com/rohit746/nokia105-emu) — SC6531E PMIC, ADI, SFC, DSP, EIC, and cold-boot register documentation (used as a read-only reference).
- **License:** [GNU Affero General Public License v3.0](LICENSE) (AGPL-3.0).
