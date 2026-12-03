---
id: ADR-T187-4
title: A window thread on Windows
status: accepted
kind: decision
date: 2026-12-01
task: T187
builds_on: [ADR-T140-1]
amends: []
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr, windows]
---

# ADR-T187-4 A window thread on Windows

## Context

§7 of the [[2.0 Architecture proposal]] allows threads only with a measured
gain. On Windows, while the user drags or resizes a window, `DefWindowProc`
runs its own modal message loop; a single-threaded app does not draw
during that time and the canvas freezes or stretches. Some menus and
system dialogs do the same ([[Windows port proposal]] §3.4).

## Decision

1. A **window thread** owns the `HWND` and only pumps messages. It turns
   them into `RawEvent`s, sends them over a channel and sets an auto-reset
   event. It never waits on the app thread, so DXGI's own window messages
   cannot deadlock.
2. The **app thread** runs `app::run`, owns the D3D11 device and the swap
   chain, and waits with `WaitForMultipleObjects` on the frame-latency
   handle, the input event and the quit event. A resize reaches it as an
   event; it calls `ResizeBuffers` itself.
3. Only `Send` data crosses. `Drop` of the platform stops and joins the
   window thread and releases the swap chain before the window is
   destroyed.
4. This is an exception to §7 for **correctness**, not speed. Linux keeps
   one thread.

## Alternatives considered

- **One thread, drawing from `WM_SIZE`/`WM_PAINT` inside the modal loop** —
  re-enters the app from a window procedure and still misses system menus.
- **One thread and a frozen canvas during a resize** — visible and wrong.

## Consequences

- The canvas keeps drawing during a move or resize; pen input is read while
  a frame renders.
- Built by [[T188 Win32 window thread and message loop]], whose tests open,
  resize and close a real window.

## Rollback plan

A rollback ADR and revert of T188's thread; the `Platform` interface does
not change.
