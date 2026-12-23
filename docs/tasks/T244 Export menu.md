---
id: T244
title: Export menu
status: todo
wave: 114
branch: task/T244-export-menu
depends_on: [T243]
adrs: []
feature: ""
tutorial: ""
tags: [task, android, ui]
---

# T244 Export menu

## Goal

An *Export* button in the dock opens a panel that says what is exported, in which format and where it goes, before anything is written.

Idea `X1` of [[Tablet flows proposal]]; the decisions of the owner are there.
The screens to follow are in `docs/proposals/tablet-flows-prototype.html`
([[T238 Tablet flow prototype]]).

## Known facts (2026-12-22)

- Look and texts: flow *Export a PNG* of the prototype.
- Rules that hold: no new crate ([[ADR-0014 Minimal dependencies and no unsafe]]), `unsafe` only in `draw-sys`, the redraw budgets ([[ADR-T24-5 Redraw budgets]]), and Linux and Windows keep behaving as they do.

## Spec

The spec step may rename or add tests; it may not drop a criterion.

- **AC-1** — **Dock.** The dock has an *Export* button. To make room in landscape the five shapes share one button that shows the last one used (decision 6), and zoom leaves the dock on narrow windows.
  *Test:* `shell::tablet_ui::tests::dock_has_export_and_one_shapes_button`
- **AC-2** — **What.** This page (default, decision 3), what is on screen, the selection when there is one. SVG offers this page only.
  *Test:* `shell::export_menu::tests::choices_follow_the_state`
- **AC-3** — **Format.** PNG, SVG or `.draw`; PNG has *Transparent background*.
  *Test:* `shell::export_menu::tests::formats_offer_their_options`
- **AC-4** — **Where.** *Save to gallery* (PNG only, default, decision 4), *Save to folder…*, *Share…*. The names come from the drawing and the page.
  *Test:* `shell::export_menu::tests::destinations_follow_the_format`
- **AC-5** — **Result.** Every ending has a message: done with the place, cancelled says nothing, failed gives the reason and *Try again*.
  *Test:* `shell::app::tests::export_results_become_messages`
- **AC-6** — **Layout.** The panel fits landscape, portrait and split screen with 48 dp targets, and also runs with `--tablet-ui` on the desktop, where the three destinations write to the files folder.
  *Test:* `shell::tablet_ui::tests::export_panel_fits_every_window`

## Out of scope

- All pages in one go. PDF export (idea L3, later). A preview of the image in the panel.

## Files owned

- `src/shell/export_menu.rs` (new)
- `src/shell/mod.rs` (module line)
- `src/shell/tablet_ui.rs`
- `src/shell/ui_shapes.rs` (icons)
- `src/shell/app.rs` (wiring)
- `src/shell/export.rs`
- `docs/features/Touch interface.md`

## Subtasks (one commit each)

- [ ] spec — `docs(T244): …`
- [ ] tests — `test(T244): …`
- [ ] models — `feat(T244): …`
- [ ] behaviour — `feat(T244): …`
- [ ] quality — `chore(T244): …`
- [ ] docs — `docs(T244): …`

## Learning path

Settled in the spec step.

## Log
