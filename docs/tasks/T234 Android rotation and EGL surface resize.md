---
id: T234
title: Android rotation and EGL surface resize
status: ready
wave: 105
branch: task/T234-android-rotation-and-egl-surface-resize
depends_on: [T229, T230, T231]
adrs: []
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

## Spec (draft)

- **AC-1 (Rotation & resize ADR)** — Record `ADR-T234-1` specifying the Android `NativeActivity` rotation/resize state machine, `ANativeWindow` vs. `EGLSurface` dimension reconciliation, `CachedFrame` / `GlGpu` invalidation, and `FBO 0` clear contract.
- **AC-2 (Deterministic resize & surface reconciliation state machine)** — Model `ANativeWindow` size vs. `EGLSurface` size lag, repeated rapid rotations (`L → P → L → P → L`), and `RedrawNeeded` / `ConfigChanged` / `WindowResized` / `ContentRectChanged` ordering in pure, host-testable Rust with unit tests covering all three observed failure sequences.
- **AC-3 (Clean `FBO 0` clear and `CachedFrame` rebuild on size change)** — When the physical surface size changes or `EGLSurface` is recreated, invalidate `CachedFrame` / `RetainedScene`, clear `FBO 0` to the canvas background across the full live viewport, and redraw the document and tablet overlay at the exact new logical viewport and `SizeClass`.
- **AC-4 (Android 15 safe insets across orientations)** — Recompute `SafeInsets` cleanly after every rotation so the dock and popovers never overlap the status bar or gesture bar in either portrait or landscape, and never retain stale insets from the previous orientation.
- **AC-5 (End-to-end Android runtime wiring & desktop isolation)** — Keep the Android `GlGpu` / `run_android` / `ffi.rs` multi-touch wiring clean, `scripts/check.sh` and `scripts/android.sh check` green, and Linux/Windows behaviour unchanged.
- **AC-6 (On-device verification checklist)** — Verify on Lenovo Tab M11 (TB330FU): 10+ consecutive portrait ↔ landscape rotations with strokes on the canvas and popovers/selection bar open produce zero black bands, zero seams, zero clipped/duplicated docks, and smooth reflow (`Expanded` ↔ `Medium`).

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

## Subtasks (one commit each)

- [ ] spec — `docs(T234): specify Android rotation and EGL surface resize criteria and ADR`
- [ ] tests — `test(T234): add failing tests for Android rotation and surface resize`
- [ ] models — `feat(T234): add Android rotation sync models and signatures`
- [ ] behaviour — `feat(T234): fix Android rotation, EGL surface resize, and full redraw`
- [ ] quality — `chore(T234): pass clippy, rustfmt, and Android cross-check`
- [ ] docs — `docs(T234): finalize task note and mark for review`

## Learning path

None (`feature: ""`, `tutorial: ""`): bug-fix and platform reliability task for the Android backend.

## Log

- 2026-12-21 — Created task after live testing on Lenovo Tab M11 (TB330FU, Android 15 / Mali-G52) reproduced three distinct rotation/resize rendering failures across repeated portrait ↔ landscape rotations.
