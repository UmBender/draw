---
id: ADR-T214-1
title: Windows end-to-end runs capture the window and set the user folders aside
status: accepted
kind: decision
date: 2026-12-16
task: T214
builds_on: [ADR-T75-1, ADR-T80-1, ADR-T92-2, ADR-T187-5]
amends: []
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr, windows, e2e]
---

# ADR-T214-1 Windows end-to-end runs capture the window and set the user folders aside

## Context

The harness of T204 (`tests/e2e_windows.rs`) had never run. Reading it
against the shared cases shows three gaps that need a decision:

1. **Pixels.** `--e2e-frame` writes `CachedFrame::read_view`, the picture
   of Ctrl+E (ADR-T92-2): no toolbar, selection or menus. The shared
   goldens are `grim` screenshots of the whole window. A missing toolbar is
   not an anti-aliasing difference, so a `.d3d11.` golden may not hide it.
2. **Window size.** The shared goldens are of an 800×600 window
   (`viewport 800.0 600.0`); `draw.exe` opens at 1280×800, and the
   `resize` directive does nothing. The harness can post messages to the
   window but cannot size it.
3. **User folders.** On Windows the state and files folders are Known
   Folders (ADR-T187-5). The harness sets `LOCALAPPDATA` and `APPDATA` for
   the child and then looks for the log, the autosave and the crash log in
   its own folder. Nothing in the app reads those variables, so the checks
   of `draw.log` and `crash.log` could pass without reading anything.
   Exports go to the real Documents folder.

`src/shell/app.rs` and `crates/` are outside the files of this task.

## Decision

- `scripts/e2e.ps1` gets a second mode, `-Window <handle>`, with either
  `-Width <w> -Height <h>` (client size, window moved to the top left
  corner of the screen and kept on top) or `-Capture <file>` (the client
  area as a binary PPM, read from the screen). It uses P/Invoke from
  `Add-Type`; the Rust harness needs no `unsafe` and no new dependency.
- The harness sizes the window to 800×600 before the first step, runs
  `resize` the same way, and waits for the `viewport` line of the dump.
- Screenshots and the export check compare the **captured window**. The
  harness stops passing `--e2e-frame`. The hook stays in the app.
- The harness uses the real `local_app_data()\draw` and
  `documents()\draw`. Each is renamed to `draw.e2e-saved` before the run
  and renamed back after it, also when a case fails. If a saved folder is
  already there (a run that was killed), the run stops with an error that
  names it, and deletes nothing.
- `-Update` writes only `*.d3d11.ppm`. It never writes a shared golden or
  a snapshot.

## Alternatives considered

- **Keep `--e2e-frame` and make `.d3d11.` goldens from it** — every
  golden would lack the toolbar and menus, which are what the cases
  `toolbar-clicks`, `menus-palette` and `menus-sheet` are about.
- **Read the window back through the `Gpu` trait** (the unmerged
  ADR-T204-2 of the first T204 branch) — changes `draw-gfx` and
  `app.rs`, outside this task, and still skips the presentation to the
  screen, which `grim` covers on Linux.
- **A state folder flag in the app** — a new user-visible option only for
  tests, outside this task.
- **Delete the user folders before each case** — loses a developer's
  autosave and drawings.

## Consequences

- Positive: the Windows pixels are of the same thing as the Linux ones.
- Positive: the log and crash checks read the files the app writes.
- Negative: the run needs a visible desktop. The window stays on top, and
  another window above it would show in the capture.
- Negative: do not use draw on the same account during a run.
- Follow-up: whether `--e2e-frame` still earns its place is for the owner.

## Links

- Spec / task: [[T214 Windows end-to-end suite runs green]]
- Feature: [[End-to-end tests]]
