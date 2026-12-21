---
id: ADR-T227-1
title: Android build toolchain and APK packaging
status: accepted
kind: decision
date: 2026-12-20
task: T227
builds_on: [ADR-0003, ADR-0014, ADR-T82-1, ADR-T132-1, ADR-T140-1, ADR-T145-1]
amends: []
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr, android, build, ci, packaging]
---

# ADR-T227-1 Android build toolchain and APK packaging

## Context

The Android tablet port targets the Lenovo Tab M11 (TB330FU, ARM64, Android 15 /
ZUI 17, Mali-G52 OpenGL ES 3.2) and builds on the existing headless core
([[ADR-0003 Headless core and thin shell]]), the `Platform` and `Gpu` traits
([[ADR-T140-1 The Gpu and Platform traits]]), and the OpenGL ES 3.0 renderer over
EGL ([[ADR-T145-1 GL context, function table and Gpu over OpenGL ES 3.0]]).

Before implementing the Android `Platform` backend ([[T229 Android platform]]),
draw needs a reproducible Android library build, an installable debug APK
packaging skeleton, a continuous-integration build job, and a dormant `pdf`
feature gate for [[T233 PDF pages as backgrounds]] — all without adding runtime
dependencies to desktop builds ([[ADR-0014 Minimal dependencies and no unsafe]])
or changing the Linux/Windows shipped binaries
([[ADR-T82-1 Shipped binary limit of 20 MiB]]).

## Decision

1. **Target ABI and Rust library output (`cdylib`).**
   - Build for `aarch64-linux-android` (Android ABI `arm64-v8a`), matching modern
     ARM64 Android tablets including the Lenovo Tab M11.
   - Declare `[lib] crate-type = ["rlib", "cdylib"]` in the root `Cargo.toml` so
     `src/main.rs` and integration tests continue linking against the `rlib`
     while Android builds emit `libdraw.so` without splitting or duplicating the
     root crate.
   - Desktop packaging (`scripts/package.sh` / `packaging/build.sh`) continues
     shipping only the `draw` binary; no new Rust crate dependencies are added.

2. **Pinned Android NDK, SDK levels, and `cargo-ndk`.**
   - Pin Android NDK `27.2.12479018` (NDK r27c LTS).
   - Set `minSdk = 26` (Android 8.0 Oreo: adaptive XML icons, `ANativeWindow`,
     `AMotionEvent` stylus pressure/tilt/button APIs, OpenGL ES 3.0+) and
     `compileSdk = 35` / `targetSdk = 35` (Android 15, matching the Lenovo Tab
     M11).
   - Use `cargo-ndk` (pinned to `4.1.2` in CI) to cross-compile `libdraw.so`
     with `-t arm64-v8a -p 26` into `packaging/android/app/src/main/jniLibs/`.
   - Deny rustc warnings on Android builds via `RUSTFLAGS="-D warnings"` in
     `scripts/android.sh` and the CI `android` job.

3. **Gradle packaging skeleton and `NativeActivity` entry point.**
   - Place the Android Gradle project in `packaging/android/` with
     `settings.gradle.kts`, `build.gradle.kts`, `app/build.gradle.kts`,
     `app/proguard-rules.pro`, `gradle/wrapper/gradle-wrapper.properties`,
     `packaging/android/.gitignore`, and Android resources.
   - Pin Gradle `8.11.1` in `gradle/wrapper/gradle-wrapper.properties` and
     Android Gradle Plugin (AGP) `8.7.3` in `packaging/android/build.gradle.kts`
     (compatible with OpenJDK 21 and `compileSdk = 35`).
   - Do not commit `gradle-wrapper.jar` or binary keystore files to git: the
     repository enforces text-only files outside the explicit binary extensions
     in `.gitattributes` (`tests/ci.rs`). Debug APKs use AGP's standard debug
     signing config, and launcher icons use pure UTF-8 XML adaptive vector
     drawables (`minSdk = 26`).
   - Use application ID `io.github.umbender.draw` (lowercase Android form of the
     desktop ID `io.github.UmBender.draw`).
   - Use `android.app.NativeActivity` as the entry activity with
     `<meta-data android:name="android.app.lib_name" android:value="draw" />`,
     supporting both portrait and landscape orientations (`unspecified`,
     `resizeableActivity="true"`, handling `orientation|screenSize|screenLayout|smallestScreenSize|keyboard|keyboardHidden|navigation|uiMode|density`),
     requiring OpenGL ES 3.0 (`glEsVersion="0x00030000"`), and requesting no
     `INTERNET` or legacy `WRITE_EXTERNAL_STORAGE` permissions. If
     [[T229 Android platform]] later needs `onActivityResult` for Storage Access
     Framework pickers, it may substitute a minimal zero-dependency Java
     subclass of `NativeActivity` without adding AndroidX or Kotlin
     dependencies.

4. **Dormant `pdf` Cargo feature.**
   - Declare `[features]` with `default = []` and `pdf = []` in root
     `Cargo.toml`. It stays empty and off by default until
     [[T233 PDF pages as backgrounds]] wires PDF background rendering, keeping
     desktop builds and `scripts/check.sh` unchanged.

5. **Single build/install entry point and CI job.**
   - Provide `scripts/android.sh` (`check`, `build`, `install`, `log`) as the
     single entry point shared by local development and CI.
   - Add an `android` job in `.github/workflows/ci.yml` using only the
     repository's already SHA-pinned actions (`actions/checkout`,
     `dtolnay/rust-toolchain`, `Swatinem/rust-cache`, `actions/upload-artifact`)
     with read-only permissions, building and uploading `app-debug.apk` without
     modifying the existing Linux or Windows jobs.

## Alternatives considered

- **Thin Kotlin `AppCompatActivity` + AndroidX dependencies** — pulls Kotlin
  stdlib and AndroidX libraries into every Gradle sync and APK, increasing APK
  size and build latency while hiding `ANativeActivity` / `AInputQueue`
  callbacks needed by [[T229 Android platform]]. `NativeActivity` (with an
  optional tiny plain-Java subclass in T229 if SAF requires it) keeps zero
  Maven UI dependencies.
- **Checking in `gradle-wrapper.jar`** — violates `.gitattributes` and
  `tests/ci.rs` (`gitattributes_keeps_lf_and_binary_goldens`) unless `.jar` is
  added as a tracked binary extension, and commits an opaque binary blob to the
  repository. Pinning `gradle-wrapper.properties` and invoking `./gradlew` when
  a local wrapper jar exists or system `gradle` otherwise keeps git 100% text.
- **Separate `crates/draw-android` crate for the `cdylib`** — would break the
  five-crate workspace guard in [[ADR-T132-1 Workspace of five crates with unsafe levels]]
  (`tests/unsafe_levels.rs` and `tests/deps.rs`) for no technical gain.
- **Enabling `pdf` by default** — would alter desktop builds and dependency
  graphs once [[T233 PDF pages as backgrounds]] adds PDF support.

## Consequences

- `cargo ndk -t arm64-v8a -p 26 -o packaging/android/app/src/main/jniLibs build --lib`
  produces `libdraw.so` ready for Gradle `:app:assembleDebug`.
- Desktop builds (`Linux`, `Windows`), `scripts/check.sh`, `tests/deps.rs`,
  `tests/unsafe_levels.rs`, and the 20 MiB desktop binary limit remain
  untouched.
- Local developers without `gradle-wrapper.jar` need `gradle` on `PATH` (or to
  run `gradle wrapper` once locally, ignored by `packaging/android/.gitignore`).
- `tests/android.rs` statically and dynamically validates the ADR, `Cargo.toml`,
  Gradle project, `AndroidManifest.xml`, `scripts/android.sh`, and CI `android`
  job on Linux.

## Rollback plan

Write a rollback ADR amending/reverting `ADR-T227-1` and `git revert` the T227
commits to remove `packaging/android/`, `scripts/android.sh`, the `android` CI
job, `[features]`/`[lib]` changes in `Cargo.toml`, and `tests/android.rs`. No
desktop code or file formats depend on T227.
