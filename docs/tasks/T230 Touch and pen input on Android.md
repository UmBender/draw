---
id: T230
title: Touch and pen input on Android
status: ready
wave: 103
branch: task/T230-touch-and-pen-input-on-android
depends_on: [T229, T226]
adrs: []
feature: ""
tutorial: ""
tags: [task, android, input, pen]
---

# T230 Touch and pen input on Android

## Goal

Pen and fingers drive draw on the tablet: `AMotionEvent` becomes `RawEvent` with tool type, pressure, tilt, historical samples, hover and the stylus button. The gesture set and the pen and finger roles are the ones accepted in [[T226 Tablet interaction proposal]].

Part of the Android port, planned on 2026-12-19: [[T226 Tablet interaction proposal]] comes first, then T227–T233. The spec step of each task turns the draft below into acceptance criteria with tests.

## Known facts (2026-12-19)

- Target device: Lenovo Tab M11 (TB330FU), Android 15 (ZUI 17), Mali-G52 (OpenGL ES 3.2), with its stylus. The owner writes maths by hand there today, in Nebo.
- What already carries over: the headless core ([[ADR-0003 Headless core and thin shell]]), the `Gpu` and `Platform` traits ([[ADR-T140-1 The Gpu and Platform traits]]), the OpenGL ES 3.0 backend over EGL ([[ADR-T145-1 GL context, function table and Gpu over OpenGL ES 3.0]]), pen pressure ([[ADR-T35-2 Pressure as per-point width factors on pen strokes]]), pen samples in `RawEvent` ([[ADR-T162-1 RawEvent carries the backend records and the pen samples]]) and device loss ([[ADR-T189-2 Device loss in the Gpu trait]]).
- Rules that hold: no new crate in a desktop build unless an ADR allows it ([[ADR-0014 Minimal dependencies and no unsafe]]); the file format promise ([[ADR-T108-1 The draw file format and its promise]]); the redraw budgets ([[ADR-T24-5 Redraw budgets]]); the binary limit ([[ADR-T82-1 Shipped binary limit of 20 MiB]]); Linux and Windows behaviour does not change.

## Spec

Implements every accepted input and gesture idea from [[Tablet interaction proposal]]: **`P1`**, **`P2`**, **`P3`**, **`P4`**, **`G1`**, **`G2`**, **`G4`**.

- **AC-1 (`P1` — Pen draws, finger pans and zooms)** — In stylus-aware mode (default on Android), `TOOL_TYPE_STYLUS` / `TOOL_TYPE_ERASER` drive the active drawing/editing tool, while `TOOL_TYPE_FINGER` navigates (1-finger pan, 2-finger pan/pinch). Expose a `finger_draws: bool` toggle (default `false`, wired from `M3` in T231) so a user without a stylus can draw with a finger.
- **AC-2 (`P2` — Stylus barrel button & flipped eraser end)** — Holding `BUTTON_STYLUS_PRIMARY` or using `TOOL_TYPE_ERASER` temporarily switches to the eraser for the duration of the stroke and restores the previous tool on lift (matching desktop right-drag erase semantics).
- **AC-3 (`P3` — Hardware and software palm rejection)** — Honour `ACTION_CANCEL` (cancelling any accidental finger pan/gesture cleanly without leaving stray marks) and ignore finger touches while the pen is hovering, down, or within a short post-lift grace window (e.g. 300–500 ms, configurable constant). Multi-touch palm contacts above a size/touch-major threshold are ignored.
- **AC-4 (`P4` — Hover cursor & historical high-rate samples)** — `AMotionEvent` decoding preserves every historical sample (`getHistoricalX/Y/Pressure/AxisValue`) with pressure and tilt (`AXIS_TILT`, `AXIS_ORIENTATION`) in `RawEvent` ([[ADR-T162-1 RawEvent carries the backend records and the pen samples]]). `ACTION_HOVER_MOVE` / `ACTION_HOVER_EXIT` update a subtle hover cursor position on the canvas.
- **AC-5 (`G1` — Two-finger pinch zoom and pan)** — Two-finger touch smoothly pans and pinch-zooms around the midpoint using the cached document layer ([[ADR-T26-1 Pan and zoom without re-rendering]]), clamping zoom to the existing `Zoom` bounds.
- **AC-6 (`G2` — Two-finger tap undo & three-finger tap redo)** — Quick 2-finger tap (short duration, minimal movement, no pen active) triggers `Command::Undo`; quick 3-finger tap triggers `Command::Redo`. Neither conflicts with pinch-zoom drags.
- **AC-7 (`G4` — Hold-at-end stroke shape recognition)** — Holding the pen tip still (within a small radius) for ~350 ms at the end of a stroke before lifting triggers `Command::RecognizeShape` ([[ADR-T109-1 Shape recognition on Z]], [[ADR-T117-1 Scored shape recognition with looser limits]]) with subtle visual confirmation (no new recognition algorithm).
- **AC-8 (Pure state machine & host unit tests)** — Implement touch/pen arbitration, palm rejection timer, pinch-zoom math, 2/3-finger tap classifier, and hold-at-end detector as pure, platform-independent Rust modules tested thoroughly on Linux (`cargo test` / `scripts/check.sh`). Desktop mouse/pen behaviour does not change.

## Out of scope

- Floating dock toolbar, selection bar, palette, page drawer, and safe-zone UI chrome (T231).
- Long-press context menu (`G3`, deferred as `later`).
- On-screen keyboard / IME (`K1`, deferred as `later`).
- Handwriting-to-TeX (`K2`, `rejected`).

## Files owned

- `crates/draw-sys/src/android/input.rs`
- `src/shell/input_map.rs`
- `src/shell/tablet.rs` (or new `src/shell/touch.rs` + `src/shell/mod.rs`)
- `src/shell/app.rs` (routing touch/pen events & hover cursor)
- `docs/decisions/ADR-T230-1*.md` (if needed for gesture/arbitration contract)
- `docs/tasks/T230 Touch and pen input on Android.md`

## Subtasks (one commit each)

- [ ] spec — `docs(T230): …`
- [ ] tests — `test(T230): …`
- [ ] models — `feat(T230): …`
- [ ] behaviour — `feat(T230): …`
- [ ] quality — `chore(T230): …`
- [ ] docs — `docs(T230): …`

## Learning path

Settled in the spec step.

## Log
