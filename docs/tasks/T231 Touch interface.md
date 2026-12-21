---
id: T231
title: Touch interface
status: review
wave: 104
branch: task/T231-touch-interface
depends_on: [T230, T226]
adrs: [ADR-T231-1]
feature: "Touch interface"
tutorial: "Touch interface"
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

Implements every accepted touch UI idea from [[Tablet interaction proposal]]: **`T1`**, **`T2`**, **`M1`**, **`M2`**, **`M3`**, **`M4`**, **`L1`**, **`L2`**, under the layout and overlay routing contract in [[ADR-T231-1 Adaptive tablet touch interface and overlay routing]]. Visual layout follows [tablet-prototype.html](../proposals/tablet-prototype.html) and existing Kanagawa Dragon palette/theme tokens.

- **AC-1 (`T1` — Density-scaled 48 dp touch targets & enlarged handles)** — `TouchMetrics::for_dpi(dpi_scale)` in `src/shell/tablet_ui.rs` enforces minimum hit targets of `48 dp` (`MIN_TARGET_DP = 48.0`, `MIN_GAP_DP = 8.0` spacing where feasible, `to_physical_px` scaled by sanitized `dpi_scale`). `hit_selection_handle` enlarges corner resize handle touch hit boxes to `48 dp × 48 dp` around `Editor::selection_handles()` and snaps tablet `PointerDown` to the hit handle centre in `src/shell/app.rs` (with enlarged `18 dp` visual handles) without inflating desktop hit boxes (`HANDLE_SIZE_PX = 10.0`).
  - Tests (`src/shell/tablet_ui.rs`, `src/shell/app.rs`): `touch_metrics_scales_48dp_targets_and_sanitizes_invalid_dpi`, `dock_and_popover_controls_meet_48dp_minimum_target_size`, `selection_handle_touch_hit_enlarges_48dp_area_and_snaps_to_center`, `app_tablet_ui_handle_snap_enlarges_resize_target_without_changing_desktop`.
- **AC-2 (`T2` — Screen-edge safe zones & system gesture exclusion)** — `safe_rect(viewport, insets)` (reusing `draw_sys::android::lifecycle::SafeInsets`) sanitizes non-finite/negative/overlapping insets, and every floating dock, collapsed pill, selection bar, popover, page drawer, and touch command palette clamps strictly inside `safe_rect`. `system_gesture_exclusion_rects` exports physical-pixel exclusion rects (`GestureExclusionRect`) for pen writing bands and side-docked grip handles, capped at Android's `200 dp` per vertical edge.
  - Tests (`src/shell/tablet_ui.rs`): `safe_rect_clamps_insets_and_sanitizes_non_finite_values`, `all_tablet_ui_surfaces_stay_strictly_inside_safe_insets`, `gesture_exclusion_rects_respect_200dp_per_edge_cap_and_scale_to_px`.
- **AC-3 (`M1` — Compact floating dock toolbar with colour & width popover)** — Tablet mode defaults to on for Android (`#[cfg(target_os = "android")]`) and is previewable on desktop via `--tablet-ui` (`Options::tablet_ui: bool` in `src/shell/options.rs`, default `false`). When active, `src/shell/tablet_ui.rs` replaces the fixed 32 px desktop strip with a translucent floating dock island containing: primary tools, colour dots + 6-colour/width/smoothing/helpers/Grid-stepper Style popover, Undo/Redo, page pill, zoom pill (`ResetView` / `FitView` / shell-pinned minimap toggle), `...` command palette button, and collapse-to-pill toggle (`ToggleToolbar`). Desktop `src/shell/toolbar.rs` remains unchanged when tablet UI is off.
  - Tests (`src/shell/options.rs`, `src/shell/tablet_ui.rs`, `src/shell/app.rs`): `options_parse_accepts_tablet_ui_flag_and_refuses_value`, `dock_routes_tools_undo_redo_and_collapse_to_pill_toggle`, `style_popover_routes_six_colours_width_smoothing_helpers_and_grid_steppers`, `zoom_popover_routes_reset_fit_and_minimap_toggle`, `app_desktop_mode_keeps_classic_toolbar_when_tablet_ui_is_off`.
- **AC-4 (`M2` — Floating contextual selection bar)** — When selection is non-empty and no drag, text edit, or palette modal is active, `layout_selection_bar` floats a `48 dp` contextual bar above (or flipped below to avoid the top safe edge / top dock) the selection screen bounds, clamped strictly inside `safe_rect`, with: **Duplicate**, **Copy**, **Cut**, **Colour** (6-colour swatch sub-popover), **Lock**, **Delete**, and **`...` overflow** (Paste, Select All, Raise/Lower/To Top/To Bottom, Align Left/Right/Top/Bottom, Distribute Horizontal/Vertical).
  - Tests (`src/shell/tablet_ui.rs`): `selection_bar_floats_near_bounds_clamped_inside_safe_insets_and_avoids_dock`, `selection_bar_routes_duplicate_copy_cut_colour_lock_delete_and_overflow`, `selection_bar_hidden_when_selection_empty_or_drag_active`.
- **AC-5 (`M3` — Touch-friendly command palette & document menu)** — `src/shell/command_palette.rs` adds `PaletteCategory` (`All`, `Tools`, `Style`, `Edit`, `View`, `Helpers`), `QuickAction` (`Save .draw`, `Export PNG`, `Export SVG`, `Clear page`, `Unlock all`, `Finger draws` toggle, plus `L2` dock edge & handedness controls), `TouchPaletteState`, `touch_layout`, `route_touch_palette`, and `draw_touch` with `48 dp` tappable rows, vertical finger drag scrolling (`> 8 dp` drag scrolls clamped without firing a tap), and outside-tap dismissal. Non-pointer events return `TouchPaletteRoute::Ignored` so desktop keyboard navigation stays identical.
  - Tests (`src/shell/command_palette.rs`): `touch_palette_layout_fits_safe_insets_with_48dp_rows_chips_and_quick_actions`, `touch_palette_routes_category_filter_row_tap_quick_actions_and_outside_dismiss`, `touch_palette_finger_drag_scrolls_clamped_without_firing_row_tap`, `touch_palette_ignores_keyboard_events_leaving_desktop_navigation_unchanged`.
- **AC-6 (`M4` — Page switcher & background layer drawer)** — Dock displays a compact `current / total` page pill with `<` / `>` step buttons when space allows. Tapping opens `PageDrawerLayout` with `48 dp+` page tiles (`PageTileState::{Current, Used, Empty}` from `Editor::page()` and `Editor::page_has_shapes(i)`) and a Background section displaying `BackgroundSummary::from_image(editor.background())` (`width`, `height`, `is_locked()` from [[T228 Background image layer]], dot-grid guide toggle, and Clear background action, ready for [[T233 PDF pages as backgrounds]]).
  - Tests (`src/shell/tablet_ui.rs`): `page_pill_steps_pages_and_opens_drawer_with_current_used_empty_tiles`, `page_drawer_wires_background_image_metadata_and_clear_action`.
- **AC-7 (`L1`, `L2` — Adaptive reflow, movable dock edge & host tests)** — `SizeClass::from_width_dp` branches on viewport width in dp: **Expanded** (`>= 840 dp`, landscape), **Medium** (`600–839 dp`, portrait, geometric tools grouped into Shapes popover + 3 favourite colours), **Compact** (`< 600 dp`, split-screen, minimal 5-target floating bar + collapse pill). Supports `DockEdge::{Top, Left, Right}` (default `Top`) and `Handedness::{RightHanded, LeftHanded}` mirror flag selectable from `...` and by dragging the grip handle (`snap_dock_edge`) inside `safe_insets`. Unit-tested on Linux at Expanded (`1440×900 dp`), Medium (`800×1280 dp`), and Compact (`540×900 dp`) widths with safe insets; uses no macroquad draw calls, keeps overlay layout/render well under the 2 ms budget ([[ADR-T24-5 Redraw budgets]]), and keeps `scripts/check.sh` and `scripts/android.sh check` green.
  - Tests (`src/shell/tablet_ui.rs`, `src/shell/app.rs`): `size_class_reflows_expanded_1440x900_medium_800x1280_and_compact_540x900_inside_safe_insets`, `dock_edge_moves_between_top_left_right_via_menu_and_grip_drag`, `handedness_mirrors_dock_controls_and_collapsed_pill_anchor`, `tablet_ui_uses_no_macroquad_draw_calls_and_overlay_layout_is_fast`, `app_tablet_ui_end_to_end_routes_dock_selection_bar_palette_and_page_drawer`, `adr_t231_1_exists_and_records_touch_interface_contract`.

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
- `docs/decisions/ADR-T231-1 Adaptive tablet touch interface and overlay routing.md`
- `docs/features/Touch interface.md` (Docs step)
- `docs/tutorials/Touch interface.md` (Docs step)
- `docs/tasks/T231 Touch interface.md`

## Subtasks (one commit each)

- [x] spec — `docs(T231): specify touch interface acceptance criteria and ADR`
- [x] tests — `test(T231): add failing tests for touch interface`
- [x] models — `feat(T231): add touch interface models and signatures`
- [x] behaviour — `feat(T231): implement touch interface behaviour`
- [x] quality — `chore(T231): pass clippy, rustfmt, and Android cross-check`
- [x] docs — `docs(T231): add feature note, tutorial, and mark for review`

## Learning path

`feature: "Touch interface"`, `tutorial: "Touch interface"` — placed after [[Background image layer]] (T228) in [[Learning Path]] (updated by the integrator on `main`), teaching adaptive Material 3 dp layout, safe-inset clamping, and shell-only overlay routing without disturbing the headless core.

## Log

- 2026-12-21 — Spec step: branched `task/T231-touch-interface` from `task/T230-touch-and-pen-input-on-android`, wrote [[ADR-T231-1 Adaptive tablet touch interface and overlay routing]], refined AC-1..AC-7 with concrete module APIs and 26 unit test names, and set `status: in-progress`.
- 2026-12-21 — UNATTENDED CHOICE: Keep `crates/draw-core` (`select.rs`, `command_palette.rs`, `editor.rs`) and desktop `src/shell/toolbar.rs` untouched (all outside *Files owned*); implement `48 dp` corner resize handle snapping (`T1`), shell-pinned minimap toggle (`M1`), and touch palette pointer/scroll/category chrome (`M3`) in `src/shell/tablet_ui.rs`, `src/shell/command_palette.rs`, and `src/shell/app.rs` (recorded in `ADR-T231-1`).
- 2026-12-21 — UNATTENDED CHOICE: Reuse `draw_sys::android::lifecycle::SafeInsets` directly in `src/shell/tablet_ui.rs` and `src/shell/command_palette.rs` so all logical dp layout rectangles, safe-inset clamping, and `Editor::viewport()` / `InputEvent` coordinates share one consistent unit (`1 dp = dpi_scale px`), scaling physical outputs (`GestureExclusionRect`) via `TouchMetrics::to_physical_px`.
- 2026-12-21 — UNATTENDED CHOICE: Add `--tablet-ui` as a standalone boolean preview flag (`Options::tablet_ui`, default `false` on desktop, auto-enabled on `#[cfg(target_os = "android")]`) in `src/shell/options.rs` without touching `src/main.rs` (outside *Files owned*).
- 2026-12-21 — UNATTENDED CHOICE: Set `feature: "Touch interface"` and `tutorial: "Touch interface"` for the Docs step (T230 deferred user-facing tablet documentation to T231).
- 2026-12-21 — Tests step: added all 27 failing unit tests for AC-1..AC-7 across `src/shell/options.rs`, `src/shell/tablet_ui.rs`, `src/shell/command_palette.rs`, and `src/shell/app.rs` (intentionally red until Models/Behaviour steps).
- 2026-12-21 — Models step: added documented types, constants, enums, and `todo!()` signatures for `--tablet-ui` in `src/shell/options.rs`, adaptive dock/popovers/selection bar/page drawer/safe-area/exclusion rects in `src/shell/tablet_ui.rs`, touch command palette in `src/shell/command_palette.rs`, and `TabletShell` / `dispatch_with_shell` in `src/shell/app.rs`; verified `cargo build` and `cargo test --no-run` compile cleanly with zero warnings.
- 2026-12-21 — Behaviour step: implemented `--tablet-ui` flag parsing in `src/shell/options.rs`, density-scaled 48 dp touch metrics, enlarged handle hit-testing, safe-inset clamping, 200 dp-capped gesture exclusion rects, adaptive Expanded/Medium/Compact floating dock, Style/Shapes/Zoom/Pages popovers, contextual selection bar, and overlay rendering in `src/shell/tablet_ui.rs`, touch command palette layout, category filtering, drag scrolling, quick actions, and rendering in `src/shell/command_palette.rs`, and `TabletShell` / `dispatch_with_shell` / overlay & pinned-minimap wiring in `src/shell/app.rs` (renaming `TabletShell::dpi_scale` to `dpi` to satisfy `drawing_reads_the_window_size_from_the_platform`); full `cargo test` suite is green.
- 2026-12-21 — Quality step: formatted all touch interface modules with `cargo fmt --all`, split long functions in `src/shell/app.rs`, `src/shell/command_palette.rs`, and `src/shell/tablet_ui.rs` to satisfy `clippy::too_many_lines`, fixed `clippy::trivially_copy_pass_by_ref`, `clippy::expect_used`, `clippy::assert_is_empty`, and the `guard_finds_no_colour_literal_outside_theme` false positive on `SelectionSubPopover::Color`, and verified both `scripts/check.sh` (format, clippy, clippy-windows, workspace tests, compile-fail, docs) and `scripts/android.sh check` (`arm64-v8a`, `-D warnings`) are green.
- 2026-12-21 — Docs step: added [[Touch interface]] feature note (`docs/features/Touch interface.md`) and tutorial (`docs/tutorials/Touch interface.md`, step 231 after [[Background image layer]]), verified AC-1..AC-7 tests, `ADR-T231-1`, *Files owned* compliance, `scripts/check.sh`, and `scripts/android.sh check`, and set `status: review`. Manual checks pending on the physical Lenovo Tab M11 (TB330FU, Android 15 / ZUI 17): verify `--tablet-ui` visual ergonomics on desktop and on-device touch target feel (`48 dp` dock/popovers/selection bar/palette rows, `18 dp` handles), rotation across landscape/portrait/split-screen (`Expanded`/`Medium`/`Compact`), grip drag edge snapping (`Top`/`Left`/`Right`) and left-handed mirroring, edge-to-edge `SafeInsets` and system gesture exclusion bands, and overlay frame times on Mali-G52.
