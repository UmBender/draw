---
id: ADR-T234-1
title: Android rotation and EGL surface resize
status: accepted
kind: decision
date: 2026-12-21
task: T234
builds_on: [ADR-0003, ADR-0014, ADR-T24-1, ADR-T24-2, ADR-T24-5, ADR-T26-1, ADR-T132-1, ADR-T140-1, ADR-T145-1, ADR-T189-2, ADR-T218-1, ADR-T227-1, ADR-T229-1, ADR-T230-1, ADR-T231-1]
amends: [ADR-T132-1, ADR-T229-1]
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr, android, egl, rotation, resize, rendering, ui]
---

# ADR-T234-1 Android rotation and EGL surface resize

## Context

Live device testing of the Android APK on the Lenovo Tab M11 (TB330FU, Android
15 / ZUI 17, Mali-G52 OpenGL ES 3.2, `1920×1200` px) exposed three distinct
rendering failures during repeated portrait ↔ landscape rotations:

1. **Stuck viewport (`L → P → L`):** `glViewport` remained stuck at portrait
   `1200×1920` on the `1920×1200` landscape surface, leaving a `720 px` black
   strip on the right and showing a shifted/duplicated dock.
2. **One-frame `eglQuerySurface` lag (`L → P`):** Mali's
   `eglQuerySurface(EGL_WIDTH, EGL_HEIGHT)` reflects the currently dequeued
   backbuffer and lags behind `ANativeWindow_getWidth/Height` until
   `eglSwapBuffers` dequeues the newly sized `SurfaceFlinger` buffer. Because
   `AndroidPlatform::skips_idle_swap()` returns `true`, the render loop went
   idle after drawing into the lagging `1920×1200` buffer and never redrew at
   `1200×1920`.
3. **Vertical seam at `x = 1200` after repeated rotations:** Recreating the
   `EGLSurface` via `attach_window` mid-resize caused four compounding bugs:
   - `gather_input()` in `src/shell/app.rs` read `platform.window()` and
     `platform.safe_insets()` *before* `platform.poll()`, so a resize drained
     during `poll()` updated `SharedGl::window_size()` immediately while the
     same frame still rendered with the previous orientation's `viewport`,
     `metrics`, and `insets`.
   - `attach_window()` invoked `SurfaceState::on_init_window()`, which set the
     sticky `device_lost` flag even though `EGLContext` remained alive; this
     caused `Presenter::present()` to skip `eglSwapBuffers`, stalling buffer
     dequeue while `surface_sync_retries` counted up and stopped recovering.
   - `CachedFrame::present()` only cleared `FBO 0` when `redraw == Redraw::Moved`
     (not on `Redraw::Full` or resize). On Mali's triple-buffered tile-based
     swapchain, drawing a portrait `glViewport(0, 0, 1200, 1920)` onto a
     `1920×1200` surface clipped the top `720 px` (including the dock, since
     OpenGL `y = 0` is at the bottom), overwrote `x = 0..1200` with the dark
     canvas, and left `x = 1200..1920` displaying the stale previous landscape
     dock along a sharp seam at `x = 1200`.
   - `LifecycleState` retained the previous orientation's `ContentRect` across
     `WindowResized` / `ConfigChanged`, so recomputing `SafeInsets` against the
     new rotated `(width_px, height_px)` produced bogus `720 px` right insets
     (in landscape) or `768 px` bottom insets (in portrait) until a fresh
     `onContentRectChanged` arrived.

In addition, wiring `libdraw.so` end-to-end on Android requires exporting the
single `#[cfg(target_os = "android")]` Rust entry point `__draw_android_main`
from `src/lib.rs` (using `#[unsafe(no_mangle)]` under Rust 2024 edition), while
keeping `#![forbid(unsafe_code)]` on every non-Android build.

## Decision

1. **Pure, host-testable `ANativeWindow` vs. `EGLSurface` reconciliation state machine (`SurfaceResizeState`).**
   - Add `SurfaceSyncAction` (`Steady`, `Present { size, size_changed, schedule_redraw }`, `RecreateSurface { target_size }`)
     and `SurfaceResizeState` to `crates/draw-sys/src/android/egl.rs` with
     `MAX_SURFACE_LAG_FRAMES = 2` and `MAX_SURFACE_RECREATE_ATTEMPTS = 1`.
   - Never issue a `glViewport` whose physical dimensions disagree with the
     currently dequeued `EGLSurface` backbuffer. When both `ANativeWindow`
     (`win_size`) and `eglQuerySurface` (`egl_size`) are non-zero:
     - If `win_size == egl_size`, reset lag counters and present at `win_size`,
       marking `size_changed = true` whenever the settled size changed or a
       redraw was explicitly requested.
     - If `win_size != egl_size` and `lag_frames < MAX_SURFACE_LAG_FRAMES`,
       present safely at `egl_size` (the actual physical backbuffer size) with
       `schedule_redraw = true` so `eglSwapBuffers` runs and wakes the loop
       immediately to dequeue the freshly sized `SurfaceFlinger` buffer.
     - If `win_size != egl_size` persists past `MAX_SURFACE_LAG_FRAMES` and
       `recreate_attempts < MAX_SURFACE_RECREATE_ATTEMPTS`, emit
       `SurfaceSyncAction::RecreateSurface { target_size: win_size }`.
     - Reset `lag_frames` and `recreate_attempts` whenever `win_size` changes
       to a new target size, so arbitrarily many consecutive rotations
       (`L → P → L → P → ...`) never exhaust retries.
   - Zero dimensions `(0, _)` or `(_, 0)` are ignored as transitional states.

2. **Non-destructive `EGLSurface` recreation on stuck resize vs. `device_lost` on window replacement.**
   - Add `AndroidEglContext::recreate_window_surface` (and `SharedGl::recreate_window_surface`)
     for in-place resize recovery: unbind, destroy only `self.surface`, call
     `ANativeWindow_setBuffersGeometry(window, 0, 0, self.native_visual_id)`,
     create a new `EGLSurface`, call `eglMakeCurrent`, keep `self.context`
     alive **without** setting `device_lost`, and immediately return the live
     `query_surface_size()`.
   - Keep `attach_window` (invoked on `onNativeWindowCreated` after
     `onNativeWindowDestroyed`) marking `device_lost` per [[ADR-T229-1 Android Platform backend and lifecycle]]
     and [[ADR-T189-2 Device loss in the Gpu trait]].
   - Add non-destructive `is_surface_lost()` on `AndroidEglContext` / `SharedGl`
     so `AndroidGpu::present_surface()` maps swap errors to `GpuError::DeviceLost`
     without clearing the sticky flag before `Presenter::recover()` observes it,
     and update `Presenter::present()` to record `DeviceLost` from `gpu.present()`.

3. **Lifecycle, `RedrawNeeded`, and orientation-safe `SafeInsets` (`lifecycle.rs`).**
   - Add `AppCmd::RedrawNeeded` and `LifecycleEffects::{redraw_needed, insets_changed}`.
   - Whenever `width_px` or `height_px` changes in `InitWindow`, `WindowResized`,
     or `ConfigChanged`, clear `self.content_rect = None` and reset
     `self.insets = SafeInsets::default()` so stale insets from the previous
     orientation are never recomputed against the new dimensions.
   - Ignore `(0, 0)` dimensions on `ConfigChanged` (preserving the last valid
     window size while still updating `dpi_scale`).
   - Ignore out-of-order transposed `ContentRectChanged` rectangles whose edges
     overflow one axis of the current window while falling short on the
     orthogonal axis.
   - Provide `ANDROID_MIN_TOP_INSET_DP = 28.0`, `ANDROID_MIN_BOTTOM_INSET_DP = 16.0`,
     and `SafeInsets::with_android_edge_to_edge_floor()` as pure host-testable
     logic used by `AndroidPlatform::safe_insets()` on Android 15 edge-to-edge
     displays.

4. **Atomic poll-before-window, unconditional `FBO 0` clear, and `CachedFrame` rebuild.**
   - Add default `Platform::take_redraw_needed(&mut self) -> bool` and
     `Platform::take_debug_log(&mut self) -> Option<String>` to
     `crates/draw-sys/src/platform.rs` (no-op defaults on desktop).
   - In `src/shell/app.rs::gather_input`, call `platform.poll(&mut state.raw)`
     *before* reading `platform.window()` and `platform.safe_insets()`, so
     `metrics`, `viewport`, `dpi`, `insets`, `editor.viewport()`, `ctx.window()`,
     `CachedFrame` `LayerKey::size`, and `GlGpu` `window_size` are guaranteed
     identical within the same rendered frame.
   - In `CachedFrame::present()`, always call `ctx.clear_window(hex_color(theme::CANVAS))`
     before `blit_layer` on every frame drawn to `FBO 0` (matching
     `present_retained`), eliminating stale triple-buffered swapchain pixels and
     avoiding external DRAM tile loads on Mali TBDR hardware.
   - Honor `platform.take_redraw_needed()` by forcing `frame.rerender = true`
     and `dirty = true`, and drop stale `CachedFrame::document` targets on size
     change in both layer and retained paths.
   - Implement `Gpu::resize_window` on `SizedGpu<C>` (`src/shell/gpu_native.rs`)
     to synchronize `GlGpu::set_window_size(self.shared.window_size())` before
     presentation as well as inside `submit()`.
   - Record rotation/resize diagnostics (`win`, `egl`, `dpi`, `insets`, `SizeClass`,
     `action`) through `Platform::take_debug_log` into `diag::log(Level::Debug, ...)`.

5. **Scoped `unsafe` amendment for the Android entry symbol in `src/lib.rs`.**
   - Amend [[ADR-T132-1 Workspace of five crates with unsafe levels]] and
     [[ADR-T229-1 Android Platform backend and lifecycle]]: `src/lib.rs` keeps
     `#![cfg_attr(not(target_os = "android"), forbid(unsafe_code))]` and sets
     `#![cfg_attr(target_os = "android", deny(unsafe_code))]`, permitting
     `#[allow(unsafe_code)]` solely on the single `#[cfg(target_os = "android")]`
     `#[unsafe(no_mangle)] pub extern "Rust" fn __draw_android_main` entry point
     bridged from `draw-sys`. `tests/unsafe_levels.rs` verifies this narrow rule.

## Alternatives considered

- **Always prefer `ANativeWindow_getWidth/Height` over `eglQuerySurface`** —
  fails on Mali-G52 whenever the dequeued backbuffer lags by one swap, causing
  `glViewport` to clip or leave a seam at `x = 1200`.
- **Always call `attach_window` (with `device_lost`) on every resize** —
  destroys and rebuilds all GPU resources unnecessarily, triggers `Presenter`
  to skip `eglSwapBuffers` on the recreated surface, and introduces multi-frame
  flashes and stalls during rapid rotations.
- **Clear `FBO 0` only on `Redraw::Full`** — leaves stale orientation pixels in
  the other two buffers of Mali's triple-buffered swapchain on subsequent
  `Redraw::Overlay` or `Redraw::Append` frames.
- **Keep `platform.window()` before `platform.poll()` and schedule a second frame** —
  renders a guaranteed corrupted intermediate frame with mismatched `viewport`
  and `glViewport` on every single rotation.

## Consequences

- Every Android frame renders with matching `glViewport`, `WindowMetrics`,
  `CachedFrame` target size, `SafeInsets`, and `SizeClass`.
- `FBO 0` is cleared cleanly before blitting on all platforms, which is both
  artifact-free and optimal on tile-based mobile GPUs, with negligible cost on
  desktop.
- All three observed Mali-G52 failure sequences and Android 15 inset
  invalidation are pinned by pure host unit tests under `scripts/check.sh`.
- Physical-device verification (10+ consecutive rotations on Lenovo Tab M11)
  remains a manual sign-off step recorded in `status: review`.

## Rollback plan

Record a rollback ADR reverting `ADR-T234-1` and `git revert` the T234 commits
to restore the prior `AndroidPlatform::sync_live_window_size`, `LifecycleState`
inset handling, `gather_input` order, and `CachedFrame::present` clear check.
Desktop Linux and Windows behaviour is unaffected.
