---
id: ADR-T231-1
title: Adaptive tablet touch interface and overlay routing
status: accepted
kind: decision
date: 2026-12-21
task: T231
builds_on: [ADR-0003, ADR-0012, ADR-0014, ADR-T12-1, ADR-T24-2, ADR-T24-5, ADR-T51-1, ADR-T91-1, ADR-T110-1, ADR-T111-1, ADR-T124-1, ADR-T125-1, ADR-T126-1, ADR-T140-1, ADR-T154-1, ADR-T228-1, ADR-T229-1, ADR-T230-1]
amends: []
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr, android, ui, touch, toolbar, palette]
---

# ADR-T231-1 Adaptive tablet touch interface and overlay routing

## Context

[[T226 Tablet interaction proposal]] accepted eight touch UI features for
[[T231 Touch interface]] (`T1`, `T2`, `M1`, `M2`, `M3`, `M4`, `L1`, `L2`) to
give every command classified as `needs touch path` an ergonomic finger and
stylus path on Android tablets (target: Lenovo Tab M11, 1920×1200 px at
1.33×–1.5× density, Android 15 edge-to-edge) while keeping desktop Linux and
Windows behaviour unchanged:

- `T1`: density-scaled `48 dp` minimum touch targets (`>= 8 dp` spacing where
  feasible) and enlarged corner resize handle hit targets on tablet without
  inflating desktop hit boxes.
- `T2`: safe-area insets (`SafeInsets`) respected by every floating dock, bar,
  popover, and drawer, plus Android system gesture exclusion rects capped at
  `200 dp` per vertical edge.
- `M1`: translucent floating dock island replacing the fixed 32 px desktop
  strip when in tablet UI mode, with primary tools, colour dots + 6-colour
  popover, width stepper + smoothing cycle + helper toggles + Grid `cols`/`rows`
  steppers, Undo/Redo, page pill, zoom pill (`ResetView`, `FitView`, minimap
  toggle), `...` menu button, and collapse-to-pill toggle (`ToggleToolbar`).
- `M2`: floating contextual selection bar near the selection bounds (when
  selection is non-empty and no drag/text edit is active) with Duplicate, Copy,
  Cut, Colour swatch strip, Lock, Delete, and `...` overflow (Paste, Select
  All, Z-order, Align, Distribute).
- `M3`: touch-friendly command palette & document menu adding pointer
  hit-testing, vertical finger scroll, category filter chips (`All`, `Tools`,
  `Style`, `Edit`, `View`, `Helpers`), quick document actions (`Save .draw`,
  `Export PNG`, `Export SVG`, `Clear page`, `Unlock all`, `Finger draws`
  toggle), dock edge/handedness controls, and `48 dp` tappable rows while
  preserving desktop keyboard navigation.
- `M4`: page pill (`current / total` with `<` / `>` step buttons when space
  allows) opening a page & background drawer with `48 dp+` page tiles
  (`Current` / `Used` / `Empty`) and a background section wired to
  [[T228 Background image layer]] metadata (ready for [[T233 PDF pages as backgrounds]]).
- `L1` & `L2`: Material 3 adaptive width breakpoints (`Expanded >= 840 dp`,
  `Medium 600–839 dp`, `Compact < 600 dp`) and movable dock edge (`Top`,
  `Left`, `Right`) plus left/right-handed mirroring selectable from `...` and
  by dragging the dock grip handle.

Four architectural constraints shape the design:

1. **Zero `crates/draw-core` or `src/shell/toolbar.rs` churn.**
   `crates/draw-core` (`select.rs`, `command_palette.rs`, `editor.rs`) and
   `src/shell/toolbar.rs` are outside T231's *Files owned*. Keeping desktop
   `toolbar.rs` and `draw-core` untouched guarantees zero desktop regression.
2. **Coordinate space alignment.**
   `Editor::viewport()`, `InputEvent` pointer coordinates, and
   `draw_sys::android::lifecycle::SafeInsets` are all expressed in logical dp
   (`1 logical unit = dpi_scale physical pixels`, where Android defines
   `dpi_scale = density_dpi / 160.0`).
3. **Pure, safe, host-testable layout and routing.**
   All layout geometry, hit-testing, scroll physics, safe-inset clamping, and
   gesture exclusion rect calculation live in pure safe Rust functions tested
   on Linux by `scripts/check.sh` and compiled for Android by
   `scripts/android.sh check` and Windows by `clippy-windows`.
4. **Redraw and rendering budgets.**
   Every tablet chrome island renders in the single-sampled overlay pass
   ([[ADR-T24-2 Overlay drawn straight to the window]]) through `ui_shapes`
   and `RenderCtx` / `ui_text` with ASCII labels and vector icons (no macroquad
   draw calls, no new crate dependencies, staying well under the 2 ms overlay
   budget of [[ADR-T24-5 Redraw budgets]]).

## Decision

1. **Tablet UI activation and desktop preview (`src/shell/options.rs`, `src/shell/app.rs`).**
   - Add a boolean `--tablet-ui` flag (`Options::tablet_ui: bool`, default
     `false`, takes no value) in `src/shell/options.rs` so tablet chrome can be
     previewed and tested on desktop.
   - `tablet_ui_enabled(options.tablet_ui)` resolves to `true` by default on
     `#[cfg(target_os = "android")]` and equals `options.tablet_ui` on Linux
     and Windows. When `false`, `app.rs` routes exclusively through the
     unchanged `toolbar::route`, `toolbar::draw`, and `command_palette::draw`.

2. **Density-scaled touch metrics and enlarged resize handles (`T1`, `src/shell/tablet_ui.rs`).**
   - Define `TouchMetrics::for_dpi(dpi_scale: f32)` with `MIN_TARGET_DP = 48.0`,
     `MIN_GAP_DP = 8.0`, `HANDLE_HIT_DP = 48.0`, and `HANDLE_VISUAL_DP = 18.0`.
     Non-finite or non-positive `dpi_scale` sanitizes to `1.0`. Logical layout
     rectangles use dp (`>= 48.0`), while `to_physical_px(dp)` scales by
     `dpi_scale` for physical pixel consumers (such as Android exclusion rects).
   - Provide `hit_selection_handle(handles: &[Vec2; 4], pos: Vec2, metrics: TouchMetrics) -> Option<(usize, Vec2)>`
     which tests a `48 dp × 48 dp` box around each handle returned by
     `Editor::selection_handles()` and returns the closest matching handle
     centre. In tablet UI mode, when a left `PointerDown` misses all tablet
     chrome and hits an enlarged handle box, `app.rs` rewrites the forwarded
     `PointerDown.pos` to the handle centre so `draw-core`'s select tool begins
     corner resizing cleanly without changing `HANDLE_SIZE_PX = 10.0` on
     desktop. Visually, `tablet_ui::draw` paints `18 dp` tablet handles over
     the selection corners.

3. **Safe insets and system gesture exclusion (`T2`, `src/shell/tablet_ui.rs`).**
   - Reuse `draw_sys::android::lifecycle::SafeInsets` directly via
     `safe_rect(viewport: Vec2, insets: SafeInsets) -> Aabb`, clamping
     negative or non-finite values to `0.0` and clamping overlapping insets so
     `min <= max` inside `[0, viewport]`.
   - Every floating dock, collapsed pill, popover, selection bar, page drawer,
     and touch command palette clamps strictly within `safe_rect`.
   - Provide `GestureExclusionRect { left, top, right, bottom: i32 }` and
     `system_gesture_exclusion_rects(viewport, insets, dpi_scale, dock_edge, dock_rect, pen_active)`
     which computes left/right edge exclusion bands for pen writing and/or
     side-docked grip handles, enforces Android's `200 dp` per-vertical-edge
     maximum (`MAX_EXCLUSION_HEIGHT_DP = 200.0`), and scales coordinates by
     `dpi_scale` to physical pixels.

4. **Floating dock, popovers, selection bar, and page/background drawer (`M1`, `M2`, `M4`, `L1`, `L2`, `src/shell/tablet_ui.rs`).**
   - `SizeClass::from_width_dp(width_dp)` classifies viewports into
     `Expanded` (`>= 840 dp`), `Medium` (`600..840 dp`), and `Compact`
     (`< 600 dp`, including non-finite/non-positive widths).
   - `DockEdge::{Top, Left, Right}` (default `Top`) and
     `Handedness::{RightHanded, LeftHanded}` (default `RightHanded`) govern
     dock orientation, anchor corner when collapsed (`ToggleToolbar`), and
     control ordering mirror (`L2`). Dragging the dock grip handle snaps to the
     nearest allowed edge via `snap_dock_edge(pos, safe)`.
   - All dock variants guarantee every control has `width >= 48 dp` and
     `height >= 48 dp`, `>= 8 dp` spacing whenever the available span permits
     (folding secondary groups into the Shapes/Style popovers on narrow
     Expanded spans or vertical side docks rather than shrinking targets below
     `48 dp` or overflowing `safe_rect`).
   - Mutually exclusive dock popovers (`ActivePopover::{None, Style, Shapes, Zoom, Pages}`):
     - `Style`: 6 palette colour swatches, stroke width `−`/`+` (`WidthDown`/`WidthUp`),
       smoothing cycle (`CycleSmoothing`), Smart Snap / Grid Snap / Numbering
       toggles, plus Grid `cols`/`rows` `48 dp` steppers when `Tool::Grid` is
       active.
     - `Shapes`: grouped geometric/editing tools (`Line`, `Arrow`, `Rect`,
       `Ellipse`, `Grid`, `Bucket`, `Text`, `Select`) plus Grid steppers when
       `Tool::Grid` is active.
     - `Zoom`: `Reset 100%` (`ResetView`), `Fit View` (`FitView`), and
       `Minimap` toggle (controls shell-side `TabletUiState::minimap_pinned`,
       which instructs `app.rs` to show `Minimap::new(...)` in the overlay
       without modifying `draw-core`).
     - `Pages` (`M4`): `PAGE_COUNT` (6) `48 dp+` tiles with
       `PageTileState::{Current, Used, Empty}` from `Editor::page()` and
       `Editor::page_has_shapes(i)`, plus a Background section built from
       `BackgroundSummary::from_image(editor.background())` (displaying
       `width`, `height`, `is_locked()` from [[T228 Background image layer]],
       dot-grid guide toggle, and a Clear background action calling
       `Editor::set_background(None)` when present — keeping a clean extension
       slot for [[T233 PDF pages as backgrounds]]).
   - Contextual selection bar (`M2`): computed by `layout_selection_bar` only
     when `!editor.selection().is_empty()`, `editor.active_gesture().is_none()`,
     `editor.text_edit().is_none()`, and `editor.palette().is_none()`. Floats
     above (or flips below to avoid the top safe edge or top dock) the
     selection's screen bounds, clamped inside `safe_rect`, with Duplicate,
     Copy, Cut, Colour (6-swatch sub-popover), Lock, Delete, and `...`
     overflow (Paste, Select All, Z-order, Align, Distribute).

5. **Touch-friendly command palette and document menu (`M3`, `src/shell/command_palette.rs`).**
   - Layer `PaletteCategory::{All, Tools, Style, Edit, View, Helpers}`,
     `QuickAction` (`SaveFile`, `ExportPng`, `ExportSvg`, `ClearPage`,
     `UnlockAll`, `ToggleFingerDraws`, `SetDockEdge(DockEdge)`,
     `ToggleHandedness`), `TouchPaletteState`, `TouchPaletteLayout`,
     `touch_layout`, `route_touch_palette`, and `draw_touch` inside
     `src/shell/command_palette.rs` on top of the existing
     `core::command_palette::CommandPalette`.
   - Tapping `...` on the tablet dock opens `Editor`'s palette modal (and
     resets `TouchPaletteState` scroll/drag); tapping outside dismisses it via
     `Command::Cancel`.
   - Pointer drags exceeding `8 dp` scroll `TouchPaletteState::scroll_px`
     clamped to `0.0..=max_scroll` without activating a row; stationary taps
     activate the hit quick action, category chip, or `48 dp` command row.
   - Non-pointer events (all keyboard input) return `TouchPaletteRoute::Ignored`
     so `Editor` handles typing, `Up`/`Down`, `Enter`, and `Esc` identically on
     desktop and with hardware keyboards on tablet.

## Alternatives considered

- **Modifying `crates/draw-core` (`select.rs`, `command_palette.rs`, `editor.rs`) directly.**
  Rejected: those files are outside T231's *Files owned*, and keeping touch
  chrome metrics, scroll offsets, dock edge, and handle snapping in the shell
  preserves [[ADR-0003 Headless core and thin shell]] (UI layout/chrome stays
  out of `draw-core`) and eliminates desktop regression risk.
- **Replacing `src/shell/toolbar.rs` in place with a responsive toolbar.**
  Rejected: desktop users rely on the exact 32 px left strip tested by
  existing unit and E2E suites. A dedicated `src/shell/tablet_ui.rs` module
  keeps desktop pixel-identical while sharing `Command`, `theme`, `ui_shapes`,
  and `ui_text`.
- **Shrinking touch targets below `48 dp` on narrow viewports.**
  Rejected: violates Material Design 3 ergonomics (`T1`) and makes split-screen
  usage error-prone. Adaptive reflow (`L1`) and graceful popover folding keep
  every hit target `>= 48 dp` at all widths.

## Consequences

- **Easier:** every command needed on a keyboardless tablet is reachable via
  48 dp touch targets; all layout, safe-inset, reflow, scroll, and routing
  invariants are deterministic and unit-tested on Linux; `--tablet-ui` enables
  instant desktop visual inspection; T233 PDF backgrounds plug directly into
  `BackgroundSummary` and the `M4` page drawer.
- **Harder:** `src/shell/app.rs` carries a small `TabletUiState` alongside
  `TouchRouter` / `TouchOverlay` to coordinate popovers, selection bar
  sub-popovers, touch palette scroll/category state, and pinned minimap; wiring
  Android JNI `View.setSystemGestureExclusionRects` and live `SafeInsets`
  forwarding into `run()` remains an Android-platform integration step once
  tested on the Lenovo Tab M11.
- **To watch:** keep `tablet_ui::draw` and `command_palette::draw_touch`
  batched cleanly through `ui_shapes` / `RenderCtx` so overlay re-render stays
  well under 2 ms on Mali-G52 ([[ADR-T24-5 Redraw budgets]]).

## Rollback plan

Revert the T231 commits (`git revert` of the `task/T231-touch-interface` merge
or individual commits) and record a rollback ADR (`kind: rollback`,
`reverts: [ADR-T231-1]`). Removing `src/shell/tablet_ui.rs`, the `--tablet-ui`
flag in `src/shell/options.rs`, the touch palette extensions in
`src/shell/command_palette.rs`, and the tablet UI routing hooks in
`src/shell/app.rs` leaves desktop `draw` and T230's input pipeline intact.
