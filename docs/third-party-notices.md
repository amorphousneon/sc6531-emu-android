# Third-party notices

This inventory records third-party software relevant to the legacy Android API 19 / ARMv7 build. It does not replace any upstream licence text or the project's root `LICENSE` file.

## Rust toolchain and standard library

The native library is built with Rust nightly and the `rust-src` component. Rust and its standard-library sources are distributed under the Rust project's applicable MIT and Apache-2.0 licensing. The Rust source vendor bundle contains separately licensed crates; the package licence expressions collected from the validated local vendor cache are listed below.

The vendor cache is a local build prerequisite and is not checked into this repository.

## Crate packages in the validated local vendor cache

The following package/version/licence metadata was collected from the cached crate manifests. The cache includes platform-conditional and standard-library build dependencies; the presence of a crate in the cache does not imply that every crate is linked into the Android ARMv7 library.

| Crate | Version | Cargo licence expression |
|---|---:|---|
| addr2line | 0.27.1 | Apache-2.0 OR MIT |
| adler2 | 2.0.1 | 0BSD OR MIT OR Apache-2.0 |
| cc | 1.14.0 | MIT OR Apache-2.0 |
| cfg-if | 1.0.4 | MIT OR Apache-2.0 |
| dlmalloc | 0.2.14 | MIT/Apache-2.0 |
| equivalent | 1.0.3 | Apache-2.0 OR MIT |
| find-msvc-tools | 0.1.18 | MIT OR Apache-2.0 |
| foldhash | 0.2.0 | Zlib |
| fortanix-sgx-abi | 0.6.1 | MPL-2.0 |
| getopts | 0.2.24 | MIT OR Apache-2.0 |
| gimli | 0.34.0 | MIT OR Apache-2.0 |
| hashbrown | 0.17.1 | MIT OR Apache-2.0 |
| hermit-abi | 0.6.0 | MIT OR Apache-2.0 |
| indexmap | 2.14.2 | Apache-2.0 OR MIT |
| itoa | 1.0.18 | MIT OR Apache-2.0 |
| libc | 0.2.191 | MIT OR Apache-2.0 |
| memchr | 2.8.3 | Unlicense OR MIT |
| miniz_oxide | 0.9.1 | MIT OR Zlib OR Apache-2.0 |
| moto-rt | 0.17.9 | MIT OR Apache-2.0 |
| object | 0.39.1 | Apache-2.0 OR MIT |
| proc-macro2 | 1.0.107 | MIT OR Apache-2.0 |
| quote | 1.0.47 | MIT OR Apache-2.0 |
| r-efi | 5.3.0 | MIT OR Apache-2.0 OR LGPL-2.1-or-later |
| r-efi-alloc | 2.1.0 | MIT OR Apache-2.0 OR LGPL-2.1-or-later |
| rand | 0.9.5 | MIT OR Apache-2.0 |
| rand_core | 0.9.5 | MIT OR Apache-2.0 |
| rand_xorshift | 0.4.0 | MIT OR Apache-2.0 |
| rustc-demangle | 0.1.28 | MIT/Apache-2.0 |
| rustc-literal-escaper | 0.0.8 | Apache-2.0 OR MIT |
| serde | 1.0.229 | MIT OR Apache-2.0 |
| serde_core | 1.0.229 | MIT OR Apache-2.0 |
| serde_derive | 1.0.229 | MIT OR Apache-2.0 |
| serde_json | 1.0.151 | MIT OR Apache-2.0 |
| serde_spanned | 0.6.9 | MIT OR Apache-2.0 |
| shlex | 2.0.1 | MIT OR Apache-2.0 |
| syn | 3.0.10 | MIT OR Apache-2.0 |
| toml | 0.8.23 | MIT OR Apache-2.0 |
| toml_datetime | 0.6.11 | MIT OR Apache-2.0 |
| toml_edit | 0.22.27 | MIT OR Apache-2.0 |
| toml_write | 0.1.2 | MIT OR Apache-2.0 |
| unicode-ident | 1.0.27 | (MIT OR Apache-2.0) AND Unicode-3.0 |
| unwinding | 0.2.10 | MIT OR Apache-2.0 |
| vex-sdk | 0.27.1 | MIT |
| wasip1 | 1.0.0 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT |
| wasip2 | 2.0.1+wasi-0.2.12 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT |
| wasip3 | 0.9.0+wasi-0.3.0 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT |
| winnow | 0.7.15 | MIT |
| wit-bindgen | 0.62.0 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT |
| zmij | 1.0.23 | MIT OR Apache-2.0 |

`OR` and `AND` are SPDX licence-expression operators. Consult each package's corresponding source distribution and preserve its full licence and notice files when redistributing source or binaries as required by that package's licence. The Cargo manifest metadata is an inventory, not a substitute for reviewing obligations for the particular redistribution being made.

## Gradle

The legacy module includes Gradle wrapper scripts and a wrapper JAR configured to download Gradle 8.9. The Gradle distribution itself is not checked into the repository. Gradle is distributed under the Apache License, Version 2.0. The wrapper files were copied from the repository's existing Android module; preserve their provenance and notices when updating them.

## Android SDK and NDK

The build requires Android SDK Platform 35, Android Build Tools 35.0.0, and Android NDK r25c (25.2.9519653). These are developer prerequisites obtained through Google's official Android distribution channels; they are not included in this source contribution.

Android SDK terms: https://developer.android.com/studio/terms

Do not copy the SDK or NDK installation into this repository.

## Project licence and attribution

The project's licence is provided in the repository-root `LICENSE`. Preserve the original project's copyright and attribution notices. This inventory does not change project authorship or licensing.
