---
id: T231
title: Touch interface
status: todo
wave: 104
branch: task/T231-touch-interface
depends_on: [T230, T226]
adrs: []
feature: ""
tutorial: ""
tags: [task, android, ui]
---

# T231 Touch interface

## Goal

Every command that [[T226 Tablet interaction proposal]] marks as needing a touch path has one: the tool bar, colours, widths, the command palette and the dialogs work with fingers and pen, with targets large enough for touch, and the desktop UI does not get worse.

Part of the Android port, planned on 2026-12-19: [[T226 Tablet interaction proposal]] comes first, then T227–T233. The spec step of each task turns the draft below into acceptance criteria with tests.

## Known facts (2026-12-19)

- Target device: Lenovo Tab M11 (TB330FU), Android 15 (ZUI 17), Mali-G52 (OpenGL ES 3.2), with its stylus. The owner writes maths by hand there today, in Nebo.
- What already carries over: the headless core ([[ADR-0003 Headless core and thin shell]]), the `Gpu` and `Platform` traits ([[ADR-T140-1 The Gpu and Platform traits]]), the OpenGL ES 3.0 backend over EGL ([[ADR-T145-1 GL context, function table and Gpu over OpenGL ES 3.0]]), pen pressure ([[ADR-T35-2 Pressure as per-point width factors on pen strokes]]), pen samples in `RawEvent` ([[ADR-T162-1 RawEvent carries the backend records and the pen samples]]) and device loss ([[ADR-T189-2 Device loss in the Gpu trait]]).
- Rules that hold: no new crate in a desktop build unless an ADR allows it ([[ADR-0014 Minimal dependencies and no unsafe]]); the file format promise ([[ADR-T108-1 The draw file format and its promise]]); the redraw budgets ([[ADR-T24-5 Redraw budgets]]); the binary limit ([[ADR-T82-1 Shipped binary limit of 20 MiB]]); Linux and Windows behaviour does not change.

## Spec (draft)

- The accepted ideas of the proposal, one acceptance criterion each.
- Hit target sizes and spacing for touch, scaled by screen density.
- Text and TeX entry with the on-screen keyboard, if the proposal accepts it.

## Out of scope

- New drawing features unrelated to touch.

## Files owned

- `crates/draw-app` UI modules touched by the accepted ideas

## Subtasks (one commit each)

- [ ] spec — `docs(T231): …`
- [ ] tests — `test(T231): …`
- [ ] models — `feat(T231): …`
- [ ] behaviour — `feat(T231): …`
- [ ] quality — `chore(T231): …`
- [ ] docs — `docs(T231): …`

## Learning path

Settled in the spec step.

## Log
