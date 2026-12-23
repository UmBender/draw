---
id: T254
title: Solve a list in PDF
status: todo
wave: 124
branch: task/T254-solve-a-list-in-pdf
depends_on: [T253]
adrs: []
feature: ""
tutorial: ""
tags: [task, android, ui]
---

# T254 Solve a list in PDF

## Goal

Open a PDF, choose its pages and write on them: each PDF page becomes a page of the drawing, with free space around it for the working.

Idea `L1` of [[Tablet flows proposal]]; the decisions of the owner are there.
The screens to follow are in `docs/proposals/tablet-flows-prototype.html`
([[T238 Tablet flow prototype]]).

## Known facts (2026-12-22)

- Look: flow *Solve a list in PDF* of the prototype.
- Rules that hold: no new crate ([[ADR-0014 Minimal dependencies and no unsafe]]), `unsafe` only in `draw-sys`, the redraw budgets ([[ADR-T24-5 Redraw budgets]]), and Linux and Windows keep behaving as they do.

## Spec

The spec step may rename or add tests; it may not drop a criterion.

- **AC-1** — **Where.** *Open PDF* on the Drawings screen, and *Add PDF pages* in the drawing menu.
  *Test:* `shell::pdf_chooser::tests::entry_points_open_the_picker`
- **AC-2** — **Chooser.** Previews of all pages, all ticked, with *All* and *None*; they fill in as they arrive.
  *Test:* `shell::pdf_chooser::tests::all_pages_start_ticked`
- **AC-3** — **New drawing.** By default the pages go to a new drawing named after the file (decision 10); *This drawing* adds them after the current page.
  *Test:* `shell::pdf_chooser::tests::pages_go_to_a_new_drawing`
- **AC-4** — **The page.** Each page is a locked background in dark paper (decision 11), with its origin. In landscape there is room beside it; in portrait it fills the width.
  *Test:* `shell::pdf_chooser::tests::pdf_page_view_leaves_room_in_landscape`
- **AC-5** — **Progress.** Pages are added in order while the rest loads; the first can be written on at once. Cancelling keeps the pages that arrived.
  *Test:* `shell::pdf_chooser::tests::writing_starts_before_the_last_page`
- **AC-6** — **Paper switch.** The Pages panel has *Dark paper* for a page with an image and for all of them.
  *Test:* `shell::pages_panel::tests::dark_paper_switch_can_apply_to_all`

## Out of scope

- Exporting an annotated PDF (idea L3, later).

## Files owned

- `src/shell/pdf_chooser.rs` (new)
- `src/shell/mod.rs` (module line)
- `src/shell/pdf_source.rs`
- `src/shell/drawings_screen.rs`, `src/shell/drawing_menu.rs`
- `src/shell/pages_panel.rs`
- `src/shell/back.rs`
- `src/shell/tablet_ui.rs`
- `src/shell/ui_shapes.rs` (icons)
- `src/shell/app.rs` (wiring)
- `docs/features/` (new note: PDF lists)

## Subtasks (one commit each)

- [ ] spec — `docs(T254): …`
- [ ] tests — `test(T254): …`
- [ ] models — `feat(T254): …`
- [ ] behaviour — `feat(T254): …`
- [ ] quality — `chore(T254): …`
- [ ] docs — `docs(T254): …`

## Learning path

Settled in the spec step.

## Log
