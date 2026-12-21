---
id: T229
title: Android platform
status: ready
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

## Spec

- **AC-1 (Platform architecture ADR)** — Add `docs/decisions/ADR-T229-1 Android Platform backend and lifecycle.md` (status `accepted`) recording the chosen activity/NDK glue (`NativeActivity` + `android_native_app_glue` or thin Kotlin/Java activity), unsafe boundary documented under [[Unsafe primitives]], EGL/GLES 3.0 reuse of [[ADR-T145-1 GL context, function table and Gpu over OpenGL ES 3.0]], surface loss handling via [[ADR-T189-2 Device loss in the Gpu trait]], and Storage Access Framework (SAF) file open/save contract.
- **AC-2 (`Platform` implementation skeleton & pure state machine)** — Create `crates/draw-sys/src/android/` (`mod.rs`, `lifecycle.rs`, `egl.rs`, `storage.rs`, `input.rs` stub for T230, `keymap.rs`) with `#[cfg(target_os = "android")]` gating all Android/NDK calls so Linux and Windows builds do not change. Keep lifecycle state transitions (create/start/resume/pause/stop/term-window/init-window/gain-focus/lost-focus/low-memory/config-changed), safe-area inset math, and key mapping as pure, host-testable Rust functions compiled and unit-tested on Linux.
- **AC-3 (EGL surface on `ANativeWindow`)** — Create/destroy the EGL window surface on `APP_CMD_INIT_WINDOW` / `APP_CMD_TERM_WINDOW` reusing the existing OpenGL ES 3.0 backend in `crates/draw-gfx` unchanged. Map surface destruction and recreation to `Gpu` device loss ([[ADR-T189-2 Device loss in the Gpu trait]]) so GPU caches rebuild cleanly on resume.
- **AC-4 (Lifecycle & autosave on pause)** — Pause/stop flushes the active document/autosave before yielding; low-memory trims optional caches; rotation/resize emits `InputEvent::Resize` with updated pixel size and density scale factor (`dpi_scale`), plus safe-area insets for system bars/cutouts.
- **AC-5 (Storage & keyboard/mouse baseline)** — Default documents folder points to app-private external/files storage; expose clean hooks for SAF document open/save. Translate Android `AKeyEvent` (hardware Bluetooth keyboard) and mouse `AMotionEvent` into existing `RawEvent` / `InputEvent` values so the desktop-style controls work as a first input.
- **AC-6 (Host tests & desktop isolation)** — Pure lifecycle, keymap, inset, and storage-path logic are covered by unit tests that run on Linux via `scripts/check.sh`. When the Android NDK is absent locally, Android-only FFI modules stay strictly `#[cfg(target_os = "android")]` and must compile cleanly when checked in CI. `src/shell/backend.rs` wires the Android backend behind `#[cfg(target_os = "android")]`.

## Out of scope

- Touch and stylus pressure/tilt/palm-rejection gestures (T230).
- Touch UI chrome (T231).
- On-screen soft keyboard / IME bridge (`K1`, deferred to follow-up task).

## Files owned

- `crates/draw-sys/src/android/`
- `crates/draw-sys/src/lib.rs` (android module export)
- `crates/draw-sys/Cargo.toml` (target-gated Android deps if any, per ADR-T229-1)
- `src/shell/backend.rs` (Android platform wiring)
- `docs/decisions/ADR-T229-1*.md`
- `docs/tasks/T229 Android platform.md`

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
