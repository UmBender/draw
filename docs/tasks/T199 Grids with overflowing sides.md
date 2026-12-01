---
id: T199
title: Grids with overflowing sides
status: ready
wave: 83
branch: fix/grid-side-overflow
depends_on: []
adrs: []
feature: ""
tutorial: ""
tags: [task, bug]
---

# T199 Grids with overflowing sides

## Goal

No grid whose corners are finite but further apart than an `f32` holds
can put a `NaN` into the editor state, whether it comes from the grid
tool or from a `.draw` or `.snap` text. The three snapshot round-trip
properties of the fuzz suite pass with the case the Nightly found.

## Known facts (2026-12-01)

- The Nightly of 2026-11-27 (GitHub Actions run 46011085153, job
  `fuzz (20000 cases)`, commit `a141e3b`) failed in
  `snapshot_round_trip_continues_equal`,
  `pen_tap_snapshot_round_trip_continues_equal` and
  `snapshot_round_trip_with_page_switches` (`tests/fuzz.rs`). The later
  Nightlies up to 2026-11-30 passed; the case is not in
  `tests/fuzz.proptest-regressions`.
- Reproduced on `a141e3b` with the run's `fuzz-regressions` artifact:
  all three fail with `cargo test --release --test fuzz snapshot_round_trip`.
- The shrunk session of the pen-tap property, replayed event by event:
  Space-drag pans far away, the grid tool starts a drag, Space-drag pans
  again during it, which leaves a committed 4 × 4 grid from
  `(0, 1.552746e38)` to `(2006.5883, -2.3391115e38)`. Then the text tool
  clicks at the screen origin (event 13), inside that grid.
- Both corners are finite, so `Shape::is_finite` accepts the grid, but
  `b.y - a.y` is below `-f32::MAX` and is `-inf`. In `grid_cell_rect`
  (`shape.rs`) the cell height is then `-inf`, and `-inf * 0.0` for row
  0 is `NaN`. The open text edit gets `origin.y` and the cell frame's `y`
  equal to `NaN`.
- `Editor` equality then fails even against a clone of the same editor,
  since `NaN != NaN`. The failing cut is `0`: the failure does not show
  that saving or loading loses anything.
- `Shape` transforms already refuse such a grid (`sides_are_finite` plus
  finite bounds in `shape.rs`). Creation by drag does not check it, and
  by reading the code neither do `GridText::shape` (`tools/grid.rs`),
  the document's insert checks or the snapshot reader, which test
  `Shape::is_finite` only. Not tried: loading such a grid from a file.
- Reaching it by hand needs pans of about `1e38` world units; no report
  from real use.
- Not checked: whether lines, arrows, rectangles and ellipses with
  overflowing sides cause a similar fault. Their transforms refuse them
  too.
- `regression_T74_live_drag_at_infinity_round_trips` and
  `regression_T74_text_opened_at_infinity_round_trips` (`snapshot.rs`)
  keep live non-finite state on purpose and compare snapshot text. They
  must keep passing.

The proptest line of the new case (the artifact expires on GitHub), to
append to `tests/fuzz.proptest-regressions` in the regression step:

```text
cc e79ba49d41a83512f1615110f01c449fb7a7febcbca7abcc114ab1dea7643dcf # shrinks to session = [KeyDown { key: Space, mods: Modifiers { shift: false, ctrl: false, alt: false } }, PointerDown { pos: Vec2 { x: 0.0, y: 0.0 }, button: Left, mods: Modifiers { shift: false, ctrl: false, alt: false } }, PointerMove { pos: Vec2 { x: 0.0, y: -1.552746e38 }, mods: Modifiers { shift: false, ctrl: false, alt: false } }, KeyUp { key: Space, mods: Modifiers { shift: false, ctrl: false, alt: false } }, KeyDown { key: G, mods: Modifiers { shift: false, ctrl: false, alt: false } }, PointerDown { pos: Vec2 { x: 0.0, y: 0.0 }, button: Left, mods: Modifiers { shift: false, ctrl: false, alt: false } }, KeyDown { key: Digit0, mods: Modifiers { shift: false, ctrl: false, alt: false } }, KeyDown { key: Space, mods: Modifiers { shift: false, ctrl: false, alt: false } }, PointerDown { pos: Vec2 { x: 0.0, y: 0.0 }, button: Left, mods: Modifiers { shift: false, ctrl: false, alt: false } }, PointerMove { pos: Vec2 { x: 2006.5883, y: -2.3391115e38 }, mods: Modifiers { shift: false, ctrl: false, alt: false } }, PointerUp { pos: Vec2 { x: 2006.5883, y: -2.3391115e38 }, button: Left, mods: Modifiers { shift: false, ctrl: false, alt: false } }, KeyUp { key: Space, mods: Modifiers { shift: false, ctrl: false, alt: false } }, KeyDown { key: T, mods: Modifiers { shift: false, ctrl: false, alt: false } }, PointerDown { pos: Vec2 { x: 0.0, y: 0.0 }, button: Left, mods: Modifiers { shift: false, ctrl: false, alt: false } }, PointerUp { pos: Vec2 { x: 0.0, y: 0.0 }, button: Left, mods: Modifiers { shift: false, ctrl: false, alt: false } }, KeyDown { key: Escape, mods: Modifiers { shift: false, ctrl: false, alt: false } }], cut = Index(0)
```

## Spec

Draft; the spec step names the final tests. The proposed fix is at the
source: a grid is valid only if its sides and bounds are finite, the
rule transforms already apply. Guarding only the text tool would leave
the other users of the cell arithmetic exposed. The spec step confirms
this, decides whether the rule covers the other two-corner shapes, and
writes an ADR if it changes which files are accepted.

- **AC-1** — Regression: the minimal session leaves an editor equal to
  its own clone after every event, and the saved fuzz case passes.
  Tests: `regression_T199_text_on_an_overflowing_grid_stays_finite`,
  the three snapshot round-trip properties.
- **AC-2** — A grid drag or a text grid whose sides or bounds are not
  finite commits nothing.
  Tests: `grid_drag_with_overflowing_sides_commits_nothing`,
  `grid_text_with_overflowing_sides_is_none`.
- **AC-3** — A snapshot or `.draw` text holding such a grid is rejected
  with an error naming the line.
  Test: `snapshot_rejects_a_grid_with_overflowing_sides`.
- **AC-4** — The fuzz invariants require finite grid sides and bounds
  after every event (`check_invariants` in `tests/fuzz.rs`).

## Out of scope

- Limiting how far the camera pans.
- Changing `Editor` equality to accept `NaN`.

## Files owned

- `crates/draw-core/src/core/shape.rs`
- `crates/draw-core/src/core/tools/grid.rs`
- `crates/draw-core/src/core/document.rs`
- `crates/draw-core/src/core/snapshot.rs` (the shape check and its tests;
  [[T186 CRLF line endings in draw files]] edits `Reader::new` in this
  file, so do not run the two in parallel)
- `tests/fuzz.rs`, `tests/fuzz.proptest-regressions`
- the ADR this task writes, if any
- this note

## Subtasks (one commit each)

- [ ] spec — `docs(T199): specify grids with overflowing sides`
- [ ] regression — `test(T199): add regression test for overflowing grid sides`
- [ ] behaviour — `fix(T199): refuse grids with overflowing sides`
- [ ] quality — `chore(T199): pass clippy and rustfmt`
- [ ] docs — `docs(T199): update the notes`

No models step: no new type.

## Log

- 2026-12-01 — written from the failed Nightly of 2026-11-27 (owner's
  request); cause confirmed with a temporary probe test in a copy of the
  repository, not committed.
