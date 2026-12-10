---
id: ADR-T204-2
title: Frame read-back through the Gpu trait
status: accepted
kind: decision
date: 2026-12-10
task: T204
builds_on: [ADR-T159-1, ADR-T189-2]
amends: [ADR-T204-1]
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr, windows, e2e, gpu]
---

# ADR-T204-2 Frame read-back through the Gpu trait

## Context

[[ADR-T204-1 Windows e2e through a PowerShell input server and a frame read-back]]
reads the drawn frame back on Windows through a `ReadBack = fn() -> Option<Frame>`
set by `Hooks::from_files`, so `src/shell/app.rs` stays untouched. A plain
`fn()` cannot reach the frame: the app renders through `draw-gfx`, and the
Direct3D 11 image is read by `D3d11Gpu::read_window(&mut self)`, which needs
the live device the app owns. The first behaviour step called macroquad,
which the project no longer has, and the `clippy-windows` gate failed.

## Decision

- `Gpu` gets a provided method `read_window_image(&mut self) -> Result<WindowImage, GpuError>`;
  `WindowImage { width, height, rgba }` is the window's RGBA8 image, rows
  from the top, size in physical pixels. Its default
  is `Err(GpuError::Backend(..))`; `D3d11Gpu` returns its window image. The
  GL backends and the recording interpreters keep the default.
- The e2e hooks no longer hold a function: `Hooks::with_read_back(self)`
  only turns the read-back on (`from_files` does it under `cfg(windows)`),
  and `Hooks::frame_presented_reading(settled, snapshot, read)` takes the
  reader from the caller. It calls `read` only when the read-back is on and
  a sync is answered. `frame_presented(settled, snapshot)` is the same with
  no reader.
- `src/shell/app.rs` passes `ctx.gpu_mut().read_window_image()` as the reader in
  `answer_sync`, before the swap. This amends ADR-T204-1's "`app.rs` stays
  untouched": the call site of the hooks changes, the options do not.

## Alternatives considered

- **A global set by the Windows `start`** — hides the device behind a
  static, against the no-global style of the shell.
- **A second trait bound on `app::run` for the read-back** — every `Gpu`
  of every backend and test would need an impl; the provided method gives
  the same with one override.
- **PowerShell screen capture** — rejected in ADR-T204-1 (races the swap).

## Consequences

- One provided method on `Gpu`; no backend but D3D11 changes.
- The read-back costs a staging copy per answered sync, on Windows e2e
  runs only.
- A read that fails (device loss) writes no PPM; the case then fails on
  the missing frame, and the device loss path runs as usual.

## Rollback plan

Revert the T204 commits that add `Gpu::read_window_image` and the reader of
`answer_sync`; the hooks then read no frame and the Windows pixel checks
fail, as before this ADR.
