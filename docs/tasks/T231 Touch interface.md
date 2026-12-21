---
id: T231
title: Touch interface
status: ready
wave: 104
branch: task/T231-touch-interface
depends_on: [T230, T226]
adrs: []
feature: ""
tutorial: ""
tags: [task, android, ui]
---

# T231 Touch interface

## Goal

Every command that [[T226 Tablet interaction proposal]] marks as needing a touch path has one: the tool bar, colours, widths, the command palette and the dialogs work with fingers and pen, with targets large enough for touch, and the desktop UI does not get worse.

Part of the Android port, planned on 2026-12-19: [[T226 Tablet interaction proposal]] comes first, then T227–T233. The spec step of each task turns the draft below into acceptance criteria with tests.

## Known facts (2026-12-19)

- Target device: Lenovo Tab M11 (TB330FU), Android 15 (ZUI 17), Mali-G52 (OpenGL ES 3.2), with its stylus. The owner writes maths by hand there today, in Nebo.
- What already carries over: the headless core ([[ADR-0003 Headless core and thin shell]]), the `Gpu` and `Platform` traits ([[ADR-T140-1 The Gpu and Platform traits]]), the OpenGL ES 3.0 backend over EGL ([[ADR-T145-1 GL context, function table and Gpu over OpenGL ES 3.0]]), pen pressure ([[ADR-T35-2 Pressure as per-point width factors on pen strokes]]), pen samples in `RawEvent` ([[ADR-T162-1 RawEvent carries the backend records and the pen samples]]) and device loss ([[ADR-T189-2 Device loss in the Gpu trait]]).
- Rules that hold: no new crate in a desktop build unless an ADR allows it ([[ADR-0014 Minimal dependencies and no unsafe]]); the file format promise ([[ADR-T108-1 The draw file format and its promise]]); the redraw budgets ([[ADR-T24-5 Redraw budgets]]); the binary limit ([[ADR-T82-1 Shipped binary limit of 20 MiB]]); Linux and Windows behaviour does not change.

## Spec

Implements every accepted touch UI idea from [[Tablet interaction proposal]]: **`T1`**, **`T2`**, **`M1`**, **`M2`**, **`M3`**, **`M4`**, **`L1`**, **`L2`**. Visual layout follows [tablet-prototype.html](../proposals/tablet-prototype.html) and existing Kanagawa Dragon palette/theme tokens.

- **AC-1 (`T1` — Density-scaled 48 dp touch targets & enlarged handles)** — All touch controls have minimum hit targets of `48 dp` scaled by the viewport `dpi_scale` (≥ 8 dp spacing where feasible). Corner resize handles on selected shapes enlarge their touch hit area on tablet without inflating desktop hit boxes.
- **AC-2 (`T2` — Screen-edge safe zones & system gesture exclusion)** — All floating docks, bars, popovers, and drawers lay out strictly inside `safe_insets` (status bar, navigation bar, camera cutout, and Android back-gesture side margins). Export exclusion rects for draggable edge handles if supported.
- **AC-3 (`M1` — Compact floating dock toolbar with colour & width popover)** — On tablet mode (enabled on Android and testable on desktop via a config/flag or pure layout unit tests), replace the fixed 32 px desktop strip with a translucent floating dock island containing: primary tools, colour dots + 6-colour popover, width stepper/presets + smoothing cycle popover, undo/redo, page pill, zoom pill (`ResetView` / `FitView` / minimap toggle), `⋯` menu, and collapse-to-pill toggle (`ToggleToolbar`). Desktop toolbar (`src/shell/toolbar.rs`) remains unchanged when not in tablet mode.
- **AC-4 (`M2` — Floating contextual selection bar)** — When selection is non-empty and no drag is active, float a 48 dp contextual bar clamped inside safe insets near the selection bounds with: **Duplicate**, **Copy**, **Cut**, **Colour** swatch strip, **Lock**, **Delete**, and **`⋯` overflow** (Paste, Select All, Z-order, Align, Distribute).
- **AC-5 (`M3` — Touch-friendly command palette & document menu)** — Add pointer hit-testing, vertical finger scroll, category filter chips (`All`, `Tools`, `Style`, `Edit`, `View`, `Helpers`), quick document actions (`Save .draw`, `Export PNG`, `Export SVG`, `Clear page`, `Unlock all`, `Finger draws` toggle), and 48 dp tappable rows to the command palette modal. Keyboard navigation on desktop stays identical.
- **AC-6 (`M4` — Page switcher & background layer drawer)** — Dock displays a compact `current / total` page pill with `<` / `>` buttons when space allows. Tapping opens a drawer with 48 dp+ page tiles (`Current` / `Used` / `Empty` states) and a background section cleanly wired to [[T228 Background image layer]] metadata (ready for [[T233 PDF pages as backgrounds]]).
- **AC-7 (`L1` — Adaptive portrait & split-screen reflow)** — Pure layout branching on viewport width in dp: **Expanded** (`≥ 840 dp`, landscape), **Medium** (`600–839 dp`, portrait, geometric tools grouped into Shapes popover + 3 favourite colours), **Compact** (`< 600 dp`, split-screen, minimal 5-target floating bar + collapse pill).
- **AC-8 (`L2` — Movable dock edge & left/right-handed mirror)** — Support dock edge enum (`Top` default, `Left`, `Right`) and `handedness` mirror flag selectable from `⋯` (and grip drag), transforming the `M1` island cleanly inside `safe_insets`.
- **AC-9 (Pure layout tests & desktop regression guard)** — Pure layout and hit-testing functions for `M1`–`M4`, `L1`–`L2`, `T1`–`T2` are unit-tested on Linux at Expanded (`1440×900 dp`), Medium (`800×1280 dp`), and Compact (`540×900 dp`) widths with safe insets. Overlay re-render stays under the 2 ms budget ([[ADR-T24-5 Redraw budgets]]). `scripts/check.sh` stays green.

## Out of scope

- On-screen soft keyboard & TeX accessory bar (`K1`, deferred as `later`).
- Optional radial quick menu (`M5`, deferred as `later`).
- Handwriting-to-TeX (`K2`, `rejected`).
- New drawing features unrelated to touch.

## Files owned

- `src/shell/tablet_ui.rs` (new module for `M1`, `M2`, `M4`, `L1`, `L2`, `T1`, `T2` layout & rendering)
- `src/shell/mod.rs`
- `src/shell/command_palette.rs` (`M3` pointer/scroll/category support)
- `src/shell/ui_shapes.rs` (reused helpers only)
- `src/shell/app.rs` (tablet UI toggle, hit-routing, overlay pass)
- `src/shell/options.rs` (optional `--tablet-ui` preview flag for desktop testing)
- `docs/tasks/T231 Touch interface.md`

## Subtasks (one commit each)

- [ ] spec — `docs(T231): …`
- [ ] tests — `test(T231): …`
- [ ] models — `feat(T231): …`
- [ ] behaviour — `feat(T231): …`
- [ ] quality — `chore(T231): …`
- [ ] docs — `docs(T231): …`

## Learning path

Settled in the spec step.

## Log
