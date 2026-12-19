---
id: T227
title: Android build and CI
status: todo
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

## Spec (draft)

- CI job that builds the Android target and fails on warnings, like the other targets.
- `packaging/android/`: Gradle wrapper, manifest with a `NativeActivity` (or the activity chosen in the spec), app id, icon, signing for debug only.
- A script or `just` recipe that builds and installs the APK over `adb`.
- `pdf` feature declared, off by default, empty until [[T233 PDF pages as backgrounds]].
- An ADR for the toolchain (NDK version, minimum API level, `cargo-ndk`, Gradle) and for whatever it adds outside cargo.

## Out of scope

- Running anything on the device beyond an empty window (T229).

## Files owned

- `packaging/android/`
- CI workflow files
- `Cargo.toml` features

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
