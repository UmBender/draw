---
id: T248
title: Drawing menu on the name
status: todo
wave: 118
branch: task/T248-drawing-menu-on-the-name
depends_on: [T247]
adrs: []
feature: ""
tutorial: ""
tags: [task, android, ui]
---

# T248 Drawing menu on the name

## Goal

The name of the drawing is at the start of the dock; tapping it opens the menu of everything about the drawing. The `⋯` button goes away.

Idea `D3` of [[Tablet flows proposal]]; the decisions of the owner are there.
The screens to follow are in `docs/proposals/tablet-flows-prototype.html`
([[T238 Tablet flow prototype]]).

## Known facts (2026-12-22)

- Look: flow *The drawing menu* of the prototype.
- Rules that hold: no new crate ([[ADR-0014 Minimal dependencies and no unsafe]]), `unsafe` only in `draw-sys`, the redraw budgets ([[ADR-T24-5 Redraw budgets]]), and Linux and Windows keep behaving as they do.

## Spec

The spec step may rename or add tests; it may not drop a criterion.

- **AC-1** — **Name in the dock.** The name, cut with an ellipsis, in landscape and portrait; an icon in split screen. The dock never wraps or leaves the screen.
  *Test:* `shell::tablet_ui::tests::dock_shows_the_drawing_name`
- **AC-2** — **Menu.** Rename, new drawing, duplicate, all drawings, fit to screen, settings, all commands. *Settings* and *All commands* open the panels that exist today.
  *Test:* `shell::drawing_menu::tests::menu_lists_the_drawing_actions`
- **AC-3** — **Saved.** The menu says *Saved*, or why it is not saved, with *Try again*. There is no Save button (decision 2).
  *Test:* `shell::drawing_menu::tests::menu_shows_the_save_state`
- **AC-4** — **Nothing lost.** Every action that `⋯` had is still reachable; clearing a page moves to the Pages panel and the command list.
  *Test:* `shell::drawing_menu::tests::every_old_quick_action_has_a_place`

## Out of scope

- Remembered settings: [[T260 Settings that are remembered]]. A better command list: [[T265 Command list for touch]].

## Files owned

- `src/shell/drawing_menu.rs` (new)
- `src/shell/mod.rs` (module line)
- `src/shell/tablet_ui.rs`
- `src/shell/ui_shapes.rs` (icons)
- `src/shell/command_palette.rs`
- `src/shell/drawings_screen.rs` (rename field)
- `src/shell/app.rs` (wiring)
- `docs/features/Touch interface.md`

## Subtasks (one commit each)

- [ ] spec — `docs(T248): …`
- [ ] tests — `test(T248): …`
- [ ] models — `feat(T248): …`
- [ ] behaviour — `feat(T248): …`
- [ ] quality — `chore(T248): …`
- [ ] docs — `docs(T248): …`

## Learning path

Settled in the spec step.

## Log
