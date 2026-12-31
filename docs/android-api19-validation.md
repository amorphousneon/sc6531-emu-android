# Android API 19 / ARMv7 validation report

## Summary

The legacy debug APK was built and tested on physical Android 4.4.2 / API 19 ARMv7 hardware. The rebuilt native library loaded, the tested SC6531E configuration was usable, the fPDoom menu responded, and Doom 1 launched and ran.

This report records the tested configuration. It does not claim support for every game, profile, or API 19 device.

## Test device

| Property | Observed value |
|---|---|
| Device | HP 7 VoiceTab 1351ra |
| Android | 4.4.2 |
| API | 19 |
| SoC | MediaTek MT8382 |
| CPU architecture | ARMv7 |
| Android ABI | `armeabi-v7a` |
| RAM | 1 GB |
| Display | 1024 × 600 |

## Build configuration

| Property | Value |
|---|---|
| Module | `android-app-legacy/` |
| Minimum SDK | 19 |
| Compile SDK | 35 |
| Target SDK | 36 |
| Android Gradle Plugin | 8.7.3 |
| Gradle wrapper | 8.9 |
| NDK | 25.2.9519653 |
| Rust compiler | 1.103.0-nightly |
| Rust target | `armv7-linux-androideabi` |
| Debug package | `com.amorphn.sc6531emu.legacy.debug` |
| Release package | `com.amorphn.sc6531emu.legacy` |

The debug build has a separate application ID and was installed alongside the release.

## Artifact checksums

Debug APK SHA-256:

```text
cb6fb4c93a7968dde108271c8bcd3c814ca212bbe73b41e9c7993af4deadb64c
```

ARMv7 native library:

`android-app-legacy/app/src/main/jniLibs/armeabi-v7a/libsc6531_android.so`

```text
9f4b9453c465c855380fb65381a2ef7acb2269f07788c7f01ff7f51f86d4bb7a
```

Original published release APK SHA-256:

```text
40cf8037f931ae8d59a8e4b74fa4d75dd63cff79b3e4ab61c79ac505f44c68a7
```

## Runtime inputs

The four supporting files supplied with the upstream release were used as external test inputs:

| File | Role |
|---|---|
| `flash_clean_4mb.bin` | Flash image |
| `sdboot1.bin` | Bootloader input |
| `fpmain.bin` | FPMENU / fPDoom payload |
| `sd_amorphn.img` | SD image containing supplied game runners |

They were present on the tablet under `/sdcard/Download/`. They are upstream release assets, not source files created by this contribution. Do not include these files in the repository change or attach firmware/game payloads to the source pull request.

## Test results

| Test | Result |
|---|---|
| Debug APK assembled | Passed |
| APK contains ARMv7 native library | Passed |
| APK contains ARM64 native library | Passed |
| APK signature verification | Passed |
| APK alignment verification | Passed |
| Debug APK installs on API 19 | Passed |
| Debug app launches | Passed |
| ARMv7 native library loads | Passed |
| SC6531E configuration (`itel i2163` preset) | Tested |
| fPDoom menu responds | Passed |
| Doom 1 launches | Passed |
| Doom 1 runs | Passed; approximately 4 FPS observed |

Only Doom 1 was tested. No claim is made about other games or other hardware profiles. The D-pad mapping/orientation issue was not changed as part of this contribution.

## Screenshot evidence

Two screenshots were captured from the physical device and stored outside the repository:

- `fpdoom-menu.png` — SHA-256 `57C33C9A8BF71E67925C89890AD9D3B0847309DB054588E3D82FED409A2C7BDE`
- `doom1-running.png` — SHA-256 `E898D81EE88C7CEBCD28B40CC047CCD777BEC7AEE7BA4A8EF6FD37E399222325`

They are optional pull-request evidence and are not required source files.

## Scope and limitations

This validation establishes that the rebuilt ARMv7 native library loads and that the tested SC6531E game path runs on this specific Android API 19 device. It does not establish compatibility with every supported profile, game, or API 19 device. The observed Doom 1 frame rate is not a benchmark.
