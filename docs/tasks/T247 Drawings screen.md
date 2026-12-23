---
id: T247
title: Drawings screen
status: todo
wave: 117
branch: task/T247-drawings-screen
depends_on: [T246]
adrs: []
feature: ""
tutorial: ""
tags: [task, android, ui]
---

# T247 Drawings screen

## Goal

A screen with a card for each drawing: preview, name, date and pages. From it you open, start, rename, duplicate and delete drawings.

Idea `D2` of [[Tablet flows proposal]]; the decisions of the owner are there.
The screens to follow are in `docs/proposals/tablet-flows-prototype.html`
([[T238 Tablet flow prototype]]).

## Known facts (2026-12-22)

- It runs on the desktop with `--tablet-ui`. Look: flow *Find or start a drawing* of the prototype.
- A text field already exists in the command palette (`command_palette.rs`).
- Rules that hold: no new crate ([[ADR-0014 Minimal dependencies and no unsafe]]), `unsafe` only in `draw-sys`, the redraw budgets ([[ADR-T24-5 Redraw budgets]]), and Linux and Windows keep behaving as they do.

## Spec

The spec step may rename or add tests; it may not drop a criterion.

- **AC-1** — **Cards.** A grid that scrolls with the finger, two to four columns by width, newest first; the open drawing is marked.
  *Test:* `shell::drawings_screen::tests::cards_reflow_by_width`
- **AC-2** — **Open and new.** Tapping a card opens it; *New drawing* starts an empty one with the pen ready.
  *Test:* `shell::drawings_screen::tests::tap_opens_the_drawing`
- **AC-3** — **Card menu.** `⋯` on a card: rename, duplicate, delete. Delete shows *Undo* in the message.
  *Test:* `shell::drawings_screen::tests::card_menu_runs_the_operation`
- **AC-4** — **Rename.** A text field with the keyboard; empty and repeated names are refused in place.
  *Test:* `shell::drawings_screen::tests::rename_refuses_empty_and_repeated_names`
- **AC-5** — **Previews.** Made once, on a thread or one per frame, kept in the cache folder and made again only when the file changes. Nothing is redrawn while idle.
  *Test:* `shell::drawings_screen::tests::previews_are_made_once`
- **AC-6** — **Back.** On the canvas, Back opens this screen; Back here leaves draw (decision 7).
  *Test:* `shell::back::tests::back_goes_to_the_drawings_then_leaves`

## Out of scope

- Searching and sorting. The desktop interface.

## Files owned

- `src/shell/drawings_screen.rs` (new)
- `src/shell/mod.rs` (module line)
- `src/shell/drawings.rs`
- `src/shell/back.rs`
- `src/shell/page_image.rs` (previews)
- `src/shell/tablet_ui.rs`
- `src/shell/ui_shapes.rs` (icons)
- `src/shell/app.rs` (wiring)
- `docs/features/Touch interface.md`

## Subtasks (one commit each)

- [ ] spec — `docs(T247): …`
- [ ] tests — `test(T247): …`
- [ ] models — `feat(T247): …`
- [ ] behaviour — `feat(T247): …`
- [ ] quality — `chore(T247): …`
- [ ] docs — `docs(T247): …`

## Learning path

Settled in the spec step.

## Log
