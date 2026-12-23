---
id: T249
title: Any number of pages in a drawing
status: review
wave: 119
branch: task/T249-any-number-of-pages-in-a-drawing
depends_on: [T248]
adrs: [ADR-T249-1]
feature: "[[Infinite canvas, pan and zoom]]"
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

The format and the rules are in
[[ADR-T249-1 Any number of pages and the smallest version that holds them]].

- **AC-1** — **Model.** The pages are a list that starts with one page and grows; `PAGE_COUNT` is replaced by a limit of 500. Each page keeps its own undo history, view and selection.
  *Tests:*
  - `core::editor::tests::pages_grow_up_to_the_limit`: a new editor has `page_count() == 1`; page `PAGE_LIMIT - 1` can be reached and gives 500 pages; `PAGE_LIMIT` and `usize::MAX` change nothing.
  - `core::editor::tests::pages_past_the_sixth_keep_their_own_state`: shapes, undo, view and selection of pages 1 and 8.
  - `ids::tests` in `draw-types`: `PageIx` holds every index below 500 and refuses 500.
- **AC-2** — **Desktop unchanged.** `Alt+1` to `Alt+6` and the six buttons still reach the first six pages; going to one that does not exist yet adds the blank pages up to it.
  *Tests:*
  - `core::editor::tests::go_to_page_adds_the_missing_pages`: page 4 of a new drawing gives 4 pages; going back keeps the 4; no undo step is made.
  - `shell::toolbar::tests`: the strip has `PAGE_BUTTONS` = 6 buttons with 1 and with 8 pages.
  - `shell::tablet_ui::tests::page_step_and_label_follow_a_long_drawing`: with 1 page the label is `1/6` as before; with 8 pages it is `n/8`, *Next* goes from 6 to 7 and is disabled on 8; the drawer keeps six tiles.
  - `core::markdown::tests`: the tests of today pass with `PAGE_BUTTONS` in place of `PAGE_COUNT`.
- **AC-3** — **File version 2.** Holds the number of pages, blank ones included. Version 1 files load as before and `tests/files/v1.draw` does not change.
  *Tests (tests/files.rs):*
  - `version_two_keeps_every_page`: `tests/files/v2.draw` (8 pages, the 3rd current, shapes on 1, 3 and 7, the 8th blank) loads with 8 pages and is saved with the same bytes.
  - `v1_fixture_loads`: also has 3 pages.
  - `core::file::tests::page_count_is_read_from_the_head`: `total` in version 2; in version 1 the larger of `count` and the current page (`v1.draw` gives 3).
- **AC-4** — **Older builds.** A drawing that version 1 can hold exactly is still written as version 1, so older builds keep reading it; the rest is version 2, which they refuse with a message.
  *Tests:*
  - `core::file::tests::smallest_version_that_fits_is_written`: version 1 for a new drawing, for a last page that is current or drawn on, and for a sixth page; version 2 for a blank last page that is not current, and for a seventh page. Each text loads with the same number of pages and is written again with the same bytes.
  - `newer_version_is_refused` (tests/files.rs): `VERSION + 1`, with the version in the message.
- **AC-5** — **Snapshots.** The snapshot format follows; snapshots of the previous version still load.
  *Tests (`core::snapshot::tests`):*
  - `previous_snapshot_version_loads`: a literal version 3 text loads with the pages up to the last stored or current one.
  - `smallest_snapshot_version_is_written`: version 3 or 4 by the rule of the file; both round trip to an equal editor. No committed `.snap` changes.
  - `version_is_four` (was `version_is_three`); `version_two_still_loads` stays.
  - `bad_page_totals_are_refused`: `total` of 0, above 500, or not above `current` or an index.
- **AC-6** — **Damaged files.** Too many pages, repeated or out-of-order indexes and wrong counts are refused with the line. The fuzz targets cover version 2.
  *Tests:*
  - `core::file::tests::bad_page_lists_are_refused`: checks the line of the error for `total 0`, `total 501`, `current` = `total`, `count` > `total`, an index = `total`, a repeated index, a lower index, one `[page]` too few and one too many; version 1 still refuses a seventh page and a `total` record.
  - `file_round_trip_keeps_any_number_of_pages` and `file_v2_mutated_or_truncated_text_is_total` (tests/fuzz.rs).

### Types and signatures

- `draw_types::ids`: `pub const PAGE_LIMIT: usize = 500;` replaces `PAGE_COUNT`; `PageIx` holds a `u16`.
- `core::editor`:
  - `pub const PAGE_LIMIT: usize` (from `ids`) and `pub const PAGE_BUTTONS: usize = 6;` replace `PAGE_COUNT`.
  - `const FIXED_PAGES: usize = 6;`: the most pages of file version 1 and of snapshot versions 2 and 3. Not the same thing as `PAGE_BUTTONS`.
  - `pub fn page_count(&self) -> usize`: 1 to `PAGE_LIMIT`, always above `page()`.
  - `pub(crate) fn file_version(&self) -> u32` and `pub(crate) fn snapshot_version(&self) -> u32`: the smallest version that holds the state.
  - `write_file` and `write_snapshot` take the version to write.
- `machine::Pages`: `slots` has one entry per page, so it is never empty and `current < slots.len()`; `Pages::new()` has one. `pub fn count(&self) -> usize`. A `None` slot is a blank page or the current one, as today.
- `core::file::VERSION` = 2; `core::snapshot::VERSION` = 4, `MIN_VERSION` = 2.
- `page_document(n)` stays `None` for a blank page that is not current; `page_count` tells it from a page that does not exist.

### Callers to change

- `toolbar.rs`: `PAGE_BUTTONS`.
- `tablet_ui.rs`: `PAGE_BUTTONS` for the tiles; `editor.page_count().max(PAGE_BUTTONS)` for the label and for the end of *Next*.
- `drawing_store.rs` (is the drawing empty) and `drawings_screen.rs` (first page with something, for the preview): `0..editor.page_count()`. A drawing whose only content is past page 6 is not empty.
- `src/shell/file.rs`: its test of a newer file uses `draw-file 2`; use `VERSION + 1`.
- `tests/model.rs`: stays at the six pages that keys reach.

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
- Added in the spec step, because they use `PAGE_COUNT` or pin version 2 as too new: `src/shell/drawing_store.rs`, `src/shell/drawings_screen.rs`, `src/shell/file.rs`

## Subtasks (one commit each)

- [x] spec — `docs(T249): …`
- [x] tests — `test(T249): …`
- [x] models — `feat(T249): …`
- [x] behaviour — `feat(T249): …`
- [x] quality — `chore(T249): …`
- [x] docs — `docs(T249): …`

## Learning path

No tutorial: the task teaches no new Rust idea. The docs step updates
[[Editor snapshots]] and the notes that say a drawing has six pages.

## Log

- 2026-12-23 — Spec refined, [[ADR-T249-1 Any number of pages and the smallest version that holds them]] added. Branch starts from `task/T248-drawing-menu-on-the-name` (batch).
- 2026-12-23 — UNATTENDED CHOICE: snapshots follow the rule of the file (version 3 when it holds the state, version 4 otherwise), so no committed `.snap` changes.
- 2026-12-23 — UNATTENDED CHOICE: the Markdown converter stays at six pages, because the desktop cannot reach a seventh.
- 2026-12-23 — UNATTENDED CHOICE: in the list of drawings, a version 1 file counts as the larger of its `count` and its current page; the head does not say more.
- 2026-12-23 — For the owner to know: on the desktop, looking at a blank page after the last used one and going back makes the saved file version 2, which older builds refuse. It follows from the decisions in the plan; see *Consequences* in the ADR.
- 2026-12-23 — Failing tests committed. They do not compile until the models step adds `PAGE_LIMIT`, `PAGE_BUTTONS`, `page_count`, `file_version` and `snapshot_version`; with temporary stubs of those they compiled and failed on the missing behaviour. `drawing_on_a_far_page_gets_a_file` passed with the stubs, because page 8 was refused and the line went to page 1: it guards the `0..PAGE_COUNT` loop of `drawing_store.rs` once the pages grow.
- 2026-12-23 — Models committed; every caller uses the new names, so the shell files are done. Left for the behaviour step, all in `draw-core`: `Pages::new` and `empty_pages` still make `FIXED_PAGES` slots and `go_to_page` does not grow them; `file_version` and `snapshot_version` are stubs that give `VERSION`, still 1 and 3; `total` is neither written nor read (`write_file`, `read_file`, `write_pages`, `read_pages`, `DocFile::page_count`); the module comments of `file.rs` and `snapshot.rs`. Remove the two `allow(clippy::unused_self)` with the stubs.
- 2026-12-23 — Behaviour committed: the pages grow, `total` is written and read, and both formats pick the smallest version. `snapshot::read_page_range` reads `current` and `total` for the file and the snapshot; `file::read_pages_head` serves both `read_file` and `DocFile::page_count`. Left: the quality step (`scripts/check.sh`), then the docs step.
- 2026-12-23 — Quality committed: `scripts/check.sh` and `scripts/android.sh check` are green. Clippy asked for two changes in test code (a type alias in `file.rs`, `split_inclusive` in `snapshot.rs`); what the tests check is the same. Left: the docs step.
- 2026-12-23 — Docs: [[Editor snapshots]] (file version 2, snapshot version 4), [[Infinite canvas, pan and zoom]], [[Touch interface]] and [[Background image layer]] updated, and one constant name in the tutorial of the touch interface; no tutorial. Status `review`.
