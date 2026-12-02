---
title: Windows
task: "[[T188 Win32 window thread and message loop]]"
adrs: [ADR-T187-1, ADR-T187-2, ADR-T187-3, ADR-T187-4, ADR-T187-5, ADR-T187-6, ADR-T187-7, ADR-T188-1]
tutorial: ""
shortcuts: []
tags: [feature, windows]
---

# Windows

## What it does

draw runs natively on Windows 10 1809 and later, x86_64, from the
[[Windows port proposal]]. The port is built one task at a time; this note
grows with each of them.

- [[T188 Win32 window thread and message loop]] — the window: 1280×800
  logical pixels scaled to the monitor's DPI (Per-Monitor V2), a dark title
  bar, resizes and DPI changes while the user drags it, close and end of
  session. No drawing and no input yet.
- Next: [[T189 Direct3D 11 Gpu]], [[T190 Windows keyboard and pointer]],
  [[T191 Windows pen and clipboard]],
  [[T192 Windows platform in main and the e2e suite]].

## How to use

Nothing to use yet: `main` opens the Windows platform in T192.

| Action | Shortcut / gesture |
|--------|--------------------|
| Close the window | the title bar's close button, `Alt+F4` |

## How it works

- `crates/draw-sys/src/win32/window.rs` — the **window thread**
  ([[ADR-T187-4 A window thread on Windows]]): it registers the class,
  creates the window, applies `DWMWA_USE_IMMERSIVE_DARK_MODE` and pumps
  messages. The window procedure turns `WM_SIZE`, `WM_DPICHANGED`
  (applying the suggested rectangle), `WM_CLOSE` and `WM_ENDSESSION` into
  messages for the app thread, sent over a channel, then sets an
  auto-reset event. It never waits on the app thread, except at most 5 s
  for the flush at the end of a session
  ([[ADR-T188-1 A bounded flush wait at session end]]).
- `crates/draw-sys/src/win32/platform.rs` — `Win32Platform`, the app
  thread's side: `poll` drains the channel into `RawEvent::Resize`,
  `close_requested` and `session_ending`; `next_idle` waits on the event
  with `WaitForMultipleObjects` (0 % CPU), `next_frame` at most 16 ms until
  T189 adds the swap chain's frame-latency handle. `Win32Waker` wakes it
  from other threads. Dropping it releases the flush wait, stops the
  thread and joins it.
- `crates/draw-sys/src/win32/decode.rs` — the pure message decoders and DPI
  arithmetic, compiled and tested on every OS.
- `crates/draw-sys/src/win32/event.rs` — the auto-reset event.
- Per-Monitor V2 awareness and `EnableMouseInPointer` are set once per
  process, before any window exists, so test binaries get them too.

## Limits

- Keyboard, pointer, pen and clipboard return nothing until T190 and T191.
- The tests drive a modal loop and a DPI change with
  `Win32Platform::simulate`; a real drag across monitors with different
  scales is a manual check.
