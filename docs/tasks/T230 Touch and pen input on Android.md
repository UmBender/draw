---
id: T230
title: Touch and pen input on Android
status: todo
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

## Spec (draft)

- Pen strokes keep every historical sample, with pressure and tilt ([[ADR-T162-1 RawEvent carries the backend records and the pen samples]]).
- Stylus button and eraser tool erase, as the proposal decides.
- Hover shows the cursor; palm rejection ignores fingers while the pen is near or down.
- Fingers: pan and pinch zoom; tap gestures for undo and redo as accepted.
- Latency budget for the pen (input to screen) measured on the device.

## Out of scope

- Tool bar and menus (T231).

## Files owned

- `crates/draw-sys/src/android/input*`
- gesture handling in the shell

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
