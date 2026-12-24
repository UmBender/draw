---
id: T262
title: Tool options on a second tap
status: ready
wave: 132
branch: task/T262-tool-options-on-a-second-tap
depends_on: [T259]
adrs: []
feature: ""
tutorial: ""
tags: [task, android, ui]
---

# T262 Tool options on a second tap

## Goal

Tapping the tool in use opens its options beside it.

Idea `O3` of [[Tablet flows proposal]]; the decisions of the owner are there.
The screens to follow are in `docs/proposals/tablet-flows-prototype.html`
([[T238 Tablet flow prototype]]).

## Known facts (2026-12-22)

- Rules that hold: no new crate ([[ADR-0014 Minimal dependencies and no unsafe]]), `unsafe` only in `draw-sys`, the redraw budgets ([[ADR-T24-5 Redraw budgets]]), and Linux and Windows keep behaving as they do.

## Spec

The spec step may rename or add tests; it may not drop a criterion.

- **AC-1** — **Pen.** Width and smoothing.
  *Test:* `shell::tool_options::tests::pen_has_width_and_smoothing`
- **AC-2** — **Shapes.** The shapes with names, fill, *Keep proportions*, *Number the shapes*, and rows and columns for the grid.
  *Test:* `shell::tool_options::tests::grid_has_rows_and_columns`
- **AC-3** — **Eraser.** *Clear the ink on this page*, with *Undo*.
  *Test:* `shell::tool_options::tests::eraser_offers_clear`
- **AC-4** — **Style panel.** Keeps only colours; nothing it had is lost.
  *Test:* `shell::tool_options::tests::every_style_control_has_a_place`

## Out of scope

- Anything the criteria do not name.

## Files owned

- `src/shell/tool_options.rs` (new)
- `src/shell/mod.rs` (module line)
- `src/shell/tablet_ui.rs`
- `src/shell/ui_shapes.rs` (icons)
- `src/shell/back.rs`
- `src/shell/app.rs` (wiring)
- `docs/features/Touch interface.md`

## Subtasks (one commit each)

- [ ] spec — `docs(T262): …`
- [ ] tests — `test(T262): …`
- [ ] models — `feat(T262): …`
- [ ] behaviour — `feat(T262): …`
- [ ] quality — `chore(T262): …`
- [ ] docs — `docs(T262): …`

## Learning path

Settled in the spec step.

## Log
