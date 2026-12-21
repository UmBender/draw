---
id: T227
title: Android build and CI
status: ready
wave: 101
branch: task/T227-android-build-and-ci
depends_on: []
adrs: []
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

- **AC-1 (Toolchain ADR)** — Add `docs/decisions/ADR-T227-1 Android build toolchain and APK packaging.md` (status `accepted`) recording: `aarch64-linux-android` target, pinned NDK version and minimum API level (`minSdk = 26`, `targetSdk = 35` for Lenovo Tab M11 / Android 15), `cargo-ndk`, Gradle/AGP versions, `NativeActivity` entry point (or thin `AppCompatActivity` calling into Rust), `cdylib` crate setup, and keeping desktop builds unchanged under [[ADR-0014 Minimal dependencies and no unsafe]] and [[ADR-T82-1 Shipped binary limit of 20 MiB]].
- **AC-2 (`pdf` feature gate)** — Declare `pdf = []` in `Cargo.toml` (off by default, empty until [[T233 PDF pages as backgrounds]]). `scripts/check.sh` and desktop builds are unaffected.
- **AC-3 (Android library target & Gradle project)** — Add `packaging/android/` with Gradle wrapper metadata, `settings.gradle.kts`, `build.gradle.kts`, `app/build.gradle.kts`, `AndroidManifest.xml` (app id, label, icon, landscape/portrait orientation support, `minSdk` / `targetSdk`, debug-only signing config), and `proguard`/resource files needed to turn `libdraw.so` into a debug APK.
- **AC-4 (CI workflow job)** — Add an `android` job in `.github/workflows/` that installs the NDK / `aarch64-linux-android` target / `cargo-ndk`, builds with warnings denied (`RUSTFLAGS="-D warnings"` or clippy for the target), packages a debug APK with Gradle, and uploads it as an artifact. Do not alter existing Linux/Windows jobs.
- **AC-5 (Build/install script)** — Add `scripts/android.sh` (executable, `set -euo pipefail`) with subcommands (`check`, `build`, `install`, `log`) that invokes `cargo-ndk`, Gradle, and `adb` cleanly, failing with clear messages when a prerequisite tool is missing.
- **AC-6 (Linux-testable checks)** — Unit/integration checks validate `Cargo.toml` (`pdf` feature exists and is not in `default`), `packaging/android/app/src/main/AndroidManifest.xml` (well-formed XML, activity and permissions), `scripts/android.sh` syntax (`bash -n`), and CI YAML structure. `scripts/check.sh` stays green.

## Out of scope

- Running anything on the device beyond the packaging skeleton (T229).
- PDF rendering implementation (T233).
- Touch/pen input (T230) and touch UI (T231).

## Files owned

- `packaging/android/`
- `.github/workflows/` (Android job only)
- `Cargo.toml` (`[features]`, `[lib]` / Android target cfg only)
- `scripts/android.sh`
- `docs/decisions/ADR-T227-1*.md`
- `docs/tasks/T227 Android build and CI.md`

## Subtasks (one commit each)

- [ ] spec — `docs(T227): …`
- [ ] tests — `test(T227): …`
- [ ] models — `feat(T227): …`
- [ ] behaviour — `feat(T227): …`
- [ ] quality — `chore(T227): …`
- [ ] docs — `docs(T227): …`

## Learning path

Settled in the spec step.

## Log
