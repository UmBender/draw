---
id: T227
title: Android build and CI
status: review
wave: 101
branch: task/T227-android-build-and-ci
depends_on: []
adrs: [ADR-T227-1]
feature: ""
tutorial: ""
tags: [task, android, build, ci]
---

# T227 Android build and CI

## Goal

draw builds for `aarch64-linux-android` in CI with `cargo-ndk`, and a minimal Gradle project in `packaging/android/` turns the library into an installable debug APK. A `pdf` cargo feature exists and is off by default, so the desktop builds do not change.

Part of the Android port, planned on 2026-12-19: [[T226 Tablet interaction proposal]] comes first, then T227–T233. The spec step of each task turns the draft below into acceptance criteria with tests.

## Known facts (2026-12-19)

- Target device: Lenovo Tab M11 (TB330FU), Android 15 (ZUI 17), Mali-G52 (OpenGL ES 3.2), with its stylus. The owner writes maths by hand there today, in Nebo.
- What already carries over: the headless core ([[ADR-0003 Headless core and thin shell]]), the `Gpu` and `Platform` traits ([[ADR-T140-1 The Gpu and Platform traits]]), the OpenGL ES 3.0 backend over EGL ([[ADR-T145-1 GL context, function table and Gpu over OpenGL ES 3.0]]), pen pressure ([[ADR-T35-2 Pressure as per-point width factors on pen strokes]]), pen samples in `RawEvent` ([[ADR-T162-1 RawEvent carries the backend records and the pen samples]]) and device loss ([[ADR-T189-2 Device loss in the Gpu trait]]).
- Rules that hold: no new crate in a desktop build unless an ADR allows it ([[ADR-0014 Minimal dependencies and no unsafe]]); the file format promise ([[ADR-T108-1 The draw file format and its promise]]); the redraw budgets ([[ADR-T24-5 Redraw budgets]]); the binary limit ([[ADR-T82-1 Shipped binary limit of 20 MiB]]); Linux and Windows behaviour does not change.

## Spec

- **AC-1 (Toolchain ADR)** — Add `docs/decisions/ADR-T227-1 Android build toolchain and APK packaging.md` (status `accepted`) recording: `aarch64-linux-android` target (`arm64-v8a`), pinned NDK `27.2.12479018` (r27c) and API levels (`minSdk = 26`, `compileSdk = 35`, `targetSdk = 35` for Lenovo Tab M11 / Android 15), `cargo-ndk` (`4.1.2`), Gradle `8.11.1` / AGP `8.7.3` (wrapper properties without committing binary `gradle-wrapper.jar`), `android.app.NativeActivity` entry point with `android.app.lib_name = "draw"`, `[lib] crate-type = ["rlib", "cdylib"]`, and keeping desktop builds unchanged under [[ADR-0014 Minimal dependencies and no unsafe]] and [[ADR-T82-1 Shipped binary limit of 20 MiB]].
  - Tests (`tests/android.rs`): `adr_t227_1_exists_and_records_toolchain_contract`.
- **AC-2 (`pdf` feature gate and `cdylib` target)** — Declare `[features]` with `default = []` and `pdf = []` (off by default, empty until [[T233 PDF pages as backgrounds]]) and `[lib] crate-type = ["rlib", "cdylib"]` in root `Cargo.toml`. `scripts/check.sh`, `tests/deps.rs`, `tests/unsafe_levels.rs`, and desktop builds stay unaffected.
  - Tests (`tests/android.rs`): `cargo_toml_declares_pdf_feature_off_by_default`, `cargo_toml_declares_rlib_and_cdylib`.
- **AC-3 (Android Gradle project & manifest)** — Add `packaging/android/` with Gradle wrapper metadata (`gradle/wrapper/gradle-wrapper.properties` pinning Gradle `8.11.1`), `settings.gradle.kts`, `build.gradle.kts` (pinning AGP `8.7.3`), `app/build.gradle.kts` (`applicationId = "io.github.umbender.draw"`, `compileSdk = 35`, `minSdk = 26`, `targetSdk = 35`, `arm64-v8a` ABI filter, debug signing config without committed binary keystore), `app/proguard-rules.pro`, `packaging/android/.gitignore` (ignoring `.gradle/`, `build/`, `app/build/`, `app/src/main/jniLibs/`, `local.properties`), `app/src/main/AndroidManifest.xml` (`android.app.NativeActivity`, `android.app.lib_name = "draw"`, `MAIN`/`LAUNCHER` intent filter, portrait/landscape + resizable support, OpenGL ES 3.0 `uses-feature`, no `INTERNET` or legacy `WRITE_EXTERNAL_STORAGE` permissions), and pure-XML resources (`strings.xml`, `themes.xml`, API 26+ adaptive launcher icon drawables/mipmaps).
  - Tests (`tests/android.rs`): `android_gradle_project_files_exist_and_pin_versions`, `android_manifest_is_well_formed_xml_with_activity_and_features`.
- **AC-4 (CI workflow job)** — Add an `android` job in `.github/workflows/ci.yml` (`runs-on: ubuntu-latest`, SHA-pinned actions only, read-only permissions) that installs `aarch64-linux-android`, NDK `27.2.12479018` + SDK 35, and `cargo-ndk 4.1.2`, builds `libdraw.so` with `RUSTFLAGS="-D warnings"` and assembles the debug APK via `scripts/android.sh build`, and uploads `packaging/android/app/build/outputs/apk/debug/app-debug.apk` as artifact `android-debug-apk`. Existing Linux/Windows/coverage/msrv/site jobs remain untouched.
  - Tests (`tests/android.rs`): `ci_android_job_builds_and_uploads_debug_apk`, plus existing `tests/ci.rs` guards (`workflow_actions_are_pinned_to_full_sha`, `workflow_permissions_are_read_only`).
- **AC-5 (Build/install script)** — Add `scripts/android.sh` (executable, `#!/usr/bin/env bash`, `set -euo pipefail`) with subcommands `check`, `build`, `install`, `log`, and `--help` that auto-detects `ANDROID_HOME`/`ANDROID_NDK_HOME`, invokes `cargo-ndk` (`-t arm64-v8a -P 26`, `RUSTFLAGS="${RUSTFLAGS:--D warnings}"`), Gradle (`./gradlew` if local wrapper jar exists, else system `gradle`), and `adb`, failing with clear actionable stderr messages when any prerequisite tool or env var is missing.
  - Tests (`tests/android.rs`): `android_script_has_valid_bash_syntax_and_strict_mode`, `android_script_supports_all_subcommands_and_reports_missing_tools`.
- **AC-6 (Linux-testable checks)** — All checks in `tests/android.rs` run cleanly under `scripts/check.sh` on Linux (with `#[cfg(target_os = "linux")]` guarding only Unix executable-bit and bash-execution tests so Windows CI stays green), and `cargo ndk -t arm64-v8a -P 26 check --lib` passes locally.

## Out of scope

- Running anything on the device beyond the packaging skeleton (T229).
- PDF rendering implementation (T233).
- Touch/pen input (T230) and touch UI (T231).

## Files owned

- `packaging/android/`
- `.github/workflows/` (Android job only)
- `Cargo.toml` (`[features]`, `[lib]` / Android target cfg only)
- `scripts/android.sh`
- `tests/android.rs`
- `docs/decisions/ADR-T227-1*.md`
- `docs/tasks/T227 Android build and CI.md`

## Subtasks (one commit each)

- [x] spec — `docs(T227): specify Android build and CI acceptance criteria`
- [x] tests — `test(T227): add failing tests for Android build, packaging, and CI`
- [x] models — skipped (no new Rust data models or traits; T227 is build, packaging, and CI configuration only)
- [x] behaviour — `feat(T227): add Android Gradle project, cargo-ndk script, and CI job`
- [x] quality — `chore(T227): verify quality gates pass` (all gates green, no code changes needed)
- [x] docs — `docs(T227): finalize task note and mark for review`

## Learning path

None (`feature: ""`, `tutorial: ""`): T227 is build, packaging, and CI infrastructure; user-facing Android runtime behaviour begins in [[T229 Android platform]].

## Log

- 2026-12-20 — Created branch `task/T227-android-build-and-ci` from `main`, wrote [[ADR-T227-1 Android build toolchain and APK packaging]], and refined AC-1..AC-6 with concrete tests in `tests/android.rs`.
- 2026-12-20 — UNATTENDED CHOICE: Added new test file `tests/android.rs` to *Files owned* so AC-6 Linux-testable checks live in their own integration test without editing unowned `tests/ci.rs` or `tests/packaging.rs`.
- 2026-12-20 — UNATTENDED CHOICE: Chose `android.app.NativeActivity` (zero Java/AndroidX dependencies, matching [[T229 Android platform]]'s `ANativeWindow`/`AInputQueue` design), pure-XML API 26+ adaptive launcher icons, and `gradle-wrapper.properties` without committing binary `gradle-wrapper.jar` (keeping all tracked files compatible with `.gitattributes` and `tests/ci.rs::gitattributes_keeps_lf_and_binary_goldens`).
- 2026-12-20 — UNATTENDED CHOICE: Denied warnings on Android builds via `RUSTFLAGS="-D warnings"` (per AC-4) rather than `cargo clippy --target aarch64-linux-android`, because `src/shell/render.rs` and `src/shell/ui_text.rs` (outside T227's *Files owned*) currently trigger `clippy::missing_const_for_thread_local` on the Android target.
- 2026-12-20 — Skipped `models` step: T227 adds no Rust types, structs, enums, or trait signatures.
- 2026-12-20 — Added failing integration tests in `tests/android.rs` covering AC-1..AC-6 (`1 passed; 7 failed` as expected before implementation; `cargo fmt` and Linux/Windows `cargo clippy --test android -D warnings` clean).
- 2026-12-20 — Implemented T227 behaviour: `[lib] crate-type = ["rlib", "cdylib"]` and dormant `[features] pdf = []` in `Cargo.toml`, `packaging/android/` Gradle 8.11.1 / AGP 8.7.3 skeleton (`NativeActivity`, API 26..35, `arm64-v8a`, pure-XML adaptive icon and resources), `.github/workflows/ci.yml` `android` job, and `scripts/android.sh`. Fixed `-p 26` to `-P 26` in `scripts/android.sh`, `tests/android.rs`, and AC-5/AC-6 because `cargo-ndk 4.1.2` uses `-P`/`--platform` while `-p` passes through to Cargo as `--package` (verified locally with `cargo ndk -t arm64-v8a -P 26 check --lib`).
- 2026-12-20 — Quality step: ran `scripts/check.sh` (format, clippy, clippy-windows, workspace tests including `tests/android.rs`, `tests/ci.rs`, `tests/deps.rs`, `tests/unsafe_levels.rs`, compile-fail, and rustdoc) and `cargo ndk -t arm64-v8a -P 26 check --lib`; all gates passed on the first run with no code changes or refactoring needed.
- 2026-12-20 — Docs step: verified AC-1..AC-6, `ADR-T227-1` (`status: accepted`), files owned (`git diff --name-only main..HEAD` stays strictly within *Files owned*; no shared indexes modified), and clean commit history; no feature or tutorial note applies (`feature: ""`, `tutorial: ""`, infrastructure-only task). Re-verified `scripts/check.sh` green and set `status: review`. Manual checks for owner: verify the `android` CI job on push, and test `scripts/android.sh build` + `scripts/android.sh install` on the Lenovo Tab M11 (TB330FU, Android 15) once `T229` adds the `android_main` entry point (note: frozen `ADR-T227-1` prose cites `-p 26`, while `scripts/android.sh` and `tests/android.rs` use `-P 26` required by `cargo-ndk 4.1.2`).
