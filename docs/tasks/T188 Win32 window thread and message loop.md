---
id: T188
title: Win32 window thread and message loop
status: review
wave: 78
branch: task/T188-win32-window-thread-and-message-loop
depends_on: [T187]
adrs: [ADR-T188-1]
feature: "[[Windows]]"
tutorial: ""
tags: [task, windows]
---

# T188 Win32 window thread and message loop

## Goal

`draw-sys` opens a Win32 window on its own thread, Per-Monitor V2 DPI
aware, 1280×800 logical pixels, with a dark title bar. It hands resize,
DPI, close and end-of-session events to the app thread, and implements
the window part of `Platform`. No GPU and no input yet.

## Known facts (2026-11-24)

- Decisions: the window thread of the [[Windows port proposal]] §3.4
  and the window details of §3.6, as ADRs written in
  [[T187 Windows ADRs and portable seams]].
- While the user drags or resizes, `DefWindowProc` runs a modal loop;
  the window thread may block there, the app thread must not.
- The window thread never waits on the app thread. Events cross over a
  channel plus an auto-reset event; the app thread waits on its handles
  with `WaitForMultipleObjects` in `next_frame` / `next_idle`. The swap
  chain's frame-latency handle joins that wait in [[T189 Direct3D 11 Gpu]].
- `EnableMouseInPointer(TRUE)` must be called once, before any window
  exists: done here, used by [[T190 Windows keyboard and pointer]].
- Per-Monitor V2 is set at run time with
  `SetProcessDpiAwarenessContext`, so test binaries get it too; the
  app's manifest repeats it in [[T192 Windows platform in main and the e2e suite]].
- Windows tests run only on the Windows CI job (proposal, question 7).

## Spec

Pure decoders live in `win32/decode.rs`, compiled on every OS and tested
on Linux by `crates/draw-sys/tests/win32_pure.rs`; the rest of `win32/`
is `cfg(windows)` and tested by `crates/draw-sys/tests/win32.rs` on the
Windows CI job only. `lib.rs` now declares `pub mod win32` on every OS;
`win32/mod.rs` gates everything but `decode` on `cfg(windows)`.

Public API (`draw_sys::win32`, Windows only): `Win32Platform::open(title,
class)`, `Platform` for it, `close_requested`, `session_ending`,
`handle`, `title`, `class_name`, `dpi`, `client_size`, `requested_size`,
`dark_title_bar`, `in_modal_loop`, `set_logical_size`, `waker` /
`Win32Waker::wake`, `simulate(Simulated)` (the messages Windows would
send: close, end of session, a DPI change, a modal loop; used by the tests
and later the e2e harness) and the free function `is_window(handle)`.

- **AC-1** — A window opens with title, class and 1280×800 logical
  size, scaled by the monitor's DPI, with the dark title bar.
  Tests: `win32_window_opens_with_title_and_logical_size`,
  `win32_window_uses_the_dark_title_bar`; pure
  `logical_to_physical_scales_by_dpi_and_rounds`,
  `scale_from_dpi_is_dpi_over_96`, `scale_from_dpi_zero_is_one`,
  `window_metrics_divides_by_the_scale`.
- **AC-2** — Resizes and DPI changes reach `window()` and `poll` as
  `Resize`; `WM_DPICHANGED` applies the suggested rectangle.
  Tests: `win32_resize_reaches_window_metrics`,
  `win32_dpi_change_updates_the_scale`; pure
  `size_from_lparam_reads_the_low_and_high_words`,
  `dpi_from_wparam_reads_the_low_word`,
  `suggested_rect_turns_edges_into_position_and_size`,
  `suggested_rect_with_inverted_edges_is_empty`,
  `decode_size_restored_is_resize`, `decode_size_minimized_is_minimized`,
  `decode_dpi_changed_reads_the_dpi`.
- **AC-3** — `WM_CLOSE` sets `close_requested`; `WM_QUERYENDSESSION`
  allows the end of session and `WM_ENDSESSION` (`wParam = TRUE`) reports
  a quit (`session_ending`, `close_requested`) that the app flushes like
  `SIGTERM`; the window thread waits at most 5 s for that flush
  ([[ADR-T188-1 A bounded flush wait at session end]]).
  Tests: `win32_close_sets_close_requested`,
  `win32_end_session_reports_quit`; pure `decode_close_is_close`,
  `decode_end_session_reads_whether_it_ends`,
  `decode_query_end_session_is_query`, `decode_other_message_is_other`.
- **AC-4** — `next_idle` sleeps (an infinite `WaitForMultipleObjects`, no
  polling) until an event, a `Win32Waker::wake` or `schedule_update`; it
  wakes while the window thread is in a modal loop. Tests:
  `win32_idle_wakes_on_schedule_update`,
  `win32_idle_sleeps_until_woken`,
  `win32_app_thread_wakes_during_a_modal_loop`.
- **AC-5** — Dropping the platform stops and joins the window thread and
  destroys the window. Test: `win32_drop_joins_the_window_thread`.
- **AC-6** — Keyboard, pointer, pen and clipboard return nothing yet,
  documented as T190 and T191.
  Test: `win32_platform_input_parts_return_nothing`.

Manual check (the owner's friend): move and resize the window and drag
it between monitors with different scales; the window follows.

## Out of scope

- The GPU and the swap chain ([[T189 Direct3D 11 Gpu]]); input
  (T190, T191); `main` ([[T192 Windows platform in main and the e2e suite]]).

## Files owned

- `crates/draw-sys/src/win32/**` (except `folders.rs`), the `win32`
  lines of `crates/draw-sys/src/lib.rs`
- `crates/draw-sys/Cargo.toml` (`windows` features), `Cargo.lock`
- `crates/draw-sys/tests/win32.rs`, `crates/draw-sys/tests/win32_pure.rs`
- the ADRs this task writes
- this note

## Subtasks (one commit each)

- [x] spec — `docs(T188): specify the Win32 window`
- [x] tests — `test(T188): add failing tests for the Win32 window`
- [x] models — `feat(T188): add the Win32 window types`
- [x] behaviour — `feat(T188): implement the Win32 window thread`
- [x] quality — `chore(T188): pass clippy and rustfmt`
- [x] docs — `docs(T188): add the Windows feature note`

## Log

- 2026-11-24 — written from the Windows port proposal.
- 2026-12-02 — spec: final test names; ADR-T188-1 (bounded flush wait at
  session end, amends ADR-T187-4).
- 2026-12-02 — UNATTENDED CHOICE: no test can drive a real drag on the
  CI runner, so `Simulated::EnterModalLoop` runs a nested message loop on
  the window thread, as `DefWindowProc` does during a move or resize, and
  `Simulated::DpiChanged` feeds `WM_DPICHANGED` the window's rectangle
  scaled to the new DPI. The real modal loop and monitor change stay the
  owner's friend's manual check.
- 2026-12-02 — UNATTENDED CHOICE: the pure decoder of the suggested
  rectangle is `suggested_rect([left, top, right, bottom])`; the window
  procedure reads the `RECT` that `lParam` points to and passes its edges.
- 2026-12-02 — tests pushed red: CI run 46837056720 (failure; the tests
  do not compile without `win32::decode`).
- 2026-12-02 — behaviour pushed: CI run 46839509819, windows job red on
  rustfmt only (fixed in the quality step).
- 2026-12-02 — quality pushed: CI run 46840428329, **windows job green**
  with all 11 `win32_*` tests passing on the runner, gates and msrv green.
  `scripts/check.sh` green locally, including the Windows-target clippy.
- 2026-12-02 — owner to do at integration: the coverage job is red only
  with `coverage.sh: win32: no baseline in coverage-baseline.toml`, because
  `win32/decode.rs` is a new module measured on Linux (100.0 % in run
  46840428329). Add `win32 = 100.0` to `coverage-baseline.toml`, which
  this task does not own.
- 2026-12-02 — owner to do at integration: `docs/architecture/
  Architecture.md` (not owned) does not mention `draw-sys::win32` yet;
  the module is described in [[Windows]].
- 2026-12-02 — `Cargo.toml` of `draw-sys` gains the `windows` features
  `Win32_Graphics_Dwm`, `Win32_Graphics_Gdi`, `Win32_Security` (needed by
  `CreateEventW`), `Win32_System_LibraryLoader`, `Win32_System_Threading`,
  `Win32_UI_HiDpi`, `Win32_UI_Input_Pointer`,
  `Win32_UI_WindowsAndMessaging`; `Cargo.lock` is unchanged.
- 2026-12-02 — the `Win32Platform` test hooks (`simulate`,
  `set_logical_size`, `title`, `class_name`, `client_size`,
  `requested_size`, `in_modal_loop`) are public so the T192 e2e harness
  can use them.
