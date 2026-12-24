---
id: T232
title: Stroke times and session mode
status: todo
wave: 105
branch: task/T232-stroke-times-and-session-mode
depends_on: [T228, T229, T264]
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

## Amendment (2026-12-24)

From [[Study and exam proposal#What T232 needs to change]] (ideas D1, D2 and D3, verdict `later`).
Where it differs from the draft above, this holds. **Do not start before the owner asks for it**: the
study tool has to be in use first.

- **Split in two at the spec step.** Stroke times (core, any system) come first, then the link
  (Android). They are useful apart, and strokes made without times stay without.
- **Stroke times.** Version 3 of the document, written only when a stroke has times, and times are
  recorded only in a session. Every other drawing keeps version 1 or 2. Say what happens to the time
  of erased strokes, or the time spent writing comes out too short.
- **No result on exit.** An app opened beside another one cannot return a result, and draw stays
  open for the whole session. The study tool lends draw addresses to write to, never paths, and draw
  writes at each page change and when it is paused.
- **Messages while open.** *Go to this question* arrives with draw closed or open, and is handled
  when the pen is up. The intent is received as in [[T264 Open and receive files from other apps]].
- **Pages.** A PDF opened as in [[T254 Solve a list in PDF]], or a blank page headed with the reference
  of the question. No PNG as background.
- **Picture of the page (D3).** The whole-page image of [[T243 Whole-page image]], written to the lent
  address. Making it must not delay the next page: measure it.
- **Open for the owner:** the page turns by itself or asks, and one page per question or one long page.
- The flags for the desktop stay, to test the link without a tablet.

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

- 2026-12-24 — Amended from the study and exam proposal ([[T273 Study and exam feedback and plan]]).
