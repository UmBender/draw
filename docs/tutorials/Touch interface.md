---
title: Touch interface
step: 231
requires: ["[[12 The app loop, idle redraw and UI]]", "[[24 Layered redraws and measuring a frame]]", "[[Background image layer]]"]
feature: "[[Touch interface]]"
code: ["src/shell/tablet_ui.rs", "src/shell/command_palette.rs", "src/shell/app.rs", "src/shell/options.rs"]
tags: [tutorial]
---

# Touch interface

> **Learning path step 231.** Requires: step 12 (app loop and UI), step 24
> (layered redraws and overlay pass), and [[Background image layer]] (step 228)
> · Next: —

## Why this matters here

A keyboard-first desktop canvas can get away with a 32 px side strip, 10 px
resize handles, and a keyboard-driven command palette. On an Android tablet
without a keyboard, every single one of those assumptions breaks:

- Fingers need at least `48 dp` targets (`T1`), or users constantly mis-tap.
- Android 15 draws edge-to-edge under the status bar, navigation bar, camera
  cutout, and system back-swipe edges (`T2`), so chrome pinned to `(0, 0)` gets
  clipped or fights the OS.
- Tablets rotate between landscape, portrait, and split-screen (`L1`), and
  left-handed vs. right-handed users rest their palm on opposite edges (`L2`).

At the same time, `draw` has a strict boundary: `crates/draw-core` stays
headless and free of UI layout ([[ADR-0003 Headless core and thin shell]]), and
desktop Linux/Windows must not regress by a single pixel. Putting the entire
adaptive touch UI in pure, host-testable shell modules lets us verify all three
viewport size classes, safe-area clamping, handle snapping, and scroll physics
on Linux in milliseconds.

## The concept

Every tablet chrome surface is computed as a **pure layout function** from
current editor state, viewport size, safe insets, and small shell UI state,
then shared identically by **hit-routing** and **overlay drawing**:

```text
  viewport (dp) + SafeInsets + TabletUiState + &Editor
                        │
                        ▼  safe_rect() + SizeClass::from_width_dp()
               Pure layout functions
    ┌───────────────────┼───────────────────┬────────────────────┐
    ▼                   ▼                   ▼                    ▼
  layout_dock      layout_popover    layout_selection_bar   touch_layout
  (Top/Left/Right  (Style/Shapes/    (above or flipped      (categories,
   or collapsed)    Zoom/Pages)       below selection)       quick actions,
    │                   │                   │                48 dp rows)
    └───────────────────┴───────────────────┴────────────────────┘
                        │
           ┌────────────┴────────────┐
           ▼                         ▼
    route() / route_touch_palette   draw() / draw_touch()
    (consumes hits or passes        (single overlay pass via
     canvas events to Editor)        ui_shapes + RenderCtx)
```

Three design principles keep the layout predictable and bug-free:

1. **One coordinate unit (`dp`) with explicit physical scaling.** `Editor`
   viewports, `InputEvent` coordinates, and `SafeInsets` all live in logical
   dp (`1 dp = dpi_scale px`). Layout never mixes dp and physical pixels; only
   platform boundaries like `GestureExclusionRect` call
   `TouchMetrics::to_physical_px`.
2. **Never shrink below `48 dp`; fold instead.** When a viewport narrows from
   `Expanded` (`>= 840 dp`) to `Medium` (`600–839 dp`) or `Compact`
   (`< 600 dp`), or when the dock moves to a vertical side edge, secondary
   tools move into the `Shapes` / `Style` popovers rather than squashing
   buttons below `MIN_TARGET_DP`.
3. **Shell-side adaptation without mutating `draw-core`.** Enlarging corner
   resize handles (`48 dp` hit area vs. desktop's `10 px`) does not touch
   `draw-core`'s select tool: when a tablet `PointerDown` misses chrome and
   lands inside a handle's `48 dp` box, the shell rewrites the forwarded
   `PointerDown.pos` to the exact handle centre.

## How draw implements it

Design choices are recorded in
[[ADR-T231-1 Adaptive tablet touch interface and overlay routing]].

### 1. Touch metrics, safe insets, and gesture exclusion (`src/shell/tablet_ui.rs`)

- `TouchMetrics::for_dpi(dpi_scale)` stores `MIN_TARGET_DP` (`48.0`),
  `MIN_GAP_DP` (`8.0`), `HANDLE_HIT_DP` (`48.0`), and `HANDLE_VISUAL_DP`
  (`18.0`), sanitizing non-finite or non-positive scales to `1.0`.
- `safe_rect(viewport, insets)` clamps every edge of
  `draw_sys::android::lifecycle::SafeInsets` so negative, `NaN`, infinite, or
  overlapping insets still produce a valid `Aabb` with `min <= max` inside
  `[0, viewport]`.
- `system_gesture_exclusion_rects` computes left/right vertical-edge exclusion
  bands for pen writing and side-docked grip handles, enforces Android's
  `MAX_EXCLUSION_HEIGHT_DP` (`200.0`) cap per edge, and converts the result to
  integer physical-pixel `GestureExclusionRect` values.
- `hit_selection_handle(handles, pos, metrics)` tests a `48 dp × 48 dp` box
  around each handle from `Editor::selection_handles()` and returns the nearest
  matching `(index, center)`.

### 2. Adaptive dock, popovers, selection bar, and page buttons (`src/shell/tablet_ui.rs`)

- `SizeClass::from_width_dp` maps `>= 840.0` to `Expanded`, `600.0..840.0` to
  `Medium`, and `< 600.0` (including non-finite widths) to `Compact`.
- `layout_dock` arranges `DockControl` buttons along `DockEdge::{Top, Left, Right}`
  (or as a single collapsed pill when `editor.toolbar_hidden()`), mirroring
  control order and pill anchor for `Handedness::LeftHanded` and clamping the
  island inside `safe_rect`. Dragging `DockControlKind::Grip` calls
  `snap_dock_edge(pos, safe)` to move the dock cleanly between edges.
- `layout_popover` computes one mutually exclusive `ActivePopover` (`Style`,
  `Pen`, `Eraser`, `Shapes`, `Zoom`, `Export`, `Drawing`, or `Insert`) anchored
  to the dock and clamped inside `safe_rect`. A second tap on the tool in use
  opens its options (`src/shell/tool_options.rs`).
- `layout_page_buttons` puts `‹ n/m ›` in a bottom corner inside the safe area;
  the number opens the **Pages** panel (`src/shell/pages_panel.rs`), with a
  preview of every page.
- `layout_selection_bar` returns `Some(SelectionBarLayout)` only when the
  selection is non-empty and no gesture drag, text edit, or command palette is
  active. It positions the bar above the selection bounds, flips below if the
  top safe edge or a top-edge dock would collide, and attaches
  `SelectionSubPopover::{Color, Overflow}` when toggled.

### 3. Touch-friendly command palette (`src/shell/command_palette.rs`)

- `PaletteCategory` groups `CommandPalette` matches using `keymap::topic_of`,
  each group under its heading; a group with no match shows none.
  The settings are not here: they have their own panel
  (`src/shell/settings.rs`).
- `touch_layout` fits the modal sheet strictly inside `safe_rect` with a `48 dp`
  search field and a clipped list of `TOUCH_HEADING_DP` (`32.0`) headings and
  `TOUCH_ROW_DP` (`48.0`) command rows offset by `TouchPaletteState::scroll_px`.
  A press on the field opens the soft keyboard; the list opens without it.
- `route_touch_palette` ignores all non-pointer events (`TouchPaletteRoute::Ignored`)
  so keyboard navigation is untouched, distinguishes a vertical finger scroll
  (`> TOUCH_DRAG_THRESHOLD_DP = 8.0`) from a stationary row tap, clamps
  `scroll_px` to `0.0..=max_scroll`, and emits `Command::Cancel` on outside
  taps.

### 4. Shell routing and single-pass overlay rendering (`src/shell/options.rs`, `src/shell/app.rs`)

- `options::parse` recognizes `--tablet-ui` as a standalone boolean flag;
  `tablet_ui_enabled` enables it automatically on Android.
- `TabletShell` holds `TabletUiState`, `TouchPaletteState`, `SafeInsets`, and
  `dpi`. On every `InputEvent`, `dispatch_with_shell` routes through
  `command_palette::route_touch_palette` when the palette is open, then
  `tablet_ui::route` for dock/popovers/selection bar, then snaps `PointerDown`
  via `hit_selection_handle` before forwarding canvas events to `Editor`.
- During the overlay pass, `draw_overlay` renders `tablet_ui::draw` (dock,
  popovers, selection bar, and `18 dp` tablet handles) and
  `command_palette::draw_touch` (when open), plus the minimap when pinned from
  the Zoom popover (`TabletUiState::minimap_pinned`), keeping all chrome inside
  the single-sampled overlay pass (`ADR-T24-2`, `ADR-T24-5`).

## Try it

1. Run `cargo test tablet_ui` and `cargo test touch_palette` to see the host
   layout and routing tests exercise `Expanded` (`1440×900 dp`), `Medium`
   (`800×1280 dp`), and `Compact` (`540×900 dp`) viewports with asymmetric
   safe insets.
2. Start the desktop binary with `cargo run -- --tablet-ui` and resize the
   window across `840 px` and `600 px` widths to watch the floating dock reflow
   live, drag the dock grip to the left/right edges, draw a shape, and select
   it to inspect the floating selection bar and enlarged handles.
3. Open `src/shell/tablet_ui.rs` and temporarily lower `MIN_TARGET_DP` below
   `48.0`, then run `cargo test dock_and_popover_controls_meet_48dp_minimum_target_size`
   to verify that the layout invariant catches undersized touch targets
   immediately.

## Further reading

- [[ADR-T231-1 Adaptive tablet touch interface and overlay routing]] — full
  decision record, alternatives considered, and rollback plan.
- [[T226 Tablet interaction proposal]] — accepted (`T1`–`T2`, `M1`–`M4`,
  `L1`–`L2`), deferred (`K1`, `G3`, `M5`), and rejected (`K2`) tablet features.
- [[ADR-0003 Headless core and thin shell]] — why touch layout and hit-routing
  stay in `src/shell/` instead of `crates/draw-core`.
- [[ADR-T24-5 Redraw budgets]] — overlay redraw budget constraints.
