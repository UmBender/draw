---
id: T259
title: Insert menu
status: todo
wave: 129
branch: task/T259-insert-menu
depends_on: [T258]
adrs: []
feature: ""
tutorial: ""
tags: [task, android, ui]
---

# T259 Insert menu

## Goal

A `+` in the dock brings things in: a photo, the camera, an image file or PDF pages.

Idea `N1` of [[Tablet flows proposal]]; the decisions of the owner are there.
The screens to follow are in `docs/proposals/tablet-flows-prototype.html`
([[T238 Tablet flow prototype]]).

## Known facts (2026-12-22)

- Look: flow *Write on a photo* of the prototype.
- Rules that hold: no new crate ([[ADR-0014 Minimal dependencies and no unsafe]]), `unsafe` only in `draw-sys`, the redraw budgets ([[ADR-T24-5 Redraw budgets]]), and Linux and Windows keep behaving as they do.

## Spec

The spec step may rename or add tests; it may not drop a criterion.

- **AC-1** — **Menu.** *Photo*, *Take a photo*, *Image file*, *PDF*. *Paste* pastes what draw copied.
  *Test:* `shell::insert_menu::tests::menu_lists_the_sources`
- **AC-2** — **Empty page.** The image fills the page, locked, and the pen is ready; the message offers *Move it* (decision 8).
  *Test:* `shell::insert_menu::tests::image_on_an_empty_page_is_locked`
- **AC-3** — **Page in use.** The image arrives in the middle of the view, a third of its width, selected and with its handles.
  *Test:* `shell::insert_menu::tests::image_on_a_used_page_is_selected`
- **AC-4** — **PDF.** Opens the chooser of [[T254 Solve a list in PDF]], with *This drawing* ticked.
  *Test:* `shell::insert_menu::tests::pdf_defaults_to_this_drawing`
- **AC-5** — **Undo and failures.** Inserting is one undo. A failure gives its reason in a message; cancelling says nothing.
  *Test:* `shell::insert_menu::tests::insert_is_one_undo`
- **AC-6** — **Layout.** The dock with `+` still fits landscape, portrait and split screen.
  *Test:* `shell::tablet_ui::tests::dock_with_insert_fits_every_window`

## Out of scope

- Pasting from other apps: [[T261 System clipboard on Android]].

## Files owned

- `src/shell/insert_menu.rs` (new)
- `src/shell/mod.rs` (module line)
- `src/shell/tablet_ui.rs`
- `src/shell/ui_shapes.rs` (icons)
- `src/shell/image_source.rs`
- `src/shell/pdf_chooser.rs`
- `src/shell/back.rs`
- `src/shell/app.rs` (wiring)
- `docs/features/Touch interface.md`

## Subtasks (one commit each)

- [ ] spec — `docs(T259): …`
- [ ] tests — `test(T259): …`
- [ ] models — `feat(T259): …`
- [ ] behaviour — `feat(T259): …`
- [ ] quality — `chore(T259): …`
- [ ] docs — `docs(T259): …`

## Learning path

Settled in the spec step.

## Log
