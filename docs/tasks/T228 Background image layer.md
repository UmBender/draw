---
id: T228
title: Background image layer
status: todo
wave: 101
branch: task/T228-background-image-layer
depends_on: []
adrs: []
feature: ""
tutorial: ""
tags: [task, core, gpu, format]
---

# T228 Background image layer

## Goal

A document can hold a locked image behind the strokes: a page to write on. It is drawn under every shape, does not move with selection, is saved in the `.draw` file and exported with the drawing. It works on the desktop too, so it can be built and tested before the Android port.

Part of the Android port, planned on 2026-12-19: [[T226 Tablet interaction proposal]] comes first, then T227–T233. The spec step of each task turns the draft below into acceptance criteria with tests.

## Known facts (2026-12-19)

- Target device: Lenovo Tab M11 (TB330FU), Android 15 (ZUI 17), Mali-G52 (OpenGL ES 3.2), with its stylus. The owner writes maths by hand there today, in Nebo.
- What already carries over: the headless core ([[ADR-0003 Headless core and thin shell]]), the `Gpu` and `Platform` traits ([[ADR-T140-1 The Gpu and Platform traits]]), the OpenGL ES 3.0 backend over EGL ([[ADR-T145-1 GL context, function table and Gpu over OpenGL ES 3.0]]), pen pressure ([[ADR-T35-2 Pressure as per-point width factors on pen strokes]]), pen samples in `RawEvent` ([[ADR-T162-1 RawEvent carries the backend records and the pen samples]]) and device loss ([[ADR-T189-2 Device loss in the Gpu trait]]).
- Rules that hold: no new crate in a desktop build unless an ADR allows it ([[ADR-0014 Minimal dependencies and no unsafe]]); the file format promise ([[ADR-T108-1 The draw file format and its promise]]); the redraw budgets ([[ADR-T24-5 Redraw budgets]]); the binary limit ([[ADR-T82-1 Shipped binary limit of 20 MiB]]); Linux and Windows behaviour does not change.

## Spec (draft)

- Core: a background layer in the document model (image, position, scale, locked), with undo.
- GPU: the image as a texture on both backends, inside the redraw budgets.
- Format: a new optional field under the file format promise ([[ADR-T108-1 The draw file format and its promise]]); old files open unchanged; an ADR for the field.
- Command line: open a PNG as the background of a new file.
- Export to PNG and SVG includes the background.

## Out of scope

- PDF (T233).
- Several backgrounds per document, beyond what pages need.

## Files owned

- `crates/draw-core` (model, format)
- `crates/draw-gfx` (texture)

## Subtasks (one commit each)

- [ ] spec — `docs(T228): …`
- [ ] tests — `test(T228): …`
- [ ] models — `feat(T228): …`
- [ ] behaviour — `feat(T228): …`
- [ ] quality — `chore(T228): …`
- [ ] docs — `docs(T228): …`

## Learning path

Settled in the spec step.

## Log
