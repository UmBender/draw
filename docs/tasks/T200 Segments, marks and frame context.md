---
id: T200
title: Segments, marks and frame context
status: ready
wave: 84
branch: task/T200-segments-marks-frame-context
depends_on: []
adrs: []
feature: "[[Diagnostics log]]"
tutorial: ""
tags: [task, diagnostics]
---

# T200 Segments, marks and frame context

## Goal

The diagnostics know the situation each frame was drawn in, and sum the
whole session into segments with frame time histograms, split by marks the
user drops and by changes of zoom band, tool, page and document size
(idea D1 of the [[Diagnostics 2 proposal]]).

## Known facts (2026-12-01)

- `Event::Frame` has the redraw kind, CPU time and shape count; nothing in
  `src/shell/diag/` records the zoom.
- The ring (4 096 records) covered 22 s to 57 s in the dumps measured;
  see the proposal's table. So sums are kept as the session runs, not
  computed from the ring.
- A record is at most 32 bytes and pushing it allocates nothing
  (ADR-T47-1).
- `Ctrl+Shift+L` is the dump chord (`DUMP_CHORD`, `app.rs`).
- [[T187 Windows ADRs and portable seams]] also edits `app.rs`,
  `diag/mod.rs` and `main.rs`: do not run the two in parallel.

## Spec

Draft; the spec step names the final tests, picks the mark chord (checked
against the keymap) and writes the ADR (amending ADR-T47-1). The owner's
answers to the proposal's decisions are recorded in it.

- **AC-1** — Every frame record carries the zoom, and a record is still at
  most 32 bytes.
- **AC-2** — Zoom bands and document size bands are pure functions with
  property tests (every finite value falls in exactly one band).
- **AC-3** — A mark gets the next number, shows it on screen, writes a
  `draw.log` line with zoom, shapes, tool and page, and records an event.
  It works in every mode and changes nothing in the document.
- **AC-4** — A segment ends at a mark, or when zoom band, tool, page or
  size band changes and holds for a stated time; shorter passes do not
  split it.
- **AC-5** — A segment keeps its start, length, reason, context ranges,
  and per redraw kind the frame count, a fixed-bucket histogram (p50, p95
  within one bucket), the maximum and the count over 16 ms.
- **AC-6** — The list of segments is bounded; when full, the oldest are
  merged into one `earlier` row and the report says so.
- **AC-7** — Recording a frame allocates nothing.
- **AC-8** — Frame time is recorded split into CPU work and submit plus
  present where the backend can tell them apart; the spec step states
  what each number includes.
- **AC-9** — Repeated tablet tool added and removed lines in `draw.log`
  are collapsed into a count.
- **AC-10** — No typed text enters a mark or a segment.

## Out of scope

- The report file and comparison (T201), the export (T202), replay.
- Named marks (the owner chose numbered marks only).

## Files owned

- `src/shell/diag/**`
- `src/shell/app.rs`, `src/shell/recording.rs`
- `docs/features/Diagnostics log.md`, the ADRs this task writes
- this note

## Subtasks (one commit each)

- [ ] spec — `docs(T200): specify segments, marks and frame context`
- [ ] tests — `test(T200): add failing tests for segments and marks`
- [ ] models — `feat(T200): add segment and mark types`
- [ ] behaviour — `feat(T200): record context, marks and segments`
- [ ] quality — `chore(T200): pass clippy and rustfmt`
- [ ] docs — `docs(T200): document marks and segments`

## Log

- 2026-12-01 — written from the Diagnostics 2 proposal (owner's request);
  `todo` until the owner gave the verdicts.
- 2026-12-01 — verdicts given: `ready`.
