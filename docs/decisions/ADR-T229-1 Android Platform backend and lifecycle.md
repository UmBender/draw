---
id: ADR-T229-1
title: Android Platform backend and lifecycle
status: accepted
kind: decision
date: 2026-12-20
task: T229
builds_on: [ADR-0003, ADR-0014, ADR-T108-1, ADR-T132-1, ADR-T140-1, ADR-T142-1, ADR-T145-1, ADR-T162-1, ADR-T187-4, ADR-T189-2, ADR-T227-1]
amends: []
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr, android, platform, egl, lifecycle, storage]
---

# ADR-T229-1 Android Platform backend and lifecycle

## Context

[[T227 Android build and CI]] established the `aarch64-linux-android` library
build (`libdraw.so`), the Gradle `NativeActivity` packaging skeleton in
`packaging/android/`, and the `android` CI job ([[ADR-T227-1 Android build toolchain and APK packaging]]).
To run draw on Android tablets (starting with the Lenovo Tab M11, Android 15 /
Mali-G52 OpenGL ES 3.2), `crates/draw-sys` needs an Android implementation of
`Platform` ([[ADR-T140-1 The Gpu and Platform traits]]) and an EGL window surface
adapter for `ANativeWindow` that survives Android's activity lifecycle while
keeping desktop Linux and Windows builds completely unchanged
([[ADR-0014 Minimal dependencies and no unsafe]]).

Four architectural constraints shape the design:

1. **Zero new third-party dependencies in `draw-sys`.** `tests/deps.rs` enforces
   that `draw-sys` has no runtime dependencies outside the pinned `windows`
   crate on `cfg(windows)` and no `build-dependencies`. Adding `android-activity`,
   `ndk`, `ndk-sys`, or a `cc` build script for C `android_native_app_glue`
   would violate [[ADR-0014 Minimal dependencies and no unsafe]] and break
   workspace guards.
2. **Strict `unsafe` isolation and verification.** Under
   [[ADR-T132-1 Workspace of five crates with unsafe levels]] and
   [[Unsafe primitives]], `src/` forbids `unsafe` (`#![forbid(unsafe_code)]`),
   `crates/draw-sys/src/` allows `unsafe` only in wrapped primitives, and every
   `unsafe` block/item in `crates/*/src/` must carry `# Safety` / `// SAFETY:`
   and a `// TEST: <fn_name>` marker verified by
   `crates/draw-sys/tests/unsafe_refs.rs`.
3. **Host testability without hardware or NDK.** All lifecycle transitions,
   surface-loss state tracking, safe-area inset math, storage path resolution,
   SAF request queuing, keymap decoding, and baseline mouse decoding must run as
   pure unit tests on Linux via `scripts/check.sh` and type-check under
   `clippy-windows`.
4. **Reuse of OpenGL ES 3.0 and device-loss recovery.** The existing OpenGL ES
   3.0 renderer in `crates/draw-gfx/src/gpu/gl.rs` (`GlGpu<C: GlContext>`)
   ([[ADR-T145-1 GL context, function table and Gpu over OpenGL ES 3.0]]) and the
   shell's GPU device-loss recovery (`Gpu::take_device_lost`,
   [[ADR-T189-2 Device loss in the Gpu trait]]) already model everything Android
   needs across `APP_CMD_TERM_WINDOW` / `APP_CMD_INIT_WINDOW`.

## Decision

1. **Activity & NDK glue: `android.app.NativeActivity` with self-contained Rust glue.**
   - Keep `android.app.NativeActivity` configured by [[ADR-T227-1 Android build toolchain and APK packaging]]
     with zero Java/Kotlin/AndroidX dependencies.
   - Implement the NDK ABI bindings (`ANativeActivity`, `ANativeActivityCallbacks`,
     `ANativeWindow`, `AInputQueue`, `AInputEvent`, `ALooper`, `AConfiguration`)
     directly in `crates/draw-sys/src/android/ffi.rs` behind
     `#[cfg(target_os = "android")]`, loading `libandroid.so` and `libEGL.so` at
     run time through `draw_sys::loader::Library` (`dlopen`/`dlsym`), matching
     the Linux `wayland/`, `x11/`, and `egl.rs` backends ([[ADR-T142-1 dlopen through libc symbols and TEST markers]]).
   - Export `ANativeActivity_onCreate` (only on `target_os = "android"`) from
     `crates/draw-sys/src/android/mod.rs`. Following `android_native_app_glue`'s
     concurrency model and [[ADR-T187-4 A window thread on Windows]], the Java
     UI thread delivers lifecycle callbacks into a synchronized command channel
     waking an `ALooper` on a dedicated Rust app thread, and blocks on a
     `Condvar` handshake for synchronous callbacks (`onNativeWindowDestroyed`,
     `onInputQueueDestroyed`, `onDestroy`) until the app thread detaches the
     native handle.

2. **Module split and `unsafe` boundary under [[Unsafe primitives]].**
   - Place the Android backend in `crates/draw-sys/src/android/`:
     - `lifecycle.rs` — pure, safe `LifecycleState`, `AppCmd`, `LifecycleEffects`,
       `SurfaceAction`, `ContentRect`, and `SafeInsets` (compiled on every OS).
     - `egl.rs` — pure, safe `SurfaceState` / `SurfaceLossReason` / `EglConfigPlan`
       (compiled on every OS) plus `#[cfg(target_os = "android")] AndroidEglContext`
       implementing `draw_sys::egl::GlContext`.
     - `storage.rs` — pure, safe `AndroidPaths`, `SafAction`, `SafMimeType`,
       `SafDocumentUri`, `SafRequest`, `SafResult`, and `SafQueue` (compiled on
       every OS).
     - `keymap.rs` — pure, safe Android `AKeyEvent` (`AKEYCODE_*`, `AMETA_*`) to
       `RawKey`, `RawMods`, and `RawEvent` translation (compiled on every OS).
     - `input.rs` — pure, safe baseline mouse `AMotionEvent` decoder (`PointerMove`,
       `Button`, `Wheel`) plus `ToolType` / `MotionAction` stub entry points
       for [[T230 Touch and pen input on Android]] (compiled on every OS).
     - `ffi.rs` — `#[cfg(target_os = "android")]` NDK C ABI structs, constants,
       and safe wrappers over `libandroid.so`.
     - `mod.rs` — `AndroidPlatform` (implementing `draw_sys::platform::Platform`),
       pure host-testable command/event loop driver, and the
       `#[cfg(target_os = "android")]` `ANativeActivity_onCreate` thread bridge.
   - Only `ffi.rs`, the `#[cfg(target_os = "android")]` section of `egl.rs`, and
     the `#[cfg(target_os = "android")]` entry bridge in `mod.rs` allow `unsafe`.
     Pure modules (`lifecycle.rs`, `storage.rs`, `keymap.rs`, `input.rs`) remain
     100% safe Rust under `#![deny(unsafe_code)]`.
   - Every `unsafe` block, `unsafe fn`, `unsafe impl`, and `unsafe extern`
     carries `// SAFETY:` and `// TEST: <fn_name>` markers checked by
     `crates/draw-sys/tests/unsafe_refs.rs`, and `src/shell/backend.rs` stays
     under `#![forbid(unsafe_code)]`.

3. **EGL / OpenGL ES 3.0 reuse and surface-loss mapping to `Gpu` device loss.**
   - Widen `loader` and `egl` in `crates/draw-sys/src/lib.rs` to
     `#[cfg(any(target_os = "linux", target_os = "android"))]` so Android reuses
     `draw_sys::loader::Library` (64-bit bionic uses `RTLD_NOW = 2`) and
     `draw_sys::egl::{GlContext, ContextError}` without duplicating them.
   - `AndroidEglContext` loads `"libEGL.so"`, opens `EGL_DEFAULT_DISPLAY`,
     selects an RGBA8 OpenGL ES 3.0 window config (`EGL_OPENGL_ES3_BIT`,
     `EGL_WINDOW_BIT`, preferring 4× MSAA opaque, then non-MSAA opaque, then
     RGBA8), calls `ANativeWindow_setBuffersGeometry(window, 0, 0, native_visual_id)`,
     creates/destroys the `EGLSurface` on `APP_CMD_INIT_WINDOW` /
     `APP_CMD_TERM_WINDOW`, and implements `draw_sys::egl::GlContext` so
     `crates/draw-gfx/src/gpu/gl.rs` (`GlGpu<C: GlContext>`) is reused unchanged.
   - Surface destruction followed by recreation (generation increment) or an EGL
     error of `EGL_CONTEXT_LOST` (`0x300E`) / `EGL_BAD_SURFACE` (`0x300D`) sets
     a sticky `device_lost` flag exposed via `SurfaceState::take_device_lost`
     and `AndroidEglContext::take_surface_lost`. This maps directly to
     `Gpu::take_device_lost` ([[ADR-T189-2 Device loss in the Gpu trait]]), so
     the shell rebuilds glyph pages, document layer, minimap, and retained
     buffers cleanly on resume.
   - While no window surface is attached or the activity is paused/stopped,
     `AndroidPlatform::paused()` returns `true` and rendering halts.
   - Note on workspace crate boundaries: enabling `pub mod gl` in
     `crates/draw-gfx/src/gpu.rs` and `SizedGpu<AndroidEglContext>` in
     `src/shell/gpu_native.rs` is a minimal `cfg` widening outside T229's owned
     files and is applied when wiring the full Android render loop.

4. **Lifecycle, autosave on pause, low-memory, resize, and safe-area insets.**
   - `AppCmd::Pause`, `AppCmd::Stop`, `AppCmd::SaveState`, and `AppCmd::Destroy`
     raise `LifecycleEffects::flush_autosave = true` so the shell flushes the
     active document/autosave before Android suspends or terminates the process.
     `AppCmd::Destroy` transitions `CloseState` to `CloseState::SessionEnding`.
   - `AppCmd::LowMemory` raises `LifecycleEffects::trim_caches = true` without
     disturbing the active document or surface.
   - `AppCmd::InitWindow`, `AppCmd::WindowResized`, and `AppCmd::ConfigChanged`
     compute `dpi_scale = density_dpi / 160.0` (falling back to `1.0` for zero
     or non-finite inputs) and emit `RawEvent::Resize(WindowMetrics)` (which
     `input_map` translates to `InputEvent::Resize`) whenever pixel size or
     density scale changes.
   - `SafeInsets` computes logical-dp top/bottom/left/right insets from the
     window size and `ContentRect` (system bars, cutouts, and gesture zones),
     clamped to non-negative finite bounds, ready for [[T231 Touch interface]].

5. **Storage & Storage Access Framework (SAF) contract.**
   - Default app storage prefers `ANativeActivity::externalDataPath` and falls
     back to `ANativeActivity::internalDataPath`, deriving `documents/`,
     `autosave/`, and `cache/` subdirectories without requesting legacy
     `WRITE_EXTERNAL_STORAGE`.
   - External user-chosen files use a pure, non-blocking SAF contract in
     `storage.rs`: the shell enqueues `SafRequest` (`OpenDocument` or
     `CreateDocument { suggested_name, mime_type }`) into `SafQueue`, and the
     activity layer fulfills it with `SafResult::Selected(SafDocumentUri)`
     (validated `content://` URI), `SafResult::Cancelled`, or
     `SafResult::Error(String)`.
   - `.draw` bytes read or written through private storage or SAF remain
     byte-for-byte identical to desktop files
     ([[ADR-T108-1 The draw file format and its promise]]).
   - If future interactive SAF pickers need `Activity.onActivityResult`, a small
     zero-dependency Java subclass of `NativeActivity` can bridge into this
     exact `SafQueue` contract without adding AndroidX or Kotlin dependencies.

6. **Shell wiring in `src/shell/backend.rs`.**
   - Gate `Backend::Android` and Android platform wiring functions in
     `src/shell/backend.rs` behind `#[cfg(target_os = "android")]` so Linux and
     Windows exhaustive `match backend` arms in `src/main.rs` remain untouched.
   - Expose `ANDROID_WHEEL_UNITS_PER_NOTCH = 1.0` and `ignored_on_android`
     unconditionally so host tests verify Android backend metadata on Linux.

## Alternatives considered

- **Using `android-activity` / `ndk` / `ndk-sys` crates** — violates
  [[ADR-0014 Minimal dependencies and no unsafe]] and fails `tests/deps.rs` while
  importing dozens of transitive crates for a small set of NDK C symbols.
- **Thin Kotlin `AppCompatActivity` + AndroidX** — requires Kotlin stdlib and
  AndroidX Maven artifacts in every build, complicates `ANativeWindow` /
  `AInputQueue` access, and increases APK size.
- **Compiling C `android_native_app_glue.c` via `cc` in `build.rs`** — adds a
  build dependency forbidden by `tests/deps.rs` and duplicates logic that is
  simpler, safer, and host-testable in Rust.
- **Unconditional `Backend::Android` enum variant on all OSes** — would require
  editing `src/main.rs` (outside T229's owned files) for an unreachable Linux
  match arm.

## Consequences

- `draw-sys` gains a zero-dependency, host-testable Android platform backend
  whose pure state machines run in `scripts/check.sh` on Linux and type-check on
  Windows.
- `AndroidEglContext` implements `draw_sys::egl::GlContext`, keeping
  `crates/draw-gfx/src/gpu/gl.rs` completely unchanged.
- `crates/draw-sys/src/android/input.rs` provides the clean extension point for
  [[T230 Touch and pen input on Android]], and `SafeInsets` provides the inset
  contract for [[T231 Touch interface]].
- On-device verification on the Lenovo Tab M11 (TB330FU, Android 15) remains a
  manual step recorded in `status: review` whenever no physical tablet is
  attached during unattended builds.

## Rollback plan

Write a rollback ADR amending/reverting `ADR-T229-1` and `git revert` the T229
commits to remove `crates/draw-sys/src/android/`, restore `#[cfg(target_os = "linux")]`
on `loader` and `egl` in `crates/draw-sys/src/lib.rs`, and remove the Android
helpers from `src/shell/backend.rs`. Desktop Linux and Windows code is
unaffected.
