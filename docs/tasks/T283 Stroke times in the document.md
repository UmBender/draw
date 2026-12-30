---
id: T283
title: Stroke times in the document
status: ready
wave: 148
branch: task/T283-stroke-times-in-the-document
depends_on: [T249, T255]
adrs: []
feature: ""
tutorial: ""
tags: [task, core, format]
---

# T283 Stroke times in the document

## Goal

In a session, each pen stroke records when it started and ended, and the document keeps it. A study
tool can then tell how long the writing of a question took. First half of
[[T232 Stroke times and session mode]], split on 2026-12-30 at the request of the owner.

## Known facts (2026-12-30)

- The core has no clock: the shell gives it the time ([[ADR-0003 Headless core and thin shell]]).
- The document file is at version 2 and is written as version 1 when that holds the drawing exactly (`Editor::file_version`, [[ADR-T249-1 Any number of pages and the smallest version that holds them]]). The reader takes fields by position, and an older build refuses a version it does not know.
- Editor snapshots carry the undo history and have a version of their own (`snapshot.rs`).
- Rules that hold: no new crate in a default build ([[ADR-0014 Minimal dependencies and no unsafe]]), `unsafe` only in `draw-sys`, the file format promise ([[ADR-T108-1 The draw file format and its promise]]), the redraw budgets ([[ADR-T24-5 Redraw budgets]]), the binary limit ([[ADR-T82-1 Shipped binary limit of 20 MiB]]), and Linux and Windows keep behaving as they do.

## Spec

The spec step names the types and may rename or add tests; it may not drop a criterion.

- **AC-1** — **Recorded.** With recording on, a finished pen stroke has a start and an end, wall-clock UTC in milliseconds, with the end never before the start. Recording is off by default, and then no stroke has times.
  *Test:* `core::editor::tests::stroke_times_only_while_recording`
- **AC-2** — **Kept.** Moving, restyling, duplicating, undo and redo, and a snapshot keep the times of a stroke; what a copy gets is decided in the ADR.
  *Test:* `core::editor::tests::stroke_times_survive_edits_and_undo`
- **AC-3** — **Format.** Version 3 of the document is written only when there are times. Without them the bytes are those of today, and versions 1 and 2 still load.
  *Test:* `tests/files.rs` `file_with_times_is_version_3`, `file_without_times_does_not_change`, fixture `tests/files/v3-times.draw`
- **AC-4** — **Erased strokes.** The time spent on strokes erased later is not lost: each page keeps the total writing time of its erased strokes, and undoing the erase takes it back.
  *Test:* `core::editor::tests::erased_strokes_leave_their_writing_time`
- **AC-5** — **Damaged times.** An end before its start, a number out of range or a missing field is refused with the line, as any damaged file.
  *Test:* `core::file::tests::bad_stroke_times_are_refused`

## Out of scope

- Turning recording on from the interface or the command line ([[T232 Stroke times and session mode]]).
- Analysing or showing the times. No other data about the person is stored.

## Files owned

- `crates/draw-core/src/core/shape.rs`, `crates/draw-core/src/core/document.rs`
- `crates/draw-core/src/core/editor.rs`, `crates/draw-core/src/core/history.rs`
- `crates/draw-core/src/core/file.rs`, `crates/draw-core/src/core/snapshot.rs`
- `crates/draw-core/src/core/tools/` (pen)
- `tests/files.rs`, `tests/files/`
- the ADR this task writes

## Subtasks (one commit each)

- [ ] spec — `docs(T283): …`
- [ ] tests — `test(T283): …`
- [ ] models — `feat(T283): …`
- [ ] behaviour — `feat(T283): …`
- [ ] quality — `chore(T283): …`
- [ ] docs — `docs(T283): …`

## Learning path

Settled in the spec step.

## Log

- 2026-12-30 — Split out of T232.
