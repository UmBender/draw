---
id: T232
title: Stroke times and session mode
status: todo
wave: 105
branch: task/T232-stroke-times-and-session-mode
depends_on: [T228, T229]
adrs: []
feature: ""
tutorial: ""
tags: [task, core, format, android]
---

# T232 Stroke times and session mode

## Goal

Each stroke records when it started and ended, saved in the document, and draw has a session mode: another app opens draw with a background page and an output file, and on exit draw saves the document and a PNG. This is what lets a study app measure writing time per question.

Part of the Android port, planned on 2026-12-19: [[T226 Tablet interaction proposal]] comes first, then T227–T233. The spec step of each task turns the draft below into acceptance criteria with tests.

## Known facts (2026-12-19)

- Target device: Lenovo Tab M11 (TB330FU), Android 15 (ZUI 17), Mali-G52 (OpenGL ES 3.2), with its stylus. The owner writes maths by hand there today, in Nebo.
- What already carries over: the headless core ([[ADR-0003 Headless core and thin shell]]), the `Gpu` and `Platform` traits ([[ADR-T140-1 The Gpu and Platform traits]]), the OpenGL ES 3.0 backend over EGL ([[ADR-T145-1 GL context, function table and Gpu over OpenGL ES 3.0]]), pen pressure ([[ADR-T35-2 Pressure as per-point width factors on pen strokes]]), pen samples in `RawEvent` ([[ADR-T162-1 RawEvent carries the backend records and the pen samples]]) and device loss ([[ADR-T189-2 Device loss in the Gpu trait]]).
- Rules that hold: no new crate in a desktop build unless an ADR allows it ([[ADR-0014 Minimal dependencies and no unsafe]]); the file format promise ([[ADR-T108-1 The draw file format and its promise]]); the redraw budgets ([[ADR-T24-5 Redraw budgets]]); the binary limit ([[ADR-T82-1 Shipped binary limit of 20 MiB]]); Linux and Windows behaviour does not change.

## Spec (draft)

- Core and format: start and end time per stroke, optional field, old files unchanged; an ADR.
- Session mode on Android: an `Intent` with the background (PNG, later a PDF page), the output paths and an id; draw returns a result to the caller on exit.
- Session mode on the desktop: the same through command-line flags, so it is testable.
- Times are wall-clock UTC in milliseconds; no other data about the user is stored.

## Out of scope

- Analysing the times (that is the caller's job).

## Files owned

- `crates/draw-core` (model, format)
- `crates/draw-sys/src/android/` (intent)
- `crates/draw-app` (flags)

## Subtasks (one commit each)

- [ ] spec — `docs(T232): …`
- [ ] tests — `test(T232): …`
- [ ] models — `feat(T232): …`
- [ ] behaviour — `feat(T232): …`
- [ ] quality — `chore(T232): …`
- [ ] docs — `docs(T232): …`

## Learning path

Settled in the spec step.

## Log
