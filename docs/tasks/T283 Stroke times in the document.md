---
id: T283
title: Stroke times in the document
status: done
wave: 148
branch: task/T283-stroke-times-in-the-document
depends_on: [T249, T255]
adrs: [ADR-T283-1]
feature: "[[Stroke times]]"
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

The design is [[ADR-T283-1 Stroke times beside the shapes]].

- **AC-1** — **Recorded.** With recording on, a finished pen stroke has a start and an end, wall-clock UTC in milliseconds, with the end never before the start. Recording is off by default, and then no stroke has times. No times either when the clock was set at one end only, or for a cancelled stroke. The other tools record nothing.
  *Test:* `core::editor::tests::stroke_times_only_while_recording`, `core::editor::tests::stroke_times_need_both_ends_and_never_go_back`, `core::document::tests::stroke_times_stay_in_range`
- **AC-2** — **Kept.** Moving, restyling, restacking, undo and redo, and a snapshot keep the times of a stroke. Duplicating keeps those of the original; the copy, a pasted stroke and the strokes of a duplicated page have none. A snapshot is version 5 only with times, and undo after loading it still gives an erased stroke its times.
  *Test:* `core::editor::tests::stroke_times_survive_edits_and_undo`, `core::editor::tests::copies_have_no_stroke_times`, `core::snapshot::tests::stroke_times_round_trip_with_the_history`
- **AC-3** — **Format.** Version 3 of the document is written only when there are times. Without them the bytes are those of today, and versions 1 and 2 still load.
  *Test:* `tests/files.rs` `file_with_times_is_version_3`, `file_without_times_does_not_change`, fixture `tests/files/v3-times.draw`
- **AC-4** — **Erased strokes.** The time spent on strokes erased later is not lost: each page keeps the total writing time of its erased strokes, and undoing the erase takes it back. The same holds for a stroke turned into a shape. A saved file has the total and not the times of the erased strokes, and strokes erased after loading add to it.
  *Test:* `core::editor::tests::erased_strokes_leave_their_writing_time`, `core::editor::tests::recognized_stroke_leaves_its_writing_time`, `core::file::tests::erased_time_is_saved_as_one_number`
- **AC-5** — **Damaged times.** An end before its start, a number out of range, a missing or extra field, an id at or above `next-id`, ids that do not grow, or a time in an older version is refused with the line, as any damaged file.
  *Test:* `core::file::tests::bad_stroke_times_are_refused`

### Types and signatures

In `document.rs`:

- `pub const MAX_TIME_MS: u64 = 253_402_300_799_999;`
- `pub struct StrokeTimes { start_ms: u64, end_ms: u64 }` (private fields; `Debug, Clone, Copy, PartialEq, Eq`) with
  `pub fn new(start_ms: u64, end_ms: u64) -> Option<Self>` (`None` above `MAX_TIME_MS`; an end before the start becomes the start), `start_ms()`, `end_ms()` and `duration_ms()`, each `-> u64`.
- `Document` gets the table and the number read from a file. Both count in its `PartialEq`, and the table in `heap_bytes`.
- `pub fn stroke_times(&self, id: ShapeId) -> Option<StrokeTimes>`: only for a stroke that is in the document.
- `pub fn erased_ms(&self) -> u64`: the total of the page, at most `MAX_TIME_MS`.
- `pub(crate)`: `record_times(&mut self, ShapeId, StrokeTimes)`, `has_times(&self) -> bool`, `settle_times(&mut self)` (adds the erased entries to the number, for a save), `clear_times(&mut self)` (for a duplicated page), and what the reader and writer need.

In `editor.rs`: `pub fn set_wall_clock(&mut self, now_ms: Option<u64>)`. It passes the time to the state of the pen, so `ToolCtx` does not change. `file()` settles each page. `file_version` answers 3 and `snapshot_version` 5 only with times; a drawing that needed version 2 (or snapshot 4) and has no times keeps it, so neither may answer `VERSION` for it any more.

In `tools/pen.rs`: `State` keeps the clock and `LiveStroke` its start; the entry is recorded after the commit of the stroke succeeds and before a scribble removes it. Neither is written in a snapshot.

In `file.rs` `VERSION = 3`; in `snapshot.rs` `VERSION = 5`, with a flag of the `Reader` that allows `time` and `erased`, as `set_background_extras` does.

### Existing tests to update in the tests step

- `tests/files.rs` asserts `VERSION == 2`; `core::snapshot::tests::version_is_four` asserts version 4.
- Look at `src/shell/autosave.rs:934` and `src/shell/app.rs:6878`, which compare with `snapshot::VERSION`.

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

- [x] spec — `docs(T283): …`
- [x] tests — `test(T283): …`
- [x] models — `feat(T283): …`
- [x] behaviour — `feat(T283): …`
- [x] quality — `chore(T283): …`
- [x] docs — `docs(T283): …`

## Learning path

No tutorial: the task teaches no new Rust idea.

## Log

- 2026-12-30 — Split out of T232.
- 2026-12-30 — Spec written, with [[ADR-T283-1 Stroke times beside the shapes]].
- 2026-12-30 — UNATTENDED CHOICE: times are kept in a table beside the shapes, by id, and the erased total is computed from it. No field in `Shape`, no new edit.
- 2026-12-30 — UNATTENDED CHOICE: defaults of the plan used: a copy has no times, one erased total per page, a stroke turned into a shape gives its time to that total, snapshots get a new version only with times.
- 2026-12-30 — UNATTENDED CHOICE: an undone stroke counts as erased until it is redone, and the time of a scribble that erases counts too.
- 2026-12-30 — The plan says what happens to a stroke cut in parts by the eraser. The eraser of today removes whole strokes only, so there is no such case.
- 2026-12-30 — Tests written, never run: they fail to compile only for the names of *Types and signatures*. `tests/files.rs` now asserts file version 3, and `version_is_four` became `version_is_five`. The two shell tests need no change.
- 2026-12-30 — For the next steps: a page with only an erased total is not blank for a save (page 2 of the fixture), and `has_times` is true for a total alone.
- 2026-12-30 — The shell does not call `set_wall_clock` in this task: turning recording on belongs to T232.
- 2026-12-30 — Models written. Left for the behaviour step: the `todo!()` bodies in `document.rs` and `heap_bytes`; in `pen.rs`, the start on `Down` and the entry on `Up`; both `VERSION` constants with `file_version` and `snapshot_version`; the flag of the `Reader` and the `time` and `erased` records (`with_times`, `time_entries` and `settled_ms` are there for them); `settle_times` in `file()`, `clear_times` in a duplicated page, and a page with only a total is not blank.
- 2026-12-30 — Behaviour written. `Page::is_blank` needed no change: it compares the documents, and the total counts in that. No test was changed.
- 2026-12-30 — UNATTENDED CHOICE: `erased 0` in a file is accepted, though it is never written: the ADR does not list it as damage.
- 2026-12-30 — Left for the quality step: clippy, `cargo doc` and `scripts/check.sh`, not run yet. `tests/perf.rs` measured nothing: its 23 tests are ignored in a debug build.
- 2026-12-30 — Quality: `scripts/check.sh` is green, and so are the 23 budgets of `tests/perf.rs` in a release build. Clippy asked for a new name and a method path in two of the new tests; what they check did not change. Left: the docs step.
- 2026-12-30 — Docs: [[Stroke times]] written. Outside the files owned: [[Editor snapshots]] describes both formats, so it names file version 3 and snapshot version 5. No tutorial. `scripts/check.sh` is green.
