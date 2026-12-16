---
id: ADR-T218-1
title: The frame loop presents through the Gpu trait
status: accepted
kind: decision
date: 2026-12-16
task: T218
builds_on: ["[[ADR-T189-1 The Direct3D 11 interpreter keeps the GL conventions]]", "[[ADR-T189-2 Device loss in the Gpu trait]]"]
amends: []
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr]
---

# ADR-T218-1 The frame loop presents through the Gpu trait

## Context

On X11 and Wayland the platform owns the GL surface and swaps the buffers
in `next_frame`. On Windows the swap chain belongs to `D3d11Gpu`, and
`Win32Platform` cannot reach it. Nobody called `present`, so the window
stayed blank.

## Decision

`Gpu` gets `resize_window`, `present` and `frame_latency_handle`, and
`Platform` gets `pace_frames`. Each has a default that does nothing. The
frame loop calls them on every system; only the Windows types implement
them.

## Alternatives considered

- **Give the swap chain to `Win32Platform`**: `draw-sys` would depend on
  Direct3D, and a device loss would cross two crates.
- **A Windows wrapper around the platform and the Gpu, like `SizedGpu`**:
  `app::run` takes them apart, so they would share the swap chain through
  a cell, and no Linux test would see a missing present.
- **Present inside `submit`**: one frame has several submits.

## Consequences

The loop is tested on Linux with the recording Gpu, so a missing present
fails there. A new backend must say who presents: its platform or its
Gpu, never both.

## Rollback plan

Revert the behaviour and models commits of T218 and write an ADR that
reverts this one. The Windows window is blank again.
