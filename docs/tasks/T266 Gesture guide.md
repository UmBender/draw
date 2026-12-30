---
id: T266
title: Gesture guide
status: ready
wave: 136
branch: task/T266-gesture-guide
depends_on: [T263, T260]
adrs: []
feature: ""
tutorial: ""
tags: [task, android, ui]
---

# T266 Gesture guide

## Goal

One screen in the drawing menu shows what the pen and the fingers do.

Idea `O4` of [[Tablet flows proposal]]; the decisions of the owner are there.
The screens to follow are in `docs/proposals/tablet-flows-prototype.html`
([[T238 Tablet flow prototype]]).

## Known facts (2026-12-22)

- Rules that hold: no new crate ([[ADR-0014 Minimal dependencies and no unsafe]]), `unsafe` only in `draw-sys`, the redraw budgets ([[ADR-T24-5 Redraw budgets]]), and Linux and Windows keep behaving as they do.

## Spec

The spec step may rename or add tests; it may not drop a criterion.

- **AC-1** — **Screen.** *Gestures* lists each pen and finger gesture with a short sentence; it never opens by itself.
  *Test:* `shell::gesture_guide::tests::guide_lists_every_gesture`
- **AC-2** — **True.** The list is built from the present settings, so that it matches what a finger does now.
  *Test:* `shell::gesture_guide::tests::guide_follows_the_finger_setting`

## Out of scope

- Anything the criteria do not name.

## Files owned

- `src/shell/gesture_guide.rs` (new)
- `src/shell/mod.rs` (module line)
- `src/shell/drawing_menu.rs`
- `src/shell/tablet_ui.rs`
- `src/shell/back.rs`
- `docs/features/Touch interface.md`

## Subtasks (one commit each)

- [ ] spec — `docs(T266): …`
- [ ] tests — `test(T266): …`
- [ ] models — `feat(T266): …`
- [ ] behaviour — `feat(T266): …`
- [ ] quality — `chore(T266): …`
- [ ] docs — `docs(T266): …`

## Learning path

Settled in the spec step.

## Log
