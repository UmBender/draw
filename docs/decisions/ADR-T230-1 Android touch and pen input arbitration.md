---
id: ADR-T230-1
title: Android touch and pen input arbitration
status: accepted
kind: decision
date: 2026-12-20
task: T230
builds_on: [ADR-0003, ADR-0013, ADR-0014, ADR-T12-1, ADR-T24-5, ADR-T26-1, ADR-T35-2, ADR-T109-1, ADR-T117-1, ADR-T140-1, ADR-T162-1, ADR-T229-1]
amends: []
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr, android, input, pen, touch, gestures]
---

# ADR-T230-1 Android touch and pen input arbitration

## Context

[[T229 Android platform]] introduced the zero-dependency Android `Platform`
backend (`crates/draw-sys/src/android/`) with a baseline mouse decoder in
`crates/draw-sys/src/android/input.rs` that explicitly deferred finger, stylus,
and eraser `AMotionEvent` samples (`MotionDisposition::DeferredToT230`).
[[T226 Tablet interaction proposal]] accepted seven touch/pen interaction
features for [[T230 Touch and pen input on Android]]:

- `P1`: pen draws, finger pans and zooms (with a `finger_draws` toggle).
- `P2`: stylus barrel button (`BUTTON_STYLUS_PRIMARY`) and flipped tail eraser
  (`TOOL_TYPE_ERASER`) act as a temporary eraser and restore the prior tool.
- `P3`: hardware and software palm rejection (`ACTION_CANCEL`,
  `FLAG_CANCELED`, `TOOL_TYPE_PALM`, contact size thresholds, stylus proximity
  lock, and post-lift grace window).
- `P4`: hover cursor ring (`ACTION_HOVER_MOVE` / `ACTION_HOVER_EXIT`) and
  historical high-rate sample unpacking with pressure and tilt (`AXIS_TILT`,
  `AXIS_ORIENTATION`).
- `G1`: two-finger pinch zoom and pan around the midpoint reusing the cached
  document layer ([[ADR-T26-1 Reuse the document layer during pan and zoom]]).
- `G2`: two-finger tap Undo and three-finger tap Redo disjoint from pinch.
- `G4`: hold-at-end stroke shape recognition invoking existing
  `Command::RecognizeShape` ([[ADR-T109-1 Shape recognition on Z]],
  [[ADR-T117-1 Scored shape recognition with looser limits]]).

Three structural constraints shape the boundary:

1. **Desktop isolation and zero `RawEvent` churn outside owned files.**
   `crates/draw-sys/src/platform.rs`, `crates/draw-sys/src/android/ffi.rs`,
   desktop backends (`wayland`, `x11`, `win32`), `crates/draw-core`, and
   `tests/shell_fuzz.rs` are outside T230's owned files and must remain
   untouched so Linux and Windows behaviour does not regress.
2. **Pure, safe, host-testable state machines.**
   Per [[ADR-T229-1 Android Platform backend and lifecycle]], `input.rs` and
   the entire `src/shell/` layer remain 100% safe Rust (`#![deny(unsafe_code)]`
   / `#![forbid(unsafe_code)]`) and must run all arbitration, palm-rejection,
   pinch-zoom, multi-finger tap, and hold-to-recognize unit tests on Linux via
   `scripts/check.sh`.
3. **Zero idle CPU and < 2 ms overlay budget.**
   Per [[ADR-T12-1 Blocking event loop with cached frame]] and
   [[ADR-T24-5 Redraw budgets]], hover cursor updates, hold-at-end dwell
   timers, and shape-recognition confirmation pulses must stay in the overlay
   pass and wake the event loop only while a dwell timer or fade pulse is
   actively pending.

## Decision

1. **Multi-pointer & historical `AMotionEvent` decoding in `crates/draw-sys/src/android/input.rs`.**
   - Preserve the T229 baseline (`MotionSample`, `MotionDisposition`,
     `decode_motion_sample`) unchanged so `ffi.rs` and `android/mod.rs` compile
     without edits.
   - Extend `ToolType` with `Palm` (`AMOTION_EVENT_TOOL_TYPE_PALM = 5`) and
     `MotionAction` with `PointerDown` (`5`), `PointerUp` (`6`), `HoverEnter`
     (`9`), and `HoverExit` (`10`), plus NDK flag/axis constants
     (`AMOTION_EVENT_FLAG_CANCELED = 0x20`, `AMOTION_EVENT_AXIS_PRESSURE`,
     `SIZE`, `TOUCH_MAJOR`, `TOUCH_MINOR`, `ORIENTATION`, `TILT`).
   - Introduce `PointerSample`, `HistoricalFrame`, `MotionBatch`, `TouchPhase`,
     `TouchSample`, `decode_motion_batch`, and `emit_pen_raw_events`.
   - `decode_motion_batch` unpacks every `HistoricalFrame` in chronological
     order before `current`, sanitizing non-finite coordinates/axes and clamping
     pressure to `0.0..=1.0`, tilt to `0.0..=FRAC_PI_2`, and size/major to
     `>= 0.0`. `ACTION_CANCEL` and `ACTION_POINTER_UP` with `FLAG_CANCELED`
     produce `TouchPhase::Cancel` with `canceled = true`.
   - `emit_pen_raw_events` converts each historical and current stylus/eraser
     sample into `RawEvent::Tablet { x, y, pressure }` paired with
     `RawEvent::PointerMove` / `RawEvent::Button` so `RawEvent` carries every
     high-rate pen sample in arrival order per
     [[ADR-T162-1 RawEvent carries the backend records and the pen samples]].
   - Full NDK `AMotionEvent` batch extraction (`AMotionEvent_getPointerCount`,
     `getPointerId`, `getHistorySize`, `getHistoricalX/Y/Pressure/AxisValue`,
     `getFlags`, `getEventTime`) into `MotionBatch` is documented here as the
     minimal `crates/draw-sys/src/android/ffi.rs` wiring step when connecting
     the live Android render loop (parallel to `ADR-T229-1`'s `draw-gfx` /
     `gpu_native.rs` boundary note).

2. **Tilt-aware pen sample replay in `src/shell/input_map.rs`.**
   - Keep `PenSample { pos, pressure }` and existing desktop `Collector` paths
     bit-for-bit unchanged.
   - Add `PenAxes { tilt, orientation }` and `Collector::replay_pen_samples` /
     `Collector::last_pen_axes` so historical and current Android stylus
     samples flow through `Collector` via `RawEvent::Tablet` + pointer events
     while preserving tilt and orientation metadata.

3. **Pure touch/pen arbitration in `src/shell/touch.rs`.**
   - Create `src/shell/touch.rs` (exported from `src/shell/mod.rs`) containing
     `TouchConfig`, `HoverCursor`, `GestureNotice`, `TouchAction`, and
     `TouchRouter` — keeping `src/shell/tablet.rs` focused on desktop `--tablet`
     startup detection.
   - **Stylus vs finger split (`P1`):** `ToolType::Stylus` drives
     `PointerButton::Left` with pressure; `ToolType::Finger` pans via
     `PointerButton::Middle` (after a `4 dp` pan-start deadzone so quick
     multi-finger taps emit no spurious pans) when `finger_draws == false`
     (default). When `finger_draws == true` (wired from `M3` in T231), a single
     finger draws with `PointerButton::Left` (`pressure: None`), while landing a
     second finger cancels any embryonic dot (`Command::Cancel`) to enter
     2-finger pinch/tap cleanly.
   - **Temporary eraser (`P2`):** `ToolType::Eraser` or `stylus_primary == true`
     emits `PointerButton::Right`, reusing `Editor`'s temporary eraser semantics
     and restoring the active tool on lift. Pressing `stylus_primary` mid-stroke
     triggers `PointerDown { button: PointerButton::Right }` takeover matching
     desktop right-drag takeover.
   - **Palm rejection (`P3`):** Reject finger pointers when `ToolType::Palm`,
     `touch_major / dpi >= palm_major_dp` (default `28.0 dp`),
     `size >= palm_size_threshold` (default `0.45`), while stylus is hovering or
     down, or within `palm_grace_ms` (default `350 ms`) after pen lift.
     `TouchPhase::Cancel` (`ACTION_CANCEL` / `FLAG_CANCELED`) or stylus arrival
     cleanly aborts any active finger pan, pinch, tap, or `finger_draws` stroke
     without leaving stray marks or firing Undo/Redo.
   - **Two-finger pinch-zoom & pan (`G1`):** Track two active fingers by
     `pointer_id`; once midpoint travel or span change exceeds tap slop, emit
     `PointerButton::Middle` midpoint moves paired with
     `InputEvent::Scroll { pos: midpoint, delta: (span / prev_span).ln() / ZOOM_STEP.ln() }`.
     `Editor` clamps zoom to `[ZOOM_MIN, ZOOM_MAX]` and `app.rs` reuses the
     cached document layer (`Redraw::Moved`). Spans below `pinch_min_span_dp`
     (`8.0 dp`) or non-finite values emit no zoom spike.
   - **Two/three-finger tap (`G2`):** A quick cohort (`<= 250 ms`, every finger
     travel `<= 12 dp`, no cancel/palm/pinch/pen activity) emits
     `Command::Undo` on 2 fingers and `Command::Redo` on 3 fingers when the
     last finger lifts, plus a `GestureNotice`.
   - **Hold-at-end shape recognition (`G4`):** During a `Tool::Pen` left stroke
     with travel `>= 12 dp`, holding within `8 dp` for `>= 350 ms` queries the
     caller's readiness check (`editor.preview().as_ref().and_then(recognize::recognize).is_some()`).
     If recognized, it commits `PointerUp` followed immediately by
     `Command::RecognizeShape` and emits `ShapeRecognizedFeedback { pos }` for a
     brief overlay pulse, absorbing subsequent moves until lift. Unrecognized
     handwriting is never severed on a pause.

4. **Overlay integration in `src/shell/app.rs`.**
   - Add `TouchOverlay` (hover cursor ring + fading 280 ms shape-recognition
     confirmation ring) and `dispatch_touch_actions` in `src/shell/app.rs`.
   - Draw the hover ring and confirmation pulse in `draw_overlay` using
     `ui_shapes::push_ring` (< 0.1 ms, overlay-only). Desktop sessions never
     populate `TouchOverlay`, so desktop rendering and input remain unchanged.

## Alternatives considered

- **Extending `RawEvent` in `crates/draw-sys/src/platform.rs` directly** —
  outside T230's owned files and would force edits across desktop backends and
  `tests/shell_fuzz.rs`. Keeping `TouchSample` in `draw-sys::android::input`
  and emitting existing `RawEvent::Tablet` for pen samples preserves all
  existing desktop code and workspace invariants.
- **Placing touch/gesture code in `src/shell/tablet.rs`** — `tablet.rs` is
  small and single-purpose (`--tablet` desktop startup detection); a dedicated
  `src/shell/touch.rs` keeps desktop and tablet input logic cleanly separated.
- **Unconditionally committing strokes on 350 ms dwell for `G4`** — would cut
  off slow handwriting whenever a writer pauses to think. Checking
  `core::recognize::recognize` against `editor.preview()` first ensures only
  recognizable geometric shapes snap while freehand writing continues smoothly.

## Consequences

- Every accepted T230 feature (`P1`–`P4`, `G1`, `G2`, `G4`) runs as pure,
  deterministic, host-tested Rust on Linux (`scripts/check.sh`) and compiles on
  Windows and `aarch64-linux-android`.
- T231 can toggle `TouchRouter::set_finger_draws` directly from its `M3` menu
  and intercept UI hit-tests before canvas touch routing.
- On-device verification on the Lenovo Tab M11 (stylus barrel button ZUI 17
  behaviour, real palm rest, and 90–120 Hz historical sample feel) remains a
  manual step recorded in `status: review`.

## Rollback plan

Write a rollback ADR reverting `ADR-T230-1` and `git revert` the T230 commits
to remove `src/shell/touch.rs`, restore `crates/draw-sys/src/android/input.rs`
to the T229 baseline stub, and remove the `TouchOverlay` / `Collector` pen-axes
additions in `src/shell/input_map.rs` and `src/shell/app.rs`.
