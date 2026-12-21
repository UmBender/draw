---
id: T235
title: Tablet UI icons and prototype visual parity
status: ready
wave: 105
branch: task/T235-tablet-ui-icons-and-prototype-parity
depends_on: [T231]
adrs: []
feature: ""
tutorial: ""
tags: [task, android, ui]
---

# T235 Tablet UI icons and prototype visual parity

## Goal

Replace the text-abbreviation buttons (`Pen`, `Ers`, `Ln`, `Arr`, `Rec`, `Ell`, `Grd`, `Txt`, `Sel`, `Sty`, `Und`, `Red`, `Hide`) in the tablet touch interface with proper vector icons and bring the floating dock, popovers, contextual selection bar, page drawer, and touch command palette closely in line with the visual design in [tablet-prototype.html](../proposals/tablet-prototype.html).

## Feedback from device testing (2026-12-21, Lenovo Tab M11)

- On the physical tablet, the floating dock currently renders ASCII abbreviations (`Pen`, `Ers`, `Ln`, `Arr`, `Rec`, `Ell`, `Grd`, `Txt`, `Sel`, `Sty`, `Und`, `Red`, `Hide`) inside uniform bordered boxes, which looks cramped and far from the visual prototype.
- The desktop toolbar already draws crisp vector icons via `src/shell/ui_shapes.rs` and `draw_history_arrow` in `src/shell/toolbar.rs`; the tablet UI should use proper vector icons across the dock, popovers, and selection bar, with the visual polish (translucent islands, subtle vertical dividers between control groups, circular colour swatches with active ring, active blue pill highlight, and balanced spacing/radii) shown in [tablet-prototype.html](../proposals/tablet-prototype.html).

## Spec (draft)

- **AC-1 (Vector icons for all dock tools and controls)** — Draw crisp, density-scaled vector icons (sharing/extending `src/shell/ui_shapes.rs`) for every tool (`Pen`, `Eraser`, `Line`, `Arrow`, `Rect`, `Ellipse`, `Grid`, `Text`, `Select`, `Bucket`, `Hand`), grouped `Shapes` button, `Style` (stroke-width/sliders icon), `Undo` / `Redo` curved arrows, grip handle dots (`⋮⋮`), overflow (`⋯`), and collapse/expand chevron — removing raw ASCII abbreviations (`Pen`, `Ers`, `Ln`, `Arr`, `Rec`, `Ell`, `Grd`, `Txt`, `Sel`, `Sty`, `Und`, `Red`, `Hide`) from the dock.
- **AC-2 (Vector icons for contextual selection bar & popovers)** — Render vector icons for selection bar actions (`Duplicate`, `Copy`, `Cut`, `Colour` swatch, `Lock`/`Unlock`, `Delete` trash icon, `⋯` overflow) and popover controls (width presets with visual stroke-thickness bars, alignment/distribute icons, snap/grid/numbering toggles).
- **AC-3 (Visual parity with `tablet-prototype.html`)** — Match the prototype's Kanagawa Dragon styling and visual hierarchy: translucent island container (`--menu-island`) with subtle 1 dp border and outer radius, hairline dividers separating tool / colour / history / page-zoom / menu groups instead of heavy borders around every inactive button, highlighted active pill (`--toolbar-active-fill` + `--toolbar-active` border + bright icon), circular colour dots (`22–26 dp` visual inside `48 dp` hit targets) with outer selection ring, compact page/zoom pills, and clean popover/palette panel framing (`--menu-panel`).
- **AC-4 (Consistent hit targets & safe zones)** — Keep all `T1` (`>= 48 dp` touch targets) and `T2` (safe-inset clamping) guarantees intact across `Expanded`, `Medium`, and `Compact` size classes and `Top`/`Left`/`Right` dock edges.
- **AC-5 (Desktop `--tablet-ui` preview & host tests)** — All existing `tablet_ui` / `command_palette` / `app` tests pass alongside new tests verifying vector icon geometry/dispatch and prototype layout groups; desktop classic toolbar (`--tablet-ui` off) stays completely unchanged; `scripts/check.sh` and `scripts/android.sh check` stay green.

## Out of scope

- Android soft keyboard / IME integration ([[T236 Android soft keyboard and TeX accessory bar]]).
- Android rotation / EGL surface resize fix ([[T234 Android rotation and EGL surface resize]]).
- Adding external icon font or SVG runtime dependencies ([[ADR-0014 Minimal dependencies and no unsafe]]).

## Files owned

- `src/shell/ui_shapes.rs` (shared vector icon primitives)
- `src/shell/tablet_ui.rs` (dock, popover, selection bar, page drawer rendering & layout polish)
- `src/shell/command_palette.rs` (touch palette visual parity with prototype)
- `docs/tasks/T235 Tablet UI icons and prototype visual parity.md`

## Subtasks (one commit each)

- [ ] spec — `docs(T235): specify tablet UI icons and prototype parity criteria`
- [ ] tests — `test(T235): add failing tests for tablet UI icons and visual layout`
- [ ] models — `feat(T235): add shared vector icon primitives`
- [ ] behaviour — `feat(T235): render vector icons and prototype-aligned tablet UI`
- [ ] quality — `chore(T235): pass clippy, rustfmt, and Android cross-check`
- [ ] docs — `docs(T235): finalize task note and mark for review`

## Learning path

None (`feature: ""`, `tutorial: ""`): visual refinement of [[Touch interface]] (T231).

## Log

- 2026-12-21 — Created task from live Lenovo Tab M11 testing feedback: replace ASCII button abbreviations with proper vector icons and align the tablet UI styling closely with `docs/proposals/tablet-prototype.html`.
