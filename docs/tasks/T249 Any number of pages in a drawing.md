---
id: T249
title: Any number of pages in a drawing
status: todo
wave: 119
branch: task/T249-any-number-of-pages-in-a-drawing
depends_on: [T248]
adrs: []
feature: ""
tutorial: ""
tags: [task, android, ui]
---

# T249 Any number of pages in a drawing

## Goal

A drawing holds as many pages as it needs, up to 500, in memory, in the file and in the snapshots. The interfaces stay as they are.

Idea `L2` of [[Tablet flows proposal]]; the decisions of the owner are there.
The screens to follow are in `docs/proposals/tablet-flows-prototype.html`
([[T238 Tablet flow prototype]]).

## Known facts (2026-12-22)

- Uses today: `ids.rs:7`, `editor.rs` (slots, `write_file`, `read_file`, `read_pages`), `machine/regions.rs`, `markdown.rs`, `toolbar.rs`, `tablet_ui.rs`.
- The Markdown converter may now use more than six pages: keep its present result for up to six.
- Needs an ADR that amends [[ADR-T108-1 The draw file format and its promise]] and [[ADR-T116-1 Nine pages swapped into the editor]]. Version 2 is not released until the whole plan is: T252 and T255 may still add records to it.
- Rules that hold: no new crate ([[ADR-0014 Minimal dependencies and no unsafe]]), `unsafe` only in `draw-sys`, the redraw budgets ([[ADR-T24-5 Redraw budgets]]), and Linux and Windows keep behaving as they do.

## Spec

The spec step may rename or add tests; it may not drop a criterion.

- **AC-1** — **Model.** The pages are a list that starts with one page and grows; `PAGE_COUNT` is replaced by a limit of 500. Each page keeps its own undo history, view and selection.
  *Test:* `core::editor::tests::pages_grow_up_to_the_limit`
- **AC-2** — **Desktop unchanged.** `Alt+1` to `Alt+6` and the six buttons still reach the first six pages; going to one that does not exist yet adds the blank pages up to it.
  *Test:* `core::editor::tests::go_to_page_adds_the_missing_pages`
- **AC-3** — **File version 2.** Holds the number of pages, blank ones included. Version 1 files load as before and `tests/files/v1.draw` does not change.
  *Test:* `version_two_keeps_every_page` (tests/files.rs)
- **AC-4** — **Older builds.** A drawing that version 1 can hold exactly is still written as version 1, so older builds keep reading it; the rest is version 2, which they refuse with a message.
  *Test:* `core::file::tests::smallest_version_that_fits_is_written`
- **AC-5** — **Snapshots.** The snapshot format follows; snapshots of the previous version still load.
  *Test:* `core::snapshot::tests::previous_snapshot_version_loads`
- **AC-6** — **Damaged files.** Too many pages, repeated or out-of-order indexes and wrong counts are refused with the line. The fuzz targets cover version 2.
  *Test:* `core::file::tests::bad_page_lists_are_refused`

## Out of scope

- Adding, moving and deleting pages: [[T250 Page operations]]. Interface: [[T251 Page buttons and Pages panel]].

## Files owned

- `crates/draw-types/src/ids.rs`
- `crates/draw-core/src/core/` (`editor.rs`, `file.rs`, `snapshot.rs`, `markdown.rs`)
- `crates/draw-core/src/machine/`
- `src/shell/toolbar.rs`, `src/shell/tablet_ui.rs` (keep compiling)
- `src/shell/drawings.rs` (number of pages)
- `tests/files.rs`, `tests/files/v2.draw` (new)
- `tests/fuzz.rs`, `tests/snapshots.rs`, `tests/model.rs`

## Subtasks (one commit each)

- [ ] spec — `docs(T249): …`
- [ ] tests — `test(T249): …`
- [ ] models — `feat(T249): …`
- [ ] behaviour — `feat(T249): …`
- [ ] quality — `chore(T249): …`
- [ ] docs — `docs(T249): …`

## Learning path

Settled in the spec step.

## Log
