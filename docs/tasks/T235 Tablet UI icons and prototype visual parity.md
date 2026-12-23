---
id: T235
title: Tablet UI icons and prototype visual parity
status: review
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

## Spec

Builds on [[ADR-0014 Minimal dependencies and no unsafe]] (zero external icon/SVG deps), [[ADR-T51-1 Single source of theme tokens]] (all colours from `theme::*`), [[ADR-T126-1 Translucent menu islands]], and [[ADR-T231-1 Adaptive tablet touch interface]].

### Planned public types and signatures

- `src/shell/ui_shapes.rs`:
  - `pub enum Icon`: crisp vector glyphs covering all dock tools (`Pen`, `Eraser`, `Line`, `Arrow`, `Rect`, `Ellipse`, `Grid`, `Text`, `Select`, `Bucket`, `Hand`), dock chrome (`Shapes`, `Style`, `Undo`, `Redo`, `Grip`, `Overflow`, `ChevronUp`, `ChevronDown`, `ChevronLeft`, `ChevronRight`), selection bar & overflow (`Duplicate`, `Copy`, `Cut`, `Lock`, `Unlock`, `Delete`, `Paste`, `SelectAll`, `Raise`, `Lower`, `ToTop`, `ToBottom`, `AlignLeft`, `AlignRight`, `AlignTop`, `AlignBottom`, `DistributeHorizontal`, `DistributeVertical`), and popovers (`Minus`, `Plus`, `SmartSnap`, `GridSnap`, `Numbering`, `ResetView`, `FitView`, `Minimap`, `ClearBackground`).
  - `Icon::ALL: &'static [Icon]` and `Icon::from_tool(tool: Tool) -> Self`.
  - Pure geometry builders: `pub fn circle_fill(center: Vec2, radius: f32) -> Vec<Triangle>`, `pub fn circle_ring(center: Vec2, radius: f32, width: f32) -> Vec<Triangle>`, `pub fn stroke_segment(a: Vec2, b: Vec2, width: f32) -> Vec<Triangle>`, `pub fn stroke_polyline(points: &[Vec2], width: f32, closed: bool) -> Vec<Triangle>`, `pub fn arc_stroke(center: Vec2, radius: f32, start_angle: f32, sweep: f32, width: f32) -> Vec<Triangle>`, and `pub fn icon_triangles(icon: Icon, bounds: Aabb, stroke_width: f32) -> Vec<Triangle>`.
  - Batch/RenderCtx helpers: `push_icon`, `icon`, `push_circle`, `push_circle_ring`, `draw_circle`, `draw_circle_ring`.
- `src/shell/tablet_ui.rs`:
  - `pub enum DockGroup { Grip, Tools, Style, History, Navigation, Menu }` and `pub fn dock_control_group(kind: DockControlKind) -> DockGroup`.
  - `pub enum ControlChrome { Borderless, ActivePill, SubtlePill, Swatch }` and `pub fn dock_control_chrome(kind: DockControlKind, active: bool) -> ControlChrome`.
  - `DockLayout::dividers: Vec<Aabb>` — hairline `1 dp` dividers placed centered in the gap between adjacent controls of different `DockGroup`s (strictly inside `dock.frame`, disjoint from every control rect, omitted when collapsed or when gap `< 3 dp`).
  - `pub fn dock_control_icon(kind: DockControlKind, edge: DockEdge, collapsed: bool) -> Option<Icon>` — dispatches vector icons for all dock tools and controls (excluding dynamic `Pages`/`Zoom` text pills and circular `ColorDot` swatches).
  - `pub fn selection_control_icon(kind: SelectionControlKind) -> Option<Icon>` — dispatches vector icons for every selection bar and overflow action (excluding `ToggleColor` / `Color` circular swatches).
  - `pub fn stroke_width_tier(width_px: f32) -> usize` — maps `editor.style().width_px` to 4 visual thickness tiers (`0..4`) for the Style popover stroke-thickness bar strip (sanitizing non-finite/non-positive values to `0`).
- `src/shell/command_palette.rs`:
  - `pub const TOUCH_PANEL_RADIUS_DP: f32 = 18.0`, `pub fn touch_chip_radius(rect: Aabb) -> f32` (stadium pill radius `rect.height() * 0.5`), `pub fn quick_action_is_destructive(action: QuickAction) -> bool`, and `pub fn command_is_destructive(command: Command) -> bool`.
  - Prototype-aligned `draw_touch`: `18 dp` panel with `TOOLBAR_ACTIVE` border, rounded search pill header, stadium pill category chips, destructive `theme::RED` tint on `ClearPage` / `ClearAll`, and borderless command rows separated by subtle hairlines with active-row highlight.

### Acceptance criteria

- **AC-1 (Vector icons for all dock tools and controls)** — Draw crisp, density-scaled vector icons (sharing/extending `src/shell/ui_shapes.rs`) for every tool (`Pen`, `Eraser`, `Line`, `Arrow`, `Rect`, `Ellipse`, `Grid`, `Text`, `Select`, `Bucket`, `Hand`), grouped `Shapes` button, `Style` (stroke-width/sliders icon), `Undo` / `Redo` curved arrows, grip handle dots (`⋮⋮`), overflow (`⋯`), page step chevrons, and collapse/expand chevron — removing raw ASCII abbreviations (`Pen`, `Ers`, `Ln`, `Arr`, `Rec`, `Ell`, `Grd`, `Txt`, `Sel`, `Sty`, `Shp`, `Und`, `Red`, `Hide`, `Show`, `::`, `...`) from the dock.
  - Tests:
    - `ui_shapes::tests::icon_triangles_cover_every_icon_inside_bounds_with_finite_vertices`
    - `ui_shapes::tests::icon_triangles_degenerate_or_non_finite_bounds_returns_empty`
    - `ui_shapes::tests::icon_from_tool_maps_every_tool_to_distinct_icon`
    - `tablet_ui::tests::dock_controls_dispatch_vector_icons_without_ascii_abbreviations`
- **AC-2 (Vector icons for contextual selection bar & popovers)** — Render vector icons for selection bar actions (`Duplicate`, `Copy`, `Cut`, circular `Colour` swatch, `Lock`, `Delete` trash icon in `theme::RED`, `⋯` overflow) and popover controls (`WidthDown`/`WidthUp` with visual 4-tier stroke-thickness bar strip, `Align`/`Distribute`/`Z-order`/`Paste`/`SelectAll` icons, `SmartSnap`/`GridSnap`/`Numbering` toggle icons, `ResetView`/`FitView`/`Minimap` icons, and `ClearBackground` icon; page tiles use clean numbers plus occupancy dots instead of `P1*`).
  - Tests:
    - `tablet_ui::tests::selection_bar_and_overflow_dispatch_vector_icons_for_all_actions`
    - `tablet_ui::tests::popover_controls_dispatch_icons_and_stroke_width_tiers`
- **AC-3 (Visual parity with `tablet-prototype.html`)** — Match the prototype's Kanagawa Dragon styling and visual hierarchy using `theme::*` tokens only: translucent island container (`MENU_ISLAND`, `MENU_ISLAND_ALPHA`) with `1 dp` border and `16 dp` outer radius, hairline group dividers (`DockLayout::dividers`) separating tool / colour-style / history / page-zoom / menu groups instead of heavy borders around every inactive button (`ControlChrome::Borderless`), highlighted active pill (`TOOLBAR_ACTIVE_FILL` + `TOOLBAR_ACTIVE` border + `MENU_ACTIVE_BRIGHT` icon), circular colour dots (`22–26 dp` visual inside `48 dp` hit targets) with outer circular selection ring, compact `Pages`/`Zoom` pills (`ControlChrome::SubtlePill`), stadium-rounded collapsed pill, and clean popover/selection-bar/touch-palette framing (`MENU_PANEL_ALPHA`, `TOOLBAR_ACTIVE` accent frame on selection bar and touch command palette, pill category chips, clean borderless command rows).
  - Tests:
    - `tablet_ui::tests::dock_layout_emits_disjoint_group_dividers_between_control_groups`
    - `tablet_ui::tests::dock_button_chrome_uses_borderless_inactive_icons_and_pill_indicators`
    - `command_palette::tests::touch_palette_visual_style_uses_pill_chips_and_clean_rows`
- **AC-4 (Consistent hit targets & safe zones)** — Keep all `T1` (`>= 48 dp` touch targets, disjoint controls) and `T2` (safe-inset clamping) guarantees intact across `Expanded` (`1280×800` Tab M11 landscape & `1440×900`), `Medium` (`800×1280` portrait), and `Compact` (`540×900`) size classes, `Top`/`Left`/`Right` dock edges, and both `RightHanded`/`LeftHanded` modes, with all dividers strictly inside `dock.frame` and disjoint from controls.
  - Tests:
    - `tablet_ui::tests::t235_dock_dividers_and_style_popover_preserve_48dp_targets_and_safe_insets`
    - Existing T231 tests (`dock_and_popover_controls_meet_48dp_minimum_target_size`, `all_tablet_ui_surfaces_stay_strictly_inside_safe_insets`, `tablet_ui_reflows_expanded_and_medium_within_android_safe_insets_across_rotations`)
- **AC-5 (Desktop `--tablet-ui` preview & host tests)** — All existing `tablet_ui`, `command_palette`, `ui_shapes`, `toolbar`, `theme`, and `app` tests pass alongside the new tests; desktop classic toolbar (`--tablet-ui` off) and desktop `command_palette::draw` stay completely unchanged; zero macroquad draw calls in owned modules and zero colour literals outside `theme.rs`; `scripts/check.sh` and `scripts/android.sh check` stay green.
  - Tests:
    - `ui_shapes::tests::push_icon_emits_triangles_for_every_icon_without_macroquad_calls`
    - `tablet_ui::tests::tablet_ui_uses_no_macroquad_draw_calls_and_overlay_layout_is_fast`
    - `theme::tests::guard_finds_no_colour_literal_outside_theme`
    - Full `scripts/check.sh` and `scripts/android.sh check`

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

- [x] spec — `docs(T235): specify tablet UI icons and prototype parity criteria`
- [x] tests — `test(T235): add failing tests for tablet UI icons and visual layout`
- [x] models — `feat(T235): add shared vector icon primitives`
- [x] behaviour — `feat(T235): render vector icons and prototype-aligned tablet UI`
- [x] quality — `chore(T235): pass clippy, rustfmt, and Android cross-check`
- [x] docs — `docs(T235): finalize task note and mark for review`

## Learning path

None (`feature: ""`, `tutorial: ""`): visual refinement of [[Touch interface]] (T231).

## Log

- 2026-12-21 — Created task from live Lenovo Tab M11 testing feedback: replace ASCII button abbreviations with proper vector icons and align the tablet UI styling closely with `docs/proposals/tablet-prototype.html`.
- 2026-12-21 — Branched `task/T235-tablet-ui-icons-and-prototype-parity` from `task/T234-android-rotation-and-egl-surface-resize` (which forked before `feee728`, so T235's task note is carried onto this branch) and refined AC-1..AC-5 with concrete types, signatures, and test functions.
- 2026-12-21 — UNATTENDED CHOICE: Style popover keeps `WidthDown`/`WidthUp` as the interactive `48 dp` buttons (since `crates/draw-core` `Command` only exposes `WidthDown`/`WidthUp` and is outside Files owned) and displays a 4-tier visual stroke-thickness bar strip between them synced to `editor.style().width_px`.
- 2026-12-21 — UNATTENDED CHOICE: Hairline `1 dp` dock group dividers are centered inside the existing `MIN_GAP_DP` (`8 dp`) spacing between adjacent `DockGroup`s (omitted if gap `< 3 dp`) so `Expanded` continues to fit cleanly on `1280×800 dp` (Lenovo Tab M11 landscape) without growing the dock island.
- 2026-12-22 — Quality: fixed clippy 1.100 lints. In T235's tests the changes are mechanical (`assert_eq!`/`assert_ne!` against empty, inline format args, `Copy` state passed by value, over-long tests split into helpers); no assertion was removed or weakened. `scripts/check.sh` and `scripts/android.sh check` are green.
- 2026-12-22 — Ready for review: `scripts/check.sh` is green. No new ADR, feature note or tutorial (`feature: ""`, `tutorial: ""`).
- 2026-12-22 — For the integrator: [[Touch interface]] is outside Files owned and was not edited; its "Tap `...` on the dock" now refers to the `⋯` overflow icon.
- 2026-12-22 — Manual checks pending: visual inspection with `cargo run -- --tablet-ui` on desktop and on the Lenovo Tab M11, compared with `docs/proposals/tablet-prototype.html`.
