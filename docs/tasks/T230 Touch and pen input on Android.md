---
id: T230
title: Touch and pen input on Android
status: review
wave: 103
branch: task/T230-touch-and-pen-input-on-android
depends_on: [T229, T226]
adrs: [ADR-T230-1]
feature: ""
tutorial: ""
tags: [task, android, input, pen]
---

# T230 Touch and pen input on Android

## Goal

Pen and fingers drive draw on the tablet: `AMotionEvent` becomes `RawEvent` with tool type, pressure, tilt, historical samples, hover and the stylus button. The gesture set and the pen and finger roles are the ones accepted in [[T226 Tablet interaction proposal]].

Part of the Android port, planned on 2026-12-19: [[T226 Tablet interaction proposal]] comes first, then T227–T233. The spec step of each task turns the draft below into acceptance criteria with tests.

## Known facts (2026-12-19)

- Target device: Lenovo Tab M11 (TB330FU), Android 15 (ZUI 17), Mali-G52 (OpenGL ES 3.2), with its stylus. The owner writes maths by hand there today, in Nebo.
- What already carries over: the headless core ([[ADR-0003 Headless core and thin shell]]), the `Gpu` and `Platform` traits ([[ADR-T140-1 The Gpu and Platform traits]]), the OpenGL ES 3.0 backend over EGL ([[ADR-T145-1 GL context, function table and Gpu over OpenGL ES 3.0]]), pen pressure ([[ADR-T35-2 Pressure as per-point width factors on pen strokes]]), pen samples in `RawEvent` ([[ADR-T162-1 RawEvent carries the backend records and the pen samples]]) and device loss ([[ADR-T189-2 Device loss in the Gpu trait]]).
- Rules that hold: no new crate in a desktop build unless an ADR allows it ([[ADR-0014 Minimal dependencies and no unsafe]]); the file format promise ([[ADR-T108-1 The draw file format and its promise]]); the redraw budgets ([[ADR-T24-5 Redraw budgets]]); the binary limit ([[ADR-T82-1 Shipped binary limit of 20 MiB]]); Linux and Windows behaviour does not change.

## Spec

Implements every accepted input and gesture idea from [[Tablet interaction proposal]]: **`P1`**, **`P2`**, **`P3`**, **`P4`**, **`G1`**, **`G2`**, **`G4`**, under the arbitration contract in [[ADR-T230-1 Android touch and pen input arbitration]].

- **AC-1 (`P1` — Pen draws, finger pans and zooms)** — In stylus-aware mode (`TouchConfig::finger_draws == false`, default on Android), `ToolType::Stylus` / `ToolType::Eraser` drive the active drawing/editing tool (`PointerButton::Left` with pressure), while `ToolType::Finger` navigates (1-finger drag beyond slop emits `PointerButton::Middle` pan; stationary 1-finger tap leaves no stray marks; 2-finger pan/pinch). Expose `TouchConfig::finger_draws: bool` / `TouchRouter::set_finger_draws(bool)` (default `false`, wired from `M3` in T231) so a user without a stylus can draw with a single finger (`PointerButton::Left`, `pressure: None`) while preserving 2-finger pinch/pan (cancelling any embryonic dot via `Command::Cancel`).
  - Tests (`src/shell/touch.rs`): `touch_stylus_draws_with_left_button_and_pressure`, `touch_finger_pans_by_default_without_drawing`, `touch_finger_draws_toggle_routes_single_finger_to_active_tool`, `touch_finger_draws_still_allows_two_finger_pinch_by_cancelling_dot`.
- **AC-2 (`P2` — Stylus barrel button & flipped eraser end)** — Holding `AMOTION_EVENT_BUTTON_STYLUS_PRIMARY` (`stylus_primary: true`) or using `ToolType::Eraser` maps to `PointerButton::Right` (temporary eraser in `Editor`) for the duration of the stroke and restores the previous tool on lift. Pressing `stylus_primary` mid-stroke triggers desktop-matching right-button takeover (`PointerDown { button: PointerButton::Right }`).
  - Tests (`crates/draw-sys/src/android/input.rs`, `src/shell/touch.rs`): `input_batch_decodes_stylus_primary_button_and_eraser_tool`, `touch_stylus_barrel_button_and_eraser_end_erase_and_restore_tool`, `touch_stylus_barrel_button_pressed_mid_stroke_takes_over_as_eraser`.
- **AC-3 (`P3` — Hardware and software palm rejection)** — Honour `ACTION_CANCEL` and `AMOTION_EVENT_FLAG_CANCELED` (`0x20`) by decoding to `TouchPhase::Cancel` (`canceled: true`) and cancelling any active finger pan, pinch, tap, or `finger_draws` stroke cleanly without leaving stray marks or firing Undo/Redo. Ignore finger touches while the stylus is hovering, touching down, or within `TouchConfig::palm_grace_ms` (default `350 ms`, configurable constant) after pen lift, and cancel any in-flight finger pan when the stylus lands. Reject contacts with `ToolType::Palm` (`AMOTION_EVENT_TOOL_TYPE_PALM = 5`), `touch_major / dpi >= palm_major_dp` (default `28.0 dp`), or `size >= palm_size_threshold` (default `0.45`), keeping rejected `pointer_id`s suppressed until lift/cancel.
  - Tests (`crates/draw-sys/src/android/input.rs`, `src/shell/touch.rs`): `input_batch_maps_action_cancel_and_flag_canceled_and_palm_tool`, `touch_palm_rejected_while_pen_hovering_down_and_during_grace_window`, `touch_palm_rejected_by_tool_type_and_contact_size_thresholds`, `touch_action_cancel_and_flag_canceled_abort_finger_gesture_without_stray_marks`, `touch_pen_landing_cancels_inflight_finger_pan_cleanly`.
- **AC-4 (`P4` — Hover cursor & historical high-rate samples)** — `decode_motion_batch` in `crates/draw-sys/src/android/input.rs` unpacks every historical frame (`HistoricalFrame`, modelling `getHistoricalX/Y/Pressure/AxisValue`) in chronological order before `current` with pressure and tilt (`AXIS_TILT`, `AXIS_ORIENTATION`), sanitizing non-finite values, and `emit_pen_raw_events` emits `RawEvent::Tablet { x, y, pressure }` + pointer events for every historical and current pen sample ([[ADR-T162-1 RawEvent carries the backend records and the pen samples]]). `Collector` in `src/shell/input_map.rs` replays historical pen samples and tracks `PenAxes { tilt, orientation }` without changing desktop paths. `ACTION_HOVER_ENTER` / `ACTION_HOVER_MOVE` / `ACTION_HOVER_EXIT` update/clear `HoverCursor`, and `src/shell/app.rs` draws a subtle overlay ring sized to the active pen width or eraser radius and tinted with the active palette colour.
  - Tests (`crates/draw-sys/src/android/input.rs`, `src/shell/input_map.rs`, `src/shell/touch.rs`, `src/shell/app.rs`): `input_batch_unpacks_historical_samples_with_pressure_tilt_and_orientation`, `input_batch_sanitizes_non_finite_coords_and_axes`, `collector_replays_historical_pen_samples_and_tracks_tilt_axes`, `touch_hover_move_and_exit_update_and_clear_hover_cursor`, `app_hover_cursor_ring_metrics_follow_tool_width_and_eraser`.
- **AC-5 (`G1` — Two-finger pinch zoom and pan)** — Two-finger touch smoothly pans by midpoint delta (`PointerButton::Middle`) and pinch-zooms around the midpoint (`InputEvent::Scroll` with exact `ln(span / prev_span) / ln(ZOOM_STEP)`) reusing the cached document layer ([[ADR-T26-1 Reuse the document layer during pan and zoom]]), clamping zoom to `ZOOM_MIN..=ZOOM_MAX` in `Editor` and ignoring degenerate spans below `pinch_min_span_dp` (`8.0 dp`) or non-finite inputs.
  - Tests (`src/shell/touch.rs`): `touch_two_finger_pinch_zooms_around_midpoint_and_pans`, `touch_two_finger_pinch_clamps_to_editor_zoom_bounds_and_ignores_tiny_span`.
- **AC-6 (`G2` — Two-finger tap undo & three-finger tap redo)** — Quick 2-finger tap (`<= 250 ms`, `< 12 dp` travel, no pen active, not canceled) triggers `Command::Undo` (plus `GestureNotice::Undo`); quick 3-finger tap triggers `Command::Redo` (plus `GestureNotice::Redo`). Dragging past tap slop (pinch/pan), exceeding duration, pen proximity, or palm cancellation disqualifies the tap cleanly.
  - Tests (`src/shell/touch.rs`): `touch_two_finger_quick_tap_emits_undo`, `touch_three_finger_quick_tap_emits_redo`, `touch_multi_finger_tap_disqualified_by_drag_duration_or_palm_cancel`.
- **AC-7 (`G4` — Hold-at-end stroke shape recognition, ADR & host tests)** — Holding the pen tip still (`<= 8 dp`) for `>= 350 ms` at the end of a `Tool::Pen` stroke (`>= 12 dp` travel) checks recognition readiness (`editor.preview().as_ref().and_then(recognize::recognize).is_some()`) and, when recognized, commits `PointerUp` + `Command::RecognizeShape` ([[ADR-T109-1 Shape recognition on Z]], [[ADR-T117-1 Scored shape recognition with looser limits]]) with a fading overlay confirmation ring (`TouchOverlay` in `src/shell/app.rs`); unrecognized handwriting is never cut off on pause. All touch/pen arbitration, palm rejection, pinch-zoom, 2/3-finger tap, and hold-at-end state machines live in pure, platform-independent Rust modules unit-tested on Linux (`scripts/check.sh`) and compile cleanly for Android (`scripts/android.sh check`) and Windows (`clippy-windows`); desktop mouse/pen behaviour does not change. Record the arbitration contract in `docs/decisions/ADR-T230-1 Android touch and pen input arbitration.md`.
  - Tests (`src/shell/touch.rs`, `src/shell/app.rs`): `touch_hold_at_end_triggers_recognize_shape_and_pulse_when_recognized`, `touch_hold_at_end_does_not_fire_on_quick_lift_short_tap_or_movement`, `touch_hold_at_end_does_not_cut_unrecognized_handwriting`, `app_dispatch_touch_actions_drives_editor_pen_pan_pinch_undo_redo_and_hold_recognize`, `adr_t230_1_exists_and_records_arbitration_contract`.

## Out of scope

- Floating dock toolbar, selection bar, palette, page drawer, and safe-zone UI chrome (T231).
- Long-press context menu (`G3`, deferred as `later`).
- On-screen keyboard / IME (`K1`, deferred as `later`).
- Handwriting-to-TeX (`K2`, `rejected`).

## Files owned

- `crates/draw-sys/src/android/input.rs`
- `src/shell/input_map.rs`
- `src/shell/tablet.rs` (or new `src/shell/touch.rs` + `src/shell/mod.rs`)
- `src/shell/app.rs` (routing touch/pen events & hover cursor)
- `docs/decisions/ADR-T230-1*.md` (if needed for gesture/arbitration contract)
- `docs/tasks/T230 Touch and pen input on Android.md`

## Subtasks (one commit each)

- [x] spec — `docs(T230): specify touch and pen input acceptance criteria and ADR`
- [x] tests — `test(T230): add failing tests for touch and pen input`
- [x] models — `feat(T230): add touch and pen input models and signatures`
- [x] behaviour — `feat(T230): implement touch and pen input behaviour`
- [x] quality — `chore(T230): pass clippy, rustfmt, and Android cross-check`
- [x] docs — `docs(T230): finalize task note and mark for review`

## Learning path

None (`feature: ""`, `tutorial: ""`): T230 implements the Android touch/pen input pipeline and pure gesture state machines (`P1`–`P4`, `G1`, `G2`, `G4`); user-facing tablet docs follow once [[T231 Touch interface]] completes the Android UI.

## Log

- 2026-12-20 — Spec step: branched `task/T230-touch-and-pen-input-on-android` from `task/T229-android-platform`, wrote [[ADR-T230-1 Android touch and pen input arbitration]], refined AC-1..AC-7 with concrete module APIs and 21 unit test functions, and set `status: in-progress`.
- 2026-12-20 — UNATTENDED CHOICE: Keep `RawEvent` (`crates/draw-sys/src/platform.rs`) and T229's `MotionSample` / `decode_motion_sample` signatures unchanged so `ffi.rs`, desktop backends, and `tests/shell_fuzz.rs` (outside T230 *Files owned*) stay untouched; add rich multi-pointer/historical/tilt/palm decoding (`MotionBatch`, `TouchSample`, `decode_motion_batch`, `emit_pen_raw_events`) in `crates/draw-sys/src/android/input.rs` and document the follow-up `ffi.rs` NDK symbol wiring in `ADR-T230-1`.
- 2026-12-20 — UNATTENDED CHOICE: Place the pure touch/pen arbitration, palm-rejection, pinch-zoom/pan, 2/3-finger tap, and hold-at-end state machines in a new `src/shell/touch.rs` (exported from `src/shell/mod.rs`) rather than overloading `src/shell/tablet.rs`, keeping desktop `--tablet` startup detection isolated.
- 2026-12-20 — UNATTENDED CHOICE: In `G4` hold-at-end shape recognition, check `editor.preview().as_ref().and_then(core::recognize::recognize).is_some()` on the 350 ms dwell before emitting `PointerUp` + `Command::RecognizeShape`, so pausing mid-word on unrecognized handwriting never severs a stroke while recognizable geometric shapes snap cleanly with an overlay confirmation pulse.
- 2026-12-20 — UNATTENDED CHOICE: Keep `feature: ""` and `tutorial: ""` (matching T227 and T229), deferring user-facing tablet documentation until T231 completes the Android touch UI.
- 2026-12-20 — Tests step: added all 27 failing unit tests across `crates/draw-sys/src/android/input.rs`, `src/shell/input_map.rs`, `src/shell/touch.rs`, and `src/shell/app.rs` covering AC-1..AC-7 (`P1`–`P4`, `G1`, `G2`, `G4`, and `ADR-T230-1`) and verified `cargo test --no-run` and `cargo test -p draw-sys --no-run` fail only on the unimplemented T230 types and functions.
- 2026-12-21 — Models step: added documented types, constants, and `todo!()` method signatures across `crates/draw-sys/src/android/input.rs`, `src/shell/input_map.rs`, `src/shell/touch.rs`, and `src/shell/app.rs`, and verified `cargo build`, `cargo test -p draw-sys --no-run`, and `cargo test --lib --no-run` compile cleanly with zero warnings.
- 2026-12-21 — Behaviour step: implemented `decode_motion_batch` and `emit_pen_raw_events` in `crates/draw-sys/src/android/input.rs`, `Collector::replay_pen_samples` / `last_pen_axes` in `src/shell/input_map.rs`, the full `TouchRouter` state machine (`P1`–`P4`, `G1`, `G2`, `G4`) in `src/shell/touch.rs`, and `TouchOverlay`, `hover_cursor_ring_metrics`, `draw_touch_overlay`, `is_preview_recognizable`, and `dispatch_touch_actions` in `src/shell/app.rs`; all 56 `draw-sys` lib tests and 663 `draw` lib tests pass with zero warnings.
- 2026-12-21 — Quality step: formatted workspace with `cargo fmt --all`, resolved clippy diagnostics (`wildcard_enum_match_arm` and `match_same_arms` in `crates/draw-sys/src/android/input.rs`, `too_many_lines` and `assert_is_empty` in `src/shell/touch.rs`, `too_many_lines` and `expect_used` in `src/shell/app.rs` tests), and verified `scripts/check.sh` (format, clippy, clippy-windows, workspace tests, compile-fail, docs) and `scripts/android.sh check` (`arm64-v8a` with `-D warnings`) are green.
- 2026-12-21 — Docs step: verified AC-1..AC-7 (all 27 specified unit tests across `crates/draw-sys/src/android/input.rs`, `src/shell/input_map.rs`, `src/shell/touch.rs`, and `src/shell/app.rs`), `ADR-T230-1` (`status: accepted`), files owned (`git diff --name-only task/T229-android-platform..HEAD` stays strictly within *Files owned*; zero new dependencies; no shared indexes modified), and clean commit history; no feature or tutorial note applies (`feature: ""`, `tutorial: ""`; user-facing tablet docs follow in [[T231 Touch interface]]). Re-verified `scripts/check.sh` green and set `status: review`. Manual checks for owner: review the four `UNATTENDED CHOICE:` entries above, and verify on the Lenovo Tab M11 (TB330FU, Android 15 / Mali-G52 with stylus) once the `ffi.rs` NDK multi-pointer/historical/tilt symbol bridge noted in `ADR-T230-1` and full Android render loop are wired: pen drawing with pressure vs. finger pan/zoom and `finger_draws` toggle (`P1`), barrel button and flipped eraser end (`P2`), hardware/software palm rejection while hovering, drawing, and during the 350 ms grace window (`P3`), hover cursor ring sizing/tint and smooth high-rate historical strokes (`P4`), two-finger pinch-zoom/pan around midpoint (`G1`), two-finger tap Undo and three-finger tap Redo (`G2`), and hold-at-end shape recognition pulse without cutting off handwriting (`G4`).
