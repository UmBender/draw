---
id: ADR-T189-2
title: Device loss in the Gpu trait
status: accepted
kind: decision
date: 2026-12-02
task: T189
builds_on: [ADR-T187-1, ADR-T140-1]
amends: [ADR-T140-1]
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr, windows]
---

# ADR-T189-2 Device loss in the Gpu trait

## Context

[[ADR-T187-1 Direct3D 11 as the Windows Gpu]] item 6 adds
`GpuError::DeviceLost`: a driver update or a GPU reset removes the
Direct3D device, and every resource on it is gone. The renderer must
rebuild what it keeps on the GPU from the document. The shell drops the
result of `submit` in `RenderCtx::submit` (a refused list is dropped), so
the app never sees that error value.

## Decision

1. `GpuError` gets `DeviceLost`: the device was removed or reset.
2. The interpreter that sees the loss makes a new device at once and
   returns `DeviceLost` from the failing call. Every handle made before is
   then unknown (`UnknownHandle`); the calls after it work on the new
   device.
3. `Gpu::take_device_lost(&mut self) -> bool` (default `false`) says
   whether a loss happened since the last call, and clears it. GL and the
   null interpreter never lose their device.
4. `app::run` asks after every frame. On a loss it drops the drawing
   context (glyph pages, pipelines, menu glyphs) and the cached frame
   (document layer, minimap overview, retained buffers), keeps the
   settings, loads the fonts again and asks for a frame, which draws in
   full from the document.
5. `RecordingGpu::lose_device_at_submit(n)` makes the `n`-th `submit`
   return `DeviceLost`, so the path is tested on Linux.

## Alternatives considered

- **Return the error from `RenderCtx::submit`** — every drawing helper
  would carry a `Result` for an event that happens about never.
- **A `recover` method the app calls** — the app would need to know when
  the backend is ready again; making the device in the failing call is
  simpler and has no half-lost state.

## Consequences

- A frame drawn during the loss is dropped; the next one is complete.
- New `Gpu` interpreters inherit the default `false`.

## Rollback plan

Revert the T189 commits; remove `DeviceLost` and `take_device_lost`
together with the Direct3D interpreter.
