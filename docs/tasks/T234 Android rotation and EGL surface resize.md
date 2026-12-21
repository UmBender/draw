---
id: T234
title: Android rotation and EGL surface resize
status: review
wave: 105
branch: task/T234-android-rotation-and-egl-surface-resize
depends_on: [T229, T230, T231]
adrs: [ADR-T234-1]
feature: ""
tutorial: ""
tags: [task, android, egl, rotation, ui]
---

# T234 Android rotation and EGL surface resize

## Goal

Rotating the Android tablet repeatedly between portrait and landscape (and split-screen resizes) always renders a clean, full-bleed canvas and properly reflowed floating touch UI (`Expanded` ↔ `Medium` ↔ `Compact`) on the very first settled frame — with no black bands, no stale viewport clipping, no duplicated or split docks, and no status-bar overlap.

## Observed failure on device (2026-12-21, Lenovo Tab M11 / TB330FU)

Tested on physical hardware (Android 15 / ZUI 17, Mali-G52 OpenGL ES 3.2, `1920×1200` px):

1. **Landscape → portrait → landscape (initial build):** `glViewport` stayed stuck at portrait `1200×1920` on the `1920×1200` surface, leaving a `720 px` black strip on the right and showing a duplicated/shifted Medium dock.
2. **Landscape → portrait (preferring `eglQuerySurface`):** Mali's `eglQuerySurface(EGL_WIDTH, EGL_HEIGHT)` lagged behind `ANativeWindow` until after `eglSwapBuffers`, keeping `1920×1200` on the `1200×1920` portrait surface (`720 px` black strip at bottom, dock clipped off-screen).
3. **Repeated rotations (recreating `EGLSurface` via `attach_window`):** after rotating several times, the screen tore along a vertical black seam at `x = 1200` — the left `1200 px` showed a solid dark-grey rectangle covering the left half of the dock, while the right `720 px` showed the remaining dock buttons (`Und Red < 1/6 > 100% ... Hide`).

## Root-cause areas to investigate & settle

- `NativeActivity` callback ordering on rotation (`onConfigurationChanged`, `onNativeWindowResized`, `onContentRectChanged`, `onNativeWindowRedrawNeeded`, and `onNativeWindowDestroyed`/`Created`) vs. `SurfaceFlinger` buffer reallocation on Mali-G52.
- Synchronizing `ANativeWindow_getWidth/Height`, `eglQuerySurface(EGL_WIDTH, EGL_HEIGHT)`, `ANativeWindow_setBuffersGeometry`, `SharedGl::window_size()`, `GlGpu` viewport / clear, `CachedFrame` invalidation (`key.size` / `document` target), and `Presenter::recover` after surface recreation.
- Ensuring `FBO 0` is cleared cleanly to the theme background before blitting the cached document layer whenever the surface size or orientation changes, so stale swapchain / triple-buffered contents never bleed through.
- Recomputing `SafeInsets` cleanly on every orientation change (including Android 15 edge-to-edge status bar / navigation bar clearance without hard-coding stale portrait coordinates).
- Recording diagnostic logging for rotation events (`window_size`, `egl_size`, `dpi`, `insets`, `SizeClass`) under `--log debug` / `logcat` so any future driver quirk is immediately observable.

## Spec

- **AC-1 (Rotation & resize ADR)** — Record [[ADR-T234-1 Android rotation and EGL surface resize]] specifying the Android `NativeActivity` rotation/resize state machine (`SurfaceResizeState` / `SurfaceSyncAction`), `ANativeWindow` vs. `EGLSurface` dimension reconciliation, `CachedFrame` / `GlGpu` invalidation, unconditional `FBO 0` clear contract, orientation-safe `SafeInsets`, and the scoped `src/lib.rs` Android entry symbol amendment.
  - Tests: `crates/draw-sys/src/android/mod.rs::tests::adr_t234_1_exists_and_records_rotation_and_resize_contract`.
- **AC-2 (Deterministic resize & surface reconciliation state machine)** — Model `ANativeWindow` size vs. `EGLSurface` size lag, repeated rapid rotations (`L → P → L → P → L`), bounded non-destructive `EGLSurface` recreation, and `RedrawNeeded` / `ConfigChanged` / `WindowResized` / `ContentRectChanged` ordering in pure, host-testable Rust with regression and unit tests covering all three observed Mali-G52 failure sequences.
  - Tests:
    - `crates/draw-sys/src/android/egl.rs::tests::regression_t234_stuck_portrait_viewport_after_landscape_portrait_landscape`
    - `crates/draw-sys/src/android/egl.rs::tests::regression_t234_egl_query_lag_schedules_followup_and_settles_on_swap`
    - `crates/draw-sys/src/android/egl.rs::tests::regression_t234_repeated_rotations_recreate_surface_bounded_without_seam`
    - `crates/draw-sys/src/android/egl.rs::tests::surface_resize_ignores_zero_dimensions_and_honors_redraw_needed`
    - `crates/draw-sys/src/android/lifecycle.rs::tests::lifecycle_config_changed_with_zero_size_preserves_window_dimensions`
    - `crates/draw-sys/src/android/lifecycle.rs::tests::lifecycle_redraw_needed_sets_redraw_flag_without_touching_surface`
    - `crates/draw-sys/src/android/lifecycle.rs::tests::lifecycle_rapid_rotations_and_out_of_order_events_settle_cleanly`
    - `crates/draw-sys/src/android/mod.rs::tests::android_platform_reconcile_surface_updates_metrics_redraw_and_debug_log`
- **AC-3 (Clean `FBO 0` clear and `CachedFrame` rebuild on size change)** — Poll platform events before reading `window()` / `safe_insets()` in `gather_input`, clear `FBO 0` to `theme::CANVAS` before blitting in `CachedFrame::present` across the full live viewport, rebuild `CachedFrame::document` (and invalidate stale targets in retained mode) on size change or `take_redraw_needed()`, preserve `DeviceLost` from `gpu.present()` for `Presenter::recover()`, and redraw the document and tablet overlay at the exact new logical viewport and `SizeClass`.
  - Tests:
    - `src/shell/app.rs::tests::cached_frame_rotation_clears_window_and_rebuilds_document_layer`
    - `src/shell/app.rs::tests::gather_input_applies_poll_resize_and_insets_in_same_frame`
    - `src/shell/app.rs::tests::presenter_present_records_device_lost_from_swap_failure`
- **AC-4 (Android 15 safe insets across orientations)** — Clear stale `ContentRect` whenever window dimensions change, ignore out-of-order transposed `ContentRectChanged` callbacks from the previous orientation, apply the Android 15 edge-to-edge minimum floor (`top >= 28 dp`, `bottom >= 16 dp`) via a host-testable helper, and verify the tablet dock, open popovers, and selection bar reflow cleanly (`Expanded` ↔ `Medium`) strictly inside `safe_rect` across repeated rotations.
  - Tests:
    - `crates/draw-sys/src/android/lifecycle.rs::tests::lifecycle_rotation_clears_stale_content_rect_from_previous_orientation`
    - `crates/draw-sys/src/android/lifecycle.rs::tests::lifecycle_stale_transposed_content_rect_is_ignored`
    - `crates/draw-sys/src/android/lifecycle.rs::tests::safe_insets_android_edge_to_edge_floor_enforces_status_and_nav_clearance`
    - `src/shell/tablet_ui.rs::tests::tablet_ui_reflows_expanded_and_medium_within_android_safe_insets_across_rotations`
- **AC-5 (End-to-end Android runtime wiring & desktop isolation)** — Keep the Android `GlGpu` / `run_android` / `ffi.rs` multi-touch wiring clean, synchronize `SizedGpu::resize_window`, preserve non-destructive `is_surface_lost()` on `AndroidEglContext` / `SharedGl`, emit rotation diagnostics via `Platform::take_debug_log`, keep `scripts/check.sh` (including `tests/unsafe_levels.rs` and `crates/draw-sys/tests/unsafe_refs.rs`) and `scripts/android.sh check` green, and leave Linux/Windows behaviour unchanged.
  - Tests:
    - `crates/draw-sys/src/android/mod.rs::tests::android_platform_pure_harness_implements_platform_trait`
    - `src/shell/gpu_native.rs::tests::sized_gpu_resize_window_syncs_shared_size`
    - Gates: `scripts/check.sh` and `scripts/android.sh check`
- **AC-6 (On-device verification checklist)** — Verify on Lenovo Tab M11 (TB330FU): 10+ consecutive portrait ↔ landscape rotations with strokes on the canvas and popovers/selection bar open produce zero black bands, zero seams, zero clipped/duplicated docks, smooth reflow (`Expanded` ↔ `Medium`), and clear `--log debug` / `logcat` rotation diagnostics (manual physical-device check recorded in `status: review`).

## Planned API & types

- `crates/draw-sys/src/android/egl.rs`:
  - `pub const MAX_SURFACE_LAG_FRAMES: u8 = 2;`
  - `pub const MAX_SURFACE_RECREATE_ATTEMPTS: u8 = 1;`
  - `pub enum SurfaceSyncAction { Steady, Present { size: (u32, u32), size_changed: bool, schedule_redraw: bool }, RecreateSurface { target_size: (u32, u32) } }`
  - `pub struct SurfaceResizeState` with `new()`, `settled_size(&self) -> Option<(u32, u32)>`, `mark_redraw_needed(&mut self)`, `on_surface_detached(&mut self)`, `on_surface_recreated(&mut self, queried_size: Option<(u32, u32)>)`, `reconcile(&mut self, window_size: Option<(u32, u32)>, egl_size: Option<(u32, u32)>) -> SurfaceSyncAction`
  - `#[cfg(target_os = "android")]` on `AndroidEglContext` & `SharedGl`: `recreate_window_surface(&mut self / &self, window: *mut ANativeWindow, android: &AndroidLib) -> Result<Option<(u32, u32)>, ContextError>` and `is_surface_lost(&self) -> bool`
- `crates/draw-sys/src/android/lifecycle.rs`:
  - `pub const ANDROID_MIN_TOP_INSET_DP: f32 = 28.0;`
  - `pub const ANDROID_MIN_BOTTOM_INSET_DP: f32 = 16.0;`
  - `SafeInsets::with_android_edge_to_edge_floor(self) -> Self`
  - `AppCmd::RedrawNeeded`
  - `LifecycleEffects`: add `pub redraw_needed: bool`, `pub insets_changed: bool`
  - `LifecycleState::physical_size(&self) -> (u32, u32)`
- `crates/draw-sys/src/platform.rs`:
  - Default trait methods on `Platform`: `fn take_redraw_needed(&mut self) -> bool { false }` and `fn take_debug_log(&mut self) -> Option<String> { None }`
- `crates/draw-sys/src/android/mod.rs`:
  - `AndroidPlatform::reconcile_surface(&mut self, window_size: Option<(u32, u32)>, egl_size: Option<(u32, u32)>) -> SurfaceSyncAction`
  - `AndroidPlatform::set_edge_to_edge_insets(&mut self, enabled: bool)`
  - `Platform::take_redraw_needed` and `Platform::take_debug_log` on `AndroidPlatform`
- `src/shell/gpu_native.rs`:
  - `SizedGpu<C>::resize_window(&mut self, size: (u32, u32)) -> Result<(), GpuError>`
- `src/shell/app.rs`:
  - `gather_input` polls `platform.poll` before querying `platform.window()` / `platform.safe_insets()`, drains `platform.take_debug_log()`, and propagates `platform.take_redraw_needed()`
  - `CachedFrame::present` calls `ctx.clear_window(hex_color(theme::CANVAS))` before `blit_layer` on every drawn frame; `Presenter::present` records `DeviceLost` from `gpu.present()`

## Out of scope

- Split-screen multi-window drag-handle animations beyond standard `WindowResized` / `Compact` reflow.
- New drawing tools or gesture changes.

## Files owned

- `crates/draw-sys/src/android/egl.rs`
- `crates/draw-sys/src/android/lifecycle.rs`
- `crates/draw-sys/src/android/mod.rs`
- `crates/draw-sys/src/android/ffi.rs`
- `crates/draw-sys/src/platform.rs`
- `crates/draw-gfx/src/gpu.rs`
- `src/lib.rs`
- `src/shell/gpu_native.rs`
- `src/shell/app.rs`
- `src/shell/tablet_ui.rs`
- `docs/decisions/ADR-T234-1*.md`
- `docs/tasks/T234 Android rotation and EGL surface resize.md`

*(Note: pre-existing WIP commit `1add545` on this branch already added the one-line Android `cfg` widening in `src/shell/mod.rs` and the Android `src/lib.rs` entry-point allowance in `tests/unsafe_levels.rs` as recorded in `.batch/plan.md`; no further edits to those two files are needed.)*

## Subtasks (one commit each)

- [x] spec — `docs(T234): specify Android rotation and EGL surface resize criteria and ADR`
- [x] tests — `test(T234): add failing tests for Android rotation and surface resize`
- [x] models — `feat(T234): add Android rotation sync models and signatures`
- [x] behaviour — `feat(T234): fix Android rotation, EGL surface resize, and full redraw`
- [x] quality — `chore(T234): pass clippy, rustfmt, and Android cross-check`
- [x] docs — `docs(T234): finalize task note and mark for review`

## Learning path

None (`feature: ""`, `tutorial: ""`): bug-fix and platform reliability task for the Android backend.

## Log

- 2026-12-21 — Created task after live testing on Lenovo Tab M11 (TB330FU, Android 15 / Mali-G52) reproduced three distinct rotation/resize rendering failures across repeated portrait ↔ landscape rotations.
- 2026-12-21 — Spec step: inspected existing WIP commit `1add545` on `task/T234-android-rotation-and-egl-surface-resize` and diagnosed all root causes (poll-after-window 1-frame metric/viewport desync in `gather_input`, `attach_window` marking `device_lost` and skipping `eglSwapBuffers` mid-resize, missing `FBO 0` clear in `CachedFrame::present` on Mali triple-buffered swapchains, stale `ContentRect` retained across orientation changes in `LifecycleState`, and `present_surface` consuming `take_surface_lost` before `Presenter::recover`). Recorded [[ADR-T234-1 Android rotation and EGL surface resize]] and refined AC-1..AC-6 with concrete regression/unit test names and planned API.
- 2026-12-21 — UNATTENDED CHOICE: Reconcile Mali `eglQuerySurface` lag via swap-to-dequeue first (rendering at the actual dequeued `egl_size` with `schedule_redraw = true` for up to `MAX_SURFACE_LAG_FRAMES = 2` frames) and only then perform a bounded, non-destructive `recreate_window_surface` (preserving `EGLContext` without raising `device_lost`, capped at `MAX_SURFACE_RECREATE_ATTEMPTS = 1` per distinct target size); clear `FBO 0` unconditionally before `blit_layer` in `CachedFrame::present` (matching `present_retained` and optimal for tile-based GPUs).
- 2026-12-21 — Tests step (`9d4c4fb`): added failing unit and regression tests covering AC-1..AC-5 across `android/{egl,lifecycle,mod}.rs`, `shell/{app,gpu_native,tablet_ui}.rs`.
- 2026-12-21 — Models step (`d1936d0`): added `SurfaceSyncAction`, `SurfaceResizeState`, `AppCmd::RedrawNeeded`, `LifecycleEffects` redraw/insets fields, Android 15 edge-to-edge inset floor helpers, `Platform::{take_redraw_needed,take_debug_log}`, and `SizedGpu::resize_window` signatures.
- 2026-12-21 — Behaviour step (`c584fab`): implemented `SurfaceResizeState` reconciliation and non-destructive `AndroidEglContext::recreate_window_surface` / `is_surface_lost`, `LifecycleState` stale `ContentRect` invalidation and transposed rect filtering, poll-before-window ordering in `gather_input`, unconditional `FBO 0` clear in `CachedFrame::present`, stale target invalidation, `Presenter::present` `DeviceLost` preservation, and `--log debug` rotation diagnostics.
- 2026-12-21 — Quality step (`34c9b08`): ran `rustfmt` and satisfied `clippy -D warnings` (replaced `edge_to_edge_insets` bool with `InsetPolicy` enum, extracted lifecycle helpers and test mocks), verified `scripts/check.sh` and `scripts/android.sh check` green.
- 2026-12-21 — Docs step: verified AC-1..AC-5 tests, `ADR-T234-1` (`status: accepted`), files owned (including pre-existing WIP `1add545` entries in `src/shell/mod.rs` and `tests/unsafe_levels.rs`), and clean per-step commit history; no feature or tutorial note applies (`feature: ""`, `tutorial: ""`, platform bug-fix task). Re-verified `scripts/check.sh` and `scripts/android.sh check` green and set `status: review`. Manual checks for owner (AC-6): review the `UNATTENDED CHOICE:` entry above, and run `scripts/android.sh build` + `scripts/android.sh install` on Lenovo Tab M11 (TB330FU, Android 15 / Mali-G52) to verify 10+ consecutive portrait ↔ landscape rotations with strokes on the canvas and popovers/selection bar open (zero black bands, zero `x = 1200` seam, zero clipped/duplicated docks, smooth `Expanded` ↔ `Medium` reflow inside safe insets, and clean `--log debug` / `logcat` rotation diagnostics).
