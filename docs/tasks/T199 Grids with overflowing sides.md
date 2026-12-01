---
id: T199
title: Grids with overflowing sides
status: review
wave: 83
branch: fix/grid-side-overflow
depends_on: []
adrs: ["[[ADR-T199-1 Two-corner shapes need finite sides]]"]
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

Decided in [[ADR-T199-1 Two-corner shapes need finite sides]]: the rule
lives in `Shape::is_finite`, which the document, the tools and the
snapshot reader already call. It covers every two-corner shape, since
`text_frame` of a rectangle or an ellipse with an overflowing side
computes `inf - inf`, which is `NaN` too.

- **AC-1** — Regression: from the state just before the grid is
  committed, releasing the drag and clicking with the text tool leaves an
  editor equal to its own clone, and the saved fuzz case passes.
  Tests: `regression_T199_text_on_an_overflowing_grid_stays_finite`
  (`tests/snapshots.rs`), the three snapshot round-trip properties.
- **AC-2** — A two-corner shape whose sides are not finite is not a finite
  shape; a grid also needs finite bounds. A grid drag and a text grid like
  that commit nothing.
  Tests: `two_corner_shapes_with_overflowing_sides_are_not_finite`,
  `grid_with_overflowing_index_band_is_not_finite` (`shape.rs`),
  `grid_drag_with_overflowing_sides_commits_nothing`,
  `grid_text_with_overflowing_sides_is_none` (`tools/grid.rs`).
- **AC-3** — A snapshot or `.draw` text holding such a shape is rejected
  with an error naming the line.
  Test: `snapshot_rejects_a_shape_with_overflowing_sides`
  (`snapshot.rs`).
- **AC-4** — The fuzz invariants require finite sides after every event
  (`check_invariants` in `tests/fuzz.rs`, through `Shape::is_finite`).

## Out of scope

- Limiting how far the camera pans.
- Changing `Editor` equality to accept `NaN`.

## Files owned

- `crates/draw-core/src/core/shape.rs`
- `crates/draw-core/src/core/tools/grid.rs`
- `crates/draw-core/src/core/recognize.rs`
- `crates/draw-core/src/core/tools/select.rs` (inputs of two tests only)
- `crates/draw-core/src/core/document.rs`
- `crates/draw-core/src/core/snapshot.rs` (the shape check and its tests;
  [[T186 CRLF line endings in draw files]] edits `Reader::new` in this
  file, so do not run the two in parallel)
- `tests/fuzz.rs`, `tests/fuzz.proptest-regressions`
- `tests/snapshots.rs`,
  `tests/snapshots/regressions/T199-text-on-overflowing-grid.snap`
- the ADR this task writes, if any
- this note

## Subtasks (one commit each)

- [x] spec — `docs(T199): specify grids with overflowing sides`
- [x] regression — `test(T199): add regression test for overflowing grid sides`
- [x] behaviour — `fix(T199): refuse grids with overflowing sides`
- [x] quality — `chore(T199): pass clippy and rustfmt`
- [x] docs — `docs(T199): update the notes`

No models step: no new type.

## Log

- 2026-12-01 — written from the failed Nightly of 2026-11-27 (owner's
  request); cause confirmed with a temporary probe test in a copy of the
  repository, not committed.
- 2026-12-01 — implementation: shape recognition was a producer the plan
  missed (`recognize` could fit a shape with overflowing sides), so
  `recognize.rs` joined the owned files. Two tests of `select.rs` put such
  shapes in a document; only their inputs changed. No models step.
- 2026-12-01 — `scripts/check.sh` green on the behaviour commit; no
  separate quality commit, nothing changed. No feature note or tutorial.
