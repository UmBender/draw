---
id: T263
title: Canvas menu on a long press
status: ready
wave: 133
branch: task/T263-canvas-menu-on-a-long-press
depends_on: [T261]
adrs: []
feature: ""
tutorial: ""
tags: [task, android, ui]
---

# T263 Canvas menu on a long press

## Goal

Holding a finger on the canvas opens a small menu there: paste here, select all, insert image; on a locked shape, unlock this one.

Idea `N3` of [[Tablet flows proposal]]; the decisions of the owner are there.
The screens to follow are in `docs/proposals/tablet-flows-prototype.html`
([[T238 Tablet flow prototype]]).

## Known facts (2026-12-22)

- The meaning of a finger is a setting: [[ADR-T230-1 Android touch and pen input arbitration]] and the touch router (`touch.rs`).
- Rules that hold: no new crate ([[ADR-0014 Minimal dependencies and no unsafe]]), `unsafe` only in `draw-sys`, the redraw budgets ([[ADR-T24-5 Redraw budgets]]), and Linux and Windows keep behaving as they do.

## Spec

The spec step may rename or add tests; it may not drop a criterion.

- **AC-1** — **Opens.** After 500 ms without moving, for one finger only; a moving finger pans as before.
  *Test:* `shell::touch::tests::hold_opens_the_canvas_menu`
- **AC-2** — **Resting hand.** A palm, or any touch while the pen is near, never opens it.
  *Test:* `shell::touch::tests::palm_never_opens_the_menu`
- **AC-3** — **Actions.** Paste goes where the finger is; *Unlock* frees only that shape.
  *Test:* `shell::canvas_menu::tests::unlock_frees_one_shape`

## Out of scope

- Anything the criteria do not name.

## Files owned

- `src/shell/canvas_menu.rs` (new)
- `src/shell/mod.rs` (module line)
- `src/shell/touch.rs`
- `src/shell/tablet_ui.rs`
- `src/shell/back.rs`
- `crates/draw-core/src/core/editor.rs`, `crates/draw-core/src/core/command.rs`
- `src/shell/app.rs` (wiring)
- `docs/features/Touch interface.md`

## Subtasks (one commit each)

- [ ] spec — `docs(T263): …`
- [ ] tests — `test(T263): …`
- [ ] models — `feat(T263): …`
- [ ] behaviour — `feat(T263): …`
- [ ] quality — `chore(T263): …`
- [ ] docs — `docs(T263): …`

## Learning path

Settled in the spec step.

## Log
