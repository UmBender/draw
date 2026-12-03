---
id: ADR-T187-1
title: Direct3D 11 as the Windows Gpu
status: accepted
kind: decision
date: 2026-12-01
task: T187
builds_on: [ADR-T140-1, ADR-T168-1]
amends: [ADR-T140-1]
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr, windows]
---

# ADR-T187-1 Direct3D 11 as the Windows Gpu

## Context

draw draws through the `Gpu` trait of [[ADR-T140-1 The Gpu and Platform traits]];
on Linux its interpreter is OpenGL ES 3.0 over EGL or GLX
([[ADR-T145-1 GL context, function table and Gpu over OpenGL ES 3.0]]).
Windows needs a second interpreter. The owner asked for the fastest and
safest choice on Windows, with an Intel iGPU as the target and no Windows
machine of their own ([[Windows port proposal]] §3.1, §8a).

## Decision

1. **Direct3D 11** (feature level 10_0 or better) is the `Gpu` on Windows,
   a second interpreter next to `gpu/gl.rs`, in `draw-gfx/src/gpu/d3d11.rs`.
2. **Presentation**: a DXGI flip-model swap chain
   (`DXGI_SWAP_EFFECT_FLIP_DISCARD`) with the frame-latency waitable
   object and `SetMaximumFrameLatency(1)`: at most one frame queued, and the
   same handle is the idle wait.
3. **WARP** is the fallback device when no hardware device can be made,
   and the device of the CI tests (with the debug layer).
4. **Mapping**: buffers to `ID3D11Buffer`, textures to `Texture2D` with a
   shader view, targets to render targets, `samples > 1` to an off-screen
   multisampled target resolved with `ResolveSubresource`, pipelines to
   blend states, `read_texture` to a staging copy.
5. **Shaders** are HLSL, compiled offline to DXBC with `fxc` and checked
   in; a test on the Windows CI job recompiles them and fails when the
   checked-in bytes differ (the pattern of
   [[ADR-T168-1 Generated Wayland protocol code and surface type states]]).
   No shader compiler is loaded at run time.
6. **Device loss** (`DXGI_ERROR_DEVICE_REMOVED`) is a new
   `GpuError::DeviceLost`; the renderer rebuilds its retained buffers from
   the document. GL never reports it. This amends ADR-T140-1.

## Alternatives considered

- **WGL and OpenGL 3.3** — least new code, but Intel's weaker Windows GL
  driver, no control of flip-model presentation or latency, and no WARP.
- **ANGLE** — two C++ DLLs of about 10 MB (half the binary budget) and a
  translation layer we do not control.
- **Vulkan** — the most `unsafe` code, and Linux keeps GL anyway: a third
  backend, not a replacement.
- **Direct3D 12** — explicit like Vulkan, no gain at a handful of draw calls.

## Consequences

- Two GPU backends to keep equal: render parity tests compare D3D11 on WARP
  with GL on llvmpipe; a renderer feature lands in both or CI fails.
- CI renders deterministically without a GPU.
- Built by [[T189 Direct3D 11 Gpu]]; T187 only records the decision.

## Rollback plan

Before T189 lands, a new ADR chooses another API; nothing is built yet.
After, a rollback ADR plus `git revert` of the T189 commits removes
`d3d11.rs` and `GpuError::DeviceLost`.
