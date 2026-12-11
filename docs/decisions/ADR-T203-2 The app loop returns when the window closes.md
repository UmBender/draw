---
id: ADR-T203-2
title: The app loop returns when the window closes
status: accepted
kind: decision
date: 2026-12-10
task: T203
builds_on: [ADR-T140-1, ADR-T188-1]
amends: []
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr, windows, exit, autosave]
---

# ADR-T203-2 The app loop returns when the window closes

## Context

The frame loop of `app::run` has no exit of its own. On Linux the
`Closing` wrapper of `src/shell/gpu_native.rs` ends the process after
the frame that saw the close. On Windows `main` hands the bare
`Win32Platform` to `app::run`: `WM_CLOSE` and `WM_ENDSESSION` set its
close state, but nothing reads it, so `draw.exe` never exits. The first
Windows CI run of `tests/windows_process.rs` showed it: the close and
log-off tests waited 20 s for an exit that never came.

The log-off case also needs the autosave on disk (ADR-T188-1), but the
autosaver writes at most every 30 s, and nothing forces a write at the
end of the session.

## Decision

- `draw_sys::platform` gets `CloseState { Open, Requested, SessionEnding }`
  and `Platform::close_state(&self) -> CloseState`, a provided method
  that returns `Open`. `Win32Platform` returns its close state (the
  private `Closing` enum becomes this type). X11, Wayland, the recording
  platform and the test platforms keep the default.
- After each frame, `app::run` reads `close_state()`:
  - `Requested`: waits for the autosave write in progress, then returns;
  - `SessionEnding`: `Autosaver::flush` writes the document at once if it
    differs from the one on disk (no 30 s interval, on this thread), then
    `app::run` returns.
- Returning drops the platform: `Win32Platform::drop` releases the window
  thread waiting on `flushed` and destroys the window. `main` already
  calls `diag::finish("window closed")` after `block_on(app::run(..))`,
  and returns, so the exit code is 0. `main.rs` is unchanged.

## Alternatives considered

- **`impl CloseRequest for Win32Platform` and the `Closing` wrapper in
  `main`**, as on Linux: ends the process from outside the loop, with no
  access to the editor, so the log-off flush would still need a path in
  `app.rs`; and `main.rs` belongs to T192.
- **A Windows-only check in `app::run`** (`cfg(windows)` with a downcast
  to `Win32Platform`): the shell is generic over `Platform` (ADR-T140-1),
  with no trait objects to downcast.

## Consequences

- One provided method on `Platform`; only the Win32 backend overrides it.
- On Windows a close waits for the autosave in progress, at most one
  write; a log-off writes the document once more, within the 5 s the
  window thread waits (ADR-T188-1).
- Linux behaviour is unchanged: its wrapper ends the process before the
  loop could read the default `Open`.
- *Files owned* of T203 widen to `crates/draw-sys/src/platform.rs` (the
  new type and method) and `src/shell/autosave.rs` (`Autosaver::flush`).

## Rollback plan

Revert the T203 commits that add `CloseState`, `Platform::close_state`,
`Autosaver::flush` and the check in `app::run`; `draw.exe` then no longer
exits on close or log-off, as before this ADR.
