---
id: T268
title: Scribble to erase
status: review
wave: 138
branch: task/T268-scribble-to-erase
depends_on: [T117, T267]
adrs: [ADR-T268-1]
feature: "[[Editing tools]]"
tutorial: ""
tags: [task, eraser, pen]
---

# T268 Scribble to erase

## Goal

With the pen tool, scribbling over something already drawn erases it: when the pen is
lifted, the scribble and the drawings under it disappear, as in Nebo. No change of tool.

## Known facts (2026-12-24)

- Requested by the owner. [[Tablet interaction proposal]] lists the gesture in Nebo as
  "scratch-out gesture over ink".
- A pen stroke is committed on `Up` in `core::tools::pen::on_pointer`, as one `tx_insert`.
  That is the place to decide; the mouse, the pen and the finger all go through it.
- `core::recognize` turns the last stroke into a shape only on `Z`, and rejects scribbles
  ([[ADR-T109-1 Shape recognition on Z]], [[ADR-T117-1 Scored shape recognition with looser limits]]).
  Here nothing is pressed, so a wrong guess destroys work: when in doubt, the stroke stays ink.
- The eraser already skips locked shapes and images; `tx_remove` skips locked ids.
- Strokes that look like a scribble and are not: `m`, `w`, `z`, a sigma, a spring or wave,
  hatching inside a cell or a rectangle, a word in joined handwriting, going over a line
  twice to make it thicker.

## Decisions

The owner accepted the recommended options on 2026-12-24:
[[ADR-T268-1 A dense back-and-forth pen stroke erases]].

1. **What is a scribble.** Recommended: a dense back-and-forth stroke, with at least 5
   sharp reversals along one main direction, and a path several times longer than the
   box it covers. Measured on the shape of the stroke, not on its speed: the core has no
   clock. The limits are `pub const`s, tuned on a corpus as in T117.
2. **What is under it.** Recommended: a shape goes when at least half of its outline is
   inside the area the scribble covers. A long line or a large rectangle that the scribble
   only crosses stays, so a number can be scribbled out of a table without losing the table.
3. **Nothing under it.** The stroke stays as normal ink.
4. **Undo.** Recommended: two steps, the stroke and then the erasure. The first `Ctrl+Z`
   gives back the drawings and leaves the scribble as ink, so a wrong guess costs one undo
   and loses nothing; the second removes the scribble.
5. **Turning it off.** Recommended: always on in this task. A switch belongs with the
   options of the pen ([[T262 Tool options on a second tap]]) and
   [[T260 Settings that are remembered]].

## Spec

- **AC-1** — **A scribble is recognised.** Horizontal, vertical and slanted scribbles, small
  and large, neat and hurried, are recognised at any zoom. The corpus is generated in the
  tests, with a stated amount of noise.
  *Tests:* `core::scribble::tests::{scribbles_in_every_direction_are_recognised, hurried_scribbles_are_recognised, zoom_does_not_change_the_answer}`
- **AC-2** — **Writing is not.** Every stroke of the list in *Known facts* stays ink, also
  over other drawings, and so do the lines, boxes and circles that `Z` recognises. Hatching
  that is as dense as a scribble is told apart only by what is under it (AC-3).
  *Tests:* `core::scribble::tests::{letters_are_not_scribbles, waves_and_springs_are_not_scribbles, shapes_for_z_are_not_scribbles, degenerate_strokes_are_not_scribbles}`
- **AC-3** — **It erases what it covers.** On `Up`, the scribble and every shape it covers
  are gone, of any kind: strokes, shapes, text. A shape it only crosses stays.
  *Tests:* `core::tools::pen::tests::{scribble_erases_the_shapes_it_covers, scribble_keeps_a_shape_it_only_crosses, hatching_in_a_cell_keeps_the_cell}`
- **AC-4** — **Over nothing it is ink.** A scribble that covers no shape is committed as a
  stroke, exactly as today.
  *Test:* `core::tools::pen::tests::scribble_over_nothing_stays_ink`
- **AC-5** — **Protected things stay.** Locked shapes, images and page backgrounds are never
  erased, and do not count as something under the scribble.
  *Test:* `core::tools::pen::tests::scribble_skips_locked_shapes_and_images`
- **AC-6** — **Undo gives everything back**, with the same ids, order and style, and redo
  erases again.
  *Tests:* `core::editor::tests::{undo_after_a_scribble_gives_the_drawings_back, redo_after_a_scribble_erases_again}`
- **AC-7** — **No surprise in the rest.** `Z` right after a scribble that erased does
  nothing, a cancelled stroke erases nothing, and lifting the pen on a page of 10 000 shapes
  stays within the 16 ms of a full redraw ([[ADR-T24-5 Redraw budgets]]).
  *Tests:* `core::editor::tests::{z_after_a_scribble_does_nothing, cancelled_scribble_erases_nothing}`, `tests/perf.rs::perf_scribble_over_10k_shapes_is_under_16ms`, and in `tests/fuzz.rs` `scribble_sessions_keep_invariants_and_undo`.
- **AC-8** — **By hand on the tablet.** The owner writes a page of normal notes and formulas
  and nothing disappears, then scribbles out letters, words and shapes.

## Out of scope

- Erasing part of a stroke: whole shapes go, as with the eraser.
- Scribbling with a tool other than the pen.
- Showing what will be erased before the pen is lifted.
- A setting to turn it off (see decision 5).

## Files owned

- `crates/draw-core/src/core/scribble.rs` (new), `crates/draw-core/src/core/mod.rs` (module line)
- `crates/draw-core/src/core/tools/pen.rs`
- `crates/draw-core/src/core/editor.rs` (tests, and wiring if needed)
- `crates/draw-core/src/core/tools/eraser.rs` (`erasable` shared with the pen)
- `tests/fuzz.rs`, `tests/perf.rs`
- `docs/features/Editing tools.md`, `docs/features/Drawing tools.md`, `docs/features/Touch interface.md`
- this note, and new `ADR-T268-<n>` notes

## Subtasks (one commit each)

- [x] spec — `docs(T268): …`
- [x] tests — `test(T268): …`
- [x] models — `feat(T268): …`
- [x] behaviour — `feat(T268): …`
- [x] quality — `chore(T268): …`
- [x] docs — `docs(T268): …`

## Learning path

Settled in the spec step.

## Log

- 2026-12-24 — Written from a request of the owner.
- 2026-12-24 — The owner accepted the five decisions as recommended.
- 2026-12-24 — Models and behaviour are one commit: the new type is of no use alone. The
  signatures came with the tests, so that these compile.
- 2026-12-24 — Letters: a joined `mmm` moves on by 0.22 of a sweep, so the limit is 0.2.
- 2026-12-24 — A scribble over all of 10 000 shapes takes 12.8 ms on the laptop
  (`perf_scribble_over_10k_shapes_is_under_16ms`). Not measured on the tablet.
- 2026-12-24 — Quality: `scripts/check.sh` green after clippy asked for another form in the tests.
- 2026-12-24 — AC-8 is left for the owner: the corpus is generated, so real scribbles and
  real handwriting may still differ.
