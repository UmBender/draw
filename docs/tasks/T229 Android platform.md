---
id: T229
title: Android platform
status: review
wave: 102
branch: task/T229-android-platform
depends_on: [T227]
adrs: [ADR-T229-1]
feature: ""
tutorial: ""
tags: [task, android, platform]
---

# T229 Android platform

## Goal

draw runs on the tablet: an implementation of `Platform` in `crates/draw-sys/src/android`, compiled only for `target_os = "android"`, opens a window, draws with OpenGL ES through EGL on the `ANativeWindow`, and survives the Android life cycle.

Part of the Android port, planned on 2026-12-19: [[T226 Tablet interaction proposal]] comes first, then T227–T233. The spec step of each task turns the draft below into acceptance criteria with tests.

## Known facts (2026-12-19)

- Target device: Lenovo Tab M11 (TB330FU), Android 15 (ZUI 17), Mali-G52 (OpenGL ES 3.2), with its stylus. The owner writes maths by hand there today, in Nebo.
- What already carries over: the headless core ([[ADR-0003 Headless core and thin shell]]), the `Gpu` and `Platform` traits ([[ADR-T140-1 The Gpu and Platform traits]]), the OpenGL ES 3.0 backend over EGL ([[ADR-T145-1 GL context, function table and Gpu over OpenGL ES 3.0]]), pen pressure ([[ADR-T35-2 Pressure as per-point width factors on pen strokes]]), pen samples in `RawEvent` ([[ADR-T162-1 RawEvent carries the backend records and the pen samples]]) and device loss ([[ADR-T189-2 Device loss in the Gpu trait]]).
- Rules that hold: no new crate in a desktop build unless an ADR allows it ([[ADR-0014 Minimal dependencies and no unsafe]]); the file format promise ([[ADR-T108-1 The draw file format and its promise]]); the redraw budgets ([[ADR-T24-5 Redraw budgets]]); the binary limit ([[ADR-T82-1 Shipped binary limit of 20 MiB]]); Linux and Windows behaviour does not change.

## Spec

- **AC-1 (Platform architecture ADR)** — Add `docs/decisions/ADR-T229-1 Android Platform backend and lifecycle.md` (status `accepted`) recording: `android.app.NativeActivity` with self-contained zero-dependency Rust NDK glue (`dlopen` over `libandroid.so` / `libEGL.so`), the unsafe boundary documented under [[Unsafe primitives]] (`// SAFETY:` + `// TEST:` markers, `crates/draw-sys/src/android/` only), EGL/GLES 3.0 reuse of [[ADR-T145-1 GL context, function table and Gpu over OpenGL ES 3.0]] via `draw_sys::egl::GlContext`, surface loss mapping via [[ADR-T189-2 Device loss in the Gpu trait]], and the Storage Access Framework (SAF) file open/save contract.
  - Tests (`crates/draw-sys/src/android/mod.rs`): `adr_t229_1_exists_and_records_platform_contract`.
- **AC-2 (`Platform` implementation skeleton & pure state machine)** — Create `crates/draw-sys/src/android/` (`mod.rs`, `lifecycle.rs`, `egl.rs`, `storage.rs`, `input.rs` stub for [[T230 Touch and pen input on Android]], `keymap.rs`, plus `ffi.rs` behind `#[cfg(target_os = "android")]`) and export `pub mod android;` (and widen `loader` / `egl` to `#[cfg(any(target_os = "linux", target_os = "android"))]`) in `crates/draw-sys/src/lib.rs`, with all Android/NDK calls strictly behind `#[cfg(target_os = "android")]` so Linux and Windows builds do not change and `crates/draw-sys/Cargo.toml` adds zero external dependencies. Implement `AndroidPlatform` implementing `draw_sys::platform::Platform`. Keep lifecycle state transitions (`AppCmd`: `Create`, `Start`, `Resume`, `Pause`, `Stop`, `Destroy`, `InitWindow`, `TermWindow`, `WindowResized`, `ContentRectChanged`, `GainedFocus`, `LostFocus`, `LowMemory`, `ConfigChanged`, `SaveState`), safe-area inset math (`SafeInsets::from_content_rect`), and key mapping as pure, host-testable Rust functions compiled and unit-tested on Linux.
  - Tests (`crates/draw-sys/src/android/lifecycle.rs`, `mod.rs`): `lifecycle_create_start_resume_init_window_becomes_active`, `lifecycle_focus_changes_emit_focus_events_without_destroying_surface`, `lifecycle_safe_insets_from_content_rect_scales_and_clamps`, `lifecycle_safe_insets_rejects_non_finite_or_zero_scale`, `android_platform_pure_harness_implements_platform_trait`.
- **AC-3 (EGL surface on `ANativeWindow`)** — Implement pure `SurfaceState` / `SurfaceLossReason` / `EglConfigPlan` and `#[cfg(target_os = "android")] AndroidEglContext` in `crates/draw-sys/src/android/egl.rs`. Create/destroy the EGL window surface on `InitWindow` / `TermWindow` implementing `draw_sys::egl::GlContext` so the existing OpenGL ES 3.0 backend in `crates/draw-gfx` is reused unchanged. Map surface destruction followed by recreation (and `EGL_CONTEXT_LOST` / `EGL_BAD_SURFACE` errors) to a sticky `take_device_lost() -> bool` / `take_surface_lost() -> bool` flag matching [[ADR-T189-2 Device loss in the Gpu trait]] so GPU caches rebuild cleanly on resume.
  - Tests (`crates/draw-sys/src/android/egl.rs`): `egl_surface_init_creates_first_generation_without_device_loss`, `egl_surface_term_and_reinit_marks_device_lost_once`, `egl_surface_swap_error_context_lost_or_bad_surface_marks_device_lost`, `egl_config_candidates_prefer_msaa_then_opaque_then_rgba8`.
- **AC-4 (Lifecycle & autosave on pause)** — `Pause`, `Stop`, `SaveState`, and `Destroy` set `LifecycleEffects::flush_autosave = true` (`Destroy` also sets `CloseState::SessionEnding`) and pause rendering (`paused() == true`) before yielding; `LowMemory` sets `LifecycleEffects::trim_caches = true`; rotation/resize (`InitWindow`, `WindowResized`, `ConfigChanged`) emits `RawEvent::Resize(WindowMetrics)` (translated to `InputEvent::Resize` by `input_map`) with updated logical size and density scale factor (`dpi_scale = density_dpi / 160.0`), plus updated `SafeInsets` for system bars/cutouts.
  - Tests (`crates/draw-sys/src/android/lifecycle.rs`): `lifecycle_pause_and_stop_request_autosave_flush_and_pause_rendering`, `lifecycle_low_memory_requests_cache_trim_only`, `lifecycle_config_change_and_resize_emit_resize_with_dpi_scale`, `lifecycle_destroy_sets_session_ending_and_flushes_autosave`.
- **AC-5 (Storage & keyboard/mouse baseline)** — Implement `AndroidPaths` (preferring app-private external files storage with fallback to internal files storage; deriving `documents/`, `autosave/`, `cache/`) and `SafQueue` / `SafRequest` / `SafResult` / `SafAction` / `SafMimeType` / `SafDocumentUri` hooks for Storage Access Framework document open/save in `crates/draw-sys/src/android/storage.rs`. Implement Android `AKeyEvent` (`AKEYCODE_*` + `AMETA_*`) decoding in `crates/draw-sys/src/android/keymap.rs` and baseline mouse `AMotionEvent` decoding (move, buttons, wheel, plus `ToolType` stub for T230) in `crates/draw-sys/src/android/input.rs`, translating into existing `RawEvent` values without panicking on unknown codes or non-finite coordinates.
  - Tests (`crates/draw-sys/src/android/storage.rs`, `keymap.rs`, `input.rs`): `storage_paths_prefer_external_files_and_fallback_to_internal`, `storage_paths_reject_empty_directories`, `storage_saf_queue_enqueues_open_and_create_and_delivers_results`, `storage_saf_uri_validates_content_scheme`, `keymap_letters_digits_and_editing_keys_map_to_raw_keys`, `keymap_modifiers_extract_shift_ctrl_alt_bits`, `keymap_key_down_emits_key_and_printable_char_unless_ctrl_or_alt_held`, `keymap_unknown_keycode_maps_to_other_without_panicking`, `input_mouse_move_and_buttons_map_to_raw_pointer_and_button_events`, `input_mouse_scroll_maps_to_raw_wheel_event`, `input_non_finite_mouse_coords_are_ignored`, `input_stylus_and_finger_events_are_deferred_to_t230_stub`.
- **AC-6 (Host tests & desktop isolation)** — All pure lifecycle, EGL surface-loss, keymap, mouse input, inset, and storage-path unit tests run on Linux via `scripts/check.sh` and type-check on Windows (`clippy-windows`). Every `unsafe` item in `crates/draw-sys/src/android/` stays behind `#[cfg(target_os = "android")]` with `// SAFETY:` and `// TEST:` markers (`crates/draw-sys/tests/unsafe_refs.rs`) and compiles cleanly under `scripts/android.sh check` (`cargo ndk -t arm64-v8a -P 26 check --lib`, `RUSTFLAGS="-D warnings"`). `src/shell/backend.rs` wires the Android backend (`Backend::Android` and lifecycle/platform bridge helpers) behind `#[cfg(target_os = "android")]` plus host-tested `ANDROID_WHEEL_UNITS_PER_NOTCH` and `ignored_on_android`.
  - Tests (`src/shell/backend.rs`): `wheel_unit_for_android`, `android_backend_is_not_a_cli_flag_value`, `backend_flag_is_ignored_on_android`, plus `scripts/check.sh` and `scripts/android.sh check`.

## Out of scope

- Touch and stylus pressure/tilt/palm-rejection gestures (T230).
- Touch UI chrome (T231).
- On-screen soft keyboard / IME bridge (`K1`, deferred to follow-up task).

## Files owned

- `crates/draw-sys/src/android/`
- `crates/draw-sys/src/lib.rs` (android module export)
- `crates/draw-sys/Cargo.toml` (target-gated Android deps if any, per ADR-T229-1)
- `src/shell/backend.rs` (Android platform wiring)
- `docs/decisions/ADR-T229-1*.md`
- `docs/tasks/T229 Android platform.md`

## Subtasks (one commit each)

- [x] spec — `docs(T229): specify Android platform acceptance criteria and ADR`
- [x] tests — `test(T229): add failing tests for Android platform`
- [x] models — `feat(T229): add Android platform models and NDK signatures`
- [x] behaviour — `feat(T229): implement Android platform, EGL, lifecycle, and input`
- [x] quality — `chore(T229): pass clippy, rustfmt, and Android cross-check`
- [x] docs — `docs(T229): finalize task note and mark for review`

## Learning path

None (`feature: ""`, `tutorial: ""`): T229 is Android platform infrastructure (window, EGL, lifecycle, storage, and raw input baseline); user-facing Android docs follow once touch/pen input ([[T230 Touch and pen input on Android]]) and touch UI ([[T231 Touch interface]]) are in place.

## Log

- 2026-12-20 — Spec step: wrote [[ADR-T229-1 Android Platform backend and lifecycle]], refined AC-1..AC-6 with concrete module APIs and test functions, and set `status: in-progress`.
- 2026-12-20 — UNATTENDED CHOICE: Chose `android.app.NativeActivity` with self-contained zero-dependency Rust NDK glue (`dlopen` over `libandroid.so` / `libEGL.so`) rather than external `android-activity`/`ndk` crates or a Kotlin activity, keeping `crates/draw-sys/Cargo.toml` zero-dependency and `tests/deps.rs` green under [[ADR-0014 Minimal dependencies and no unsafe]].
- 2026-12-20 — UNATTENDED CHOICE: Widen `loader` and `egl` in `crates/draw-sys/src/lib.rs` to `#[cfg(any(target_os = "linux", target_os = "android"))]` so `AndroidEglContext` directly implements `draw_sys::egl::GlContext` (reused unchanged by `crates/draw-gfx/src/gpu/gl.rs`); leave `crates/draw-gfx/src/gpu.rs` and `src/shell/gpu_native.rs` untouched (outside T229 *Files owned*) and document the minimal `cfg` widening in `ADR-T229-1` for full render-loop integration.
- 2026-12-20 — UNATTENDED CHOICE: Gate `Backend::Android` in `src/shell/backend.rs` behind `#[cfg(target_os = "android")]` so `src/main.rs` (outside T229 *Files owned*) keeps its exhaustive Linux/Windows `match backend` unchanged without edits.
- 2026-12-20 — UNATTENDED CHOICE: Keep `feature: ""` and `tutorial: ""` (platform infrastructure task, mirroring [[T227 Android build and CI]]).
- 2026-12-20 — Tests step: added all 29 failing unit tests for AC-1..AC-6 across `crates/draw-sys/src/android/` (`mod.rs`, `lifecycle.rs`, `egl.rs`, `storage.rs`, `keymap.rs`, `input.rs`) and `src/shell/backend.rs`, verified `cargo test -p draw-sys --lib` and `cargo test --lib shell::backend` fail to compile on the unimplemented types/functions.
- 2026-12-20 — Models step: widened `loader` and `egl` in `crates/draw-sys/src/lib.rs` to `#[cfg(any(target_os = "linux", target_os = "android"))]`, added documented models, constants, signatures, and `todo!()` stubs across `crates/draw-sys/src/android/` (`mod.rs`, `lifecycle.rs`, `egl.rs`, `storage.rs`, `keymap.rs`, `input.rs`, `ffi.rs`) and `src/shell/backend.rs`; verified `cargo build`, `cargo test -p draw-sys --test unsafe_refs`, test compilation, and `scripts/android.sh check` (`aarch64-linux-android`, `-D warnings`) all pass cleanly.
- 2026-12-20 — Behaviour step: implemented `LifecycleState` and `SafeInsets` math, `SurfaceState` / `EglConfigPlan` and `cfg(android)` `AndroidEglContext`, `AndroidPaths` and `SafQueue`/`SafDocumentUri`, `AKeyEvent` keymap decoder, baseline mouse `AMotionEvent` decoder with T230 stub, `cfg(android)` `AndroidLib` NDK glue and `ANativeActivity_onCreate` thread bridge, `AndroidPlatform` (`Platform` impl), and `src/shell/backend.rs` Android helpers; verified `cargo test --workspace` and `scripts/android.sh check` (`arm64-v8a`, `-D warnings`) are green.
- 2026-12-20 — Quality step: formatted `crates/draw-sys/src/android/{egl,ffi,lifecycle}.rs` with `cargo fmt`, replaced wildcard enum match arms and `assert!(events.is_empty())` in `crates/draw-sys/src/android/input.rs` tests to satisfy `clippy -D warnings`, confirmed zero `todo!()` macros remain, and verified `scripts/check.sh` (format, clippy, clippy-windows, workspace tests, compile-fail, rustdoc) and `scripts/android.sh check` (`arm64-v8a`, `-D warnings`) are all green.
- 2026-12-20 — Docs step: verified AC-1..AC-6, `ADR-T229-1` (`status: accepted`), files owned (`git diff --name-only task/T227-android-build-and-ci..HEAD` stays strictly within *Files owned*; zero new dependencies; no shared indexes modified), and clean commit history; no feature or tutorial note applies (`feature: ""`, `tutorial: ""`, platform infrastructure task). Re-verified `scripts/check.sh` green and set `status: review`. Manual checks for owner: review the four `UNATTENDED CHOICE:` entries above, and verify on the Lenovo Tab M11 (TB330FU, Android 15 / Mali-G52) via `scripts/android.sh build` and `scripts/android.sh install` (`ANativeActivity` startup, EGL surface create/destroy/recreate on pause/resume, autosave flush on pause, rotation/resize and safe-area insets, and Bluetooth keyboard/mouse baseline) once the full Android render loop (`crates/draw-gfx/src/gpu.rs` and `src/shell/gpu_native.rs` `cfg` widening noted in `ADR-T229-1`) is wired.
