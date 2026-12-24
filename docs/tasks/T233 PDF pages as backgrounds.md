---
id: T233
title: PDF pages as backgrounds
status: ready
wave: 106
branch: task/T233-pdf-pages-as-backgrounds
depends_on: [T228, T227, T254]
adrs: []
feature: ""
tutorial: ""
tags: [task, pdf, android, format]
---

# T233 PDF pages as backgrounds

## Goal

**Reduced on 2026-12-22 to the desktop** ([[T239 Plan the tablet flow tasks]]): on
Android the system draws the pages, without a library ([[T253 PDF pages from Android]],
[[T254 Solve a list in PDF]]). What is left here is a renderer for Linux and Windows
behind the same page chooser.

draw opens a PDF and uses each page as a background ([[T228 Background image layer]]), one page per document page, behind the `pdf` feature. Exports and the session mode accept a PDF page.

Part of the Android port, planned on 2026-12-19: [[T226 Tablet interaction proposal]] comes first, then T227–T233. The spec step of each task turns the draft below into acceptance criteria with tests.

## Known facts (2026-12-19)

- Target device: Lenovo Tab M11 (TB330FU), Android 15 (ZUI 17), Mali-G52 (OpenGL ES 3.2), with its stylus. The owner writes maths by hand there today, in Nebo.
- What already carries over: the headless core ([[ADR-0003 Headless core and thin shell]]), the `Gpu` and `Platform` traits ([[ADR-T140-1 The Gpu and Platform traits]]), the OpenGL ES 3.0 backend over EGL ([[ADR-T145-1 GL context, function table and Gpu over OpenGL ES 3.0]]), pen pressure ([[ADR-T35-2 Pressure as per-point width factors on pen strokes]]), pen samples in `RawEvent` ([[ADR-T162-1 RawEvent carries the backend records and the pen samples]]) and device loss ([[ADR-T189-2 Device loss in the Gpu trait]]).
- Rules that hold: no new crate in a desktop build unless an ADR allows it ([[ADR-0014 Minimal dependencies and no unsafe]]); the file format promise ([[ADR-T108-1 The draw file format and its promise]]); the redraw budgets ([[ADR-T24-5 Redraw budgets]]); the binary limit ([[ADR-T82-1 Shipped binary limit of 20 MiB]]); Linux and Windows behaviour does not change.

## Spec (draft)

- Renderer chosen in the spec, with an ADR under [[ADR-0014 Minimal dependencies and no unsafe]]. Candidate: pdfium (`pdfium-render` with a prebuilt `libpdfium.so`), which runs on Android and Linux and is BSD/Apache licensed; MuPDF is AGPL and draw is MIT, so it is out.
- Pages rendered at the screen density and cached; zoom renders again.
- Feature off by default.

## Out of scope

- Editing the PDF itself; saving annotations back into the PDF.

## Files owned

- the module behind the `pdf` feature

## Subtasks (one commit each)

- [ ] spec — `docs(T233): …`
- [ ] tests — `test(T233): …`
- [ ] models — `feat(T233): …`
- [ ] behaviour — `feat(T233): …`
- [ ] quality — `chore(T233): …`
- [ ] docs — `docs(T233): …`

## Learning path

Settled in the spec step.

## Log

- 2026-12-22 — Reduced to the desktop; the Android library and `packaging/android/` leave the scope.
