---
id: T251
title: Page buttons and Pages panel
status: todo
wave: 121
branch: task/T251-page-buttons-and-pages-panel
depends_on: [T250]
adrs: []
feature: ""
tutorial: ""
tags: [task, android, ui]
---

# T251 Page buttons and Pages panel

## Goal

A small `‹ 3/12 ›` in the bottom corner changes page (decision 9); tapping the number opens a panel with a preview of every page and what can be done with it.

Idea `P1` and `L2` of [[Tablet flows proposal]]; the decisions of the owner are there.
The screens to follow are in `docs/proposals/tablet-flows-prototype.html`
([[T238 Tablet flow prototype]]).

## Known facts (2026-12-22)

- Look: flow *Pages* of the prototype. The page drawer of today (`PageDrawerLayout`) is replaced.
- Rules that hold: no new crate ([[ADR-0014 Minimal dependencies and no unsafe]]), `unsafe` only in `draw-sys`, the redraw budgets ([[ADR-T24-5 Redraw budgets]]), and Linux and Windows keep behaving as they do.

## Spec

The spec step may rename or add tests; it may not drop a criterion.

- **AC-1** — **Corner.** At the bottom, on the side opposite the writing hand, clear of the dock, the insets and the gesture areas. The page controls leave the dock.
  *Test:* `shell::tablet_ui::tests::page_buttons_sit_opposite_the_hand`
- **AC-2** — **Turning.** `‹` and `›` are 48 dp and stop at the ends; a drawing with one page shows them too, so that the panel can be found.
  *Test:* `shell::tablet_ui::tests::page_buttons_stop_at_the_ends`
- **AC-3** — **Panel.** Previews in a grid that scrolls, opened at the current page, and *Blank page* at the end.
  *Test:* `shell::pages_panel::tests::panel_opens_at_the_current_page`
- **AC-4** — **Page menu.** Blank page after, duplicate, move earlier, move later, export this page, clear, delete. Clear and delete show *Undo*.
  *Test:* `shell::pages_panel::tests::page_menu_runs_the_operation`
- **AC-5** — **Fast.** Opening the panel with 40 pages stays under 16 ms: previews come in one per frame and are kept until the page changes.
  *Test:* `shell::pages_panel::tests::previews_fill_in_one_per_frame`

## Out of scope

- Dragging pages to reorder them.

## Files owned

- `src/shell/pages_panel.rs` (new)
- `src/shell/mod.rs` (module line)
- `src/shell/tablet_ui.rs`
- `src/shell/ui_shapes.rs` (icons)
- `src/shell/back.rs`
- `src/shell/page_image.rs`
- `src/shell/app.rs` (wiring)
- `docs/features/Touch interface.md`

## Subtasks (one commit each)

- [ ] spec — `docs(T251): …`
- [ ] tests — `test(T251): …`
- [ ] models — `feat(T251): …`
- [ ] behaviour — `feat(T251): …`
- [ ] quality — `chore(T251): …`
- [ ] docs — `docs(T251): …`

## Learning path

Settled in the spec step.

## Log
