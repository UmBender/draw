---
id: T265
title: Command list for touch
status: ready
wave: 135
branch: task/T265-command-list-for-touch
depends_on: [T259]
adrs: []
feature: ""
tutorial: ""
tags: [task, android, ui]
---

# T265 Command list for touch

## Goal

*All commands* is a list by group that works with the finger.

Idea `O2` of [[Tablet flows proposal]]; the decisions of the owner are there.
The screens to follow are in `docs/proposals/tablet-flows-prototype.html`
([[T238 Tablet flow prototype]]).

## Known facts (2026-12-22)

- Rules that hold: no new crate ([[ADR-0014 Minimal dependencies and no unsafe]]), `unsafe` only in `draw-sys`, the redraw budgets ([[ADR-T24-5 Redraw budgets]]), and Linux and Windows keep behaving as they do.

## Spec

The spec step may rename or add tests; it may not drop a criterion.

- **AC-1** — **Keyboard.** Tapping the search field opens the keyboard; the list opens without it.
  *Test:* `shell::command_palette::tests::search_opens_the_keyboard_on_tap`
- **AC-2** — **Shortcuts.** Shown only when a keyboard is attached.
  *Test:* `shell::command_palette::tests::shortcuts_need_a_keyboard`
- **AC-3** — **Groups.** Commands are grouped and the list scrolls with the finger, with 48 dp rows.
  *Test:* `shell::command_palette::tests::touch_list_is_grouped`

## Out of scope

- Anything the criteria do not name.

## Files owned

- `src/shell/command_palette.rs`
- `src/shell/tablet_ui.rs`
- `crates/draw-sys/src/platform.rs` (keyboard attached)
- `crates/draw-sys/src/android/`
- `src/shell/app.rs` (wiring)
- `docs/features/Touch interface.md`

## Subtasks (one commit each)

- [ ] spec — `docs(T265): …`
- [ ] tests — `test(T265): …`
- [ ] models — `feat(T265): …`
- [ ] behaviour — `feat(T265): …`
- [ ] quality — `chore(T265): …`
- [ ] docs — `docs(T265): …`

## Learning path

Settled in the spec step.

## Log
