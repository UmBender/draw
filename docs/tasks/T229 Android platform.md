---
id: T229
title: Android platform
status: todo
wave: 102
branch: task/T229-android-platform
depends_on: [T227]
adrs: []
feature: ""
tutorial: ""
tags: [task, android, platform]
---

# T229 Android platform

## Goal

draw runs on the tablet: an implementation of `Platform` in `crates/draw-sys/src/android`, compiled only for `target_os = "android"`, opens a window, draws with OpenGL ES through EGL on the `ANativeWindow`, and survives the Android life cycle.

Part of the Android port, planned on 2026-12-19: [[T226 Tablet interaction proposal]] comes first, then T227–T233. The spec step of each task turns the draft below into acceptance criteria with tests.

## Known facts (2026-12-19)

- Target device: Lenovo Tab M11 (TB330FU), Android 15 (ZUI 17), Mali-G52 (OpenGL ES 3.2), with its stylus. The owner writes maths by hand there today, in Nebo.
- What already carries over: the headless core ([[ADR-0003 Headless core and thin shell]]), the `Gpu` and `Platform` traits ([[ADR-T140-1 The Gpu and Platform traits]]), the OpenGL ES 3.0 backend over EGL ([[ADR-T145-1 GL context, function table and Gpu over OpenGL ES 3.0]]), pen pressure ([[ADR-T35-2 Pressure as per-point width factors on pen strokes]]), pen samples in `RawEvent` ([[ADR-T162-1 RawEvent carries the backend records and the pen samples]]) and device loss ([[ADR-T189-2 Device loss in the Gpu trait]]).
- Rules that hold: no new crate in a desktop build unless an ADR allows it ([[ADR-0014 Minimal dependencies and no unsafe]]); the file format promise ([[ADR-T108-1 The draw file format and its promise]]); the redraw budgets ([[ADR-T24-5 Redraw budgets]]); the binary limit ([[ADR-T82-1 Shipped binary limit of 20 MiB]]); Linux and Windows behaviour does not change.

## Spec (draft)

- Activity glue chosen in the spec (`NativeActivity` with `android_native_app_glue` or a thin Java/Kotlin activity calling into Rust), recorded in an ADR, with the unsafe primitives under [[Unsafe primitives]].
- EGL surface on the native window; the GL backend unchanged.
- Life cycle: pause, resume, surface lost and recreated (device loss, [[ADR-T189-2 Device loss in the Gpu trait]]), rotation, low memory; the document is saved on pause.
- App folders: documents in app storage, plus open and save through the Android document picker (Storage Access Framework).
- Keyboard and mouse input work as on the desktop (a Bluetooth keyboard is a valid first input).

## Out of scope

- Touch and pen (T230).
- Touch UI (T231).

## Files owned

- `crates/draw-sys/src/android/`

## Subtasks (one commit each)

- [ ] spec — `docs(T229): …`
- [ ] tests — `test(T229): …`
- [ ] models — `feat(T229): …`
- [ ] behaviour — `feat(T229): …`
- [ ] quality — `chore(T229): …`
- [ ] docs — `docs(T229): …`

## Learning path

Settled in the spec step.

## Log
