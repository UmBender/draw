---
id: ADR-T189-1
title: The Direct3D 11 interpreter keeps the GL conventions
status: accepted
kind: decision
date: 2026-12-02
task: T189
builds_on: [ADR-T187-1, ADR-T159-1, ADR-T173-1, ADR-T187-4]
amends: []
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr, windows]
---

# ADR-T189-1 The Direct3D 11 interpreter keeps the GL conventions

## Context

[[ADR-T187-1 Direct3D 11 as the Windows Gpu]] makes Direct3D 11 the `Gpu`
on Windows. The shell and the renderer were written against the GL
interpreter: a target's texture stores its rows from the bottom
([[ADR-T159-1 Texture filter and readback in the Gpu trait]]), the shell
samples it with flipped texture coordinates, and the PNG export flips the
rows it reads back. Direct3D stores the top row first. Nobody on the
project runs Windows: the shaders are compiled where `fxc` exists (the
Windows CI job), and the pixels are checked against goldens made on Linux.

## Decision

1. **GL's row order.** A pass into a render target flips y in the vertex
   shader (a `flip` constant of `-1`; `+1` for the window), so a target's
   texture holds its rows bottom first, as on GL. Sampling, read-back and
   the shell's flips are the same on both backends; `read_texture` returns
   the texels in that order.
2. **Shaders.** The three GLSL programs are ported to HLSL in
   `crates/draw-gfx/shaders/`: `vertex.vs.hlsl`, `plain.ps.hlsl` and
   `feathered.ps.hlsl`. The suffix names the profile (`vs_4_0`, `ps_4_0`:
   feature level 10_0). `fxc /nologo /O3 /T <profile> /E main` compiles each
   to `<name>.dxbc`, checked in next to it and embedded with
   `include_bytes!`. `hlsl_bytecode_matches_the_sources` (Windows job)
   compiles them again and fails when the bytes differ.
3. **Bytecode from CI.** The Windows job runs that test first, on its own,
   and uploads what `fxc` wrote (`target/tmp/dxbc`) as the artifact `dxbc`
   even when it fails. A machine without `fxc` checks new bytecode in with
   `gh run download <run> -n dxbc -D crates/draw-gfx/shaders`.
4. **Parity.** Scenes rendered by `GlGpu` (Mesa, llvmpipe in CI) are the
   goldens, raw RGBA files in `crates/draw-gfx/tests/goldens/`;
   `DRAW_UPDATE_SNAPSHOTS=1` rewrites them. `D3d11Gpu` on WARP must match
   every channel of every pixel within **3** (of 255). The GL test checks
   the same goldens with the same tolerance, so a GL change that moves a
   pixel fails on Linux first.
5. **Devices.** `D3d11Gpu::new` tries a hardware device, then WARP; WARP
   alone when asked. Feature levels 11_0, 10_1, 10_0. The debug layer is
   asked for in tests; when Windows lacks it (the "Graphics Tools" optional
   feature) the device is made without it and
   `D3d11Gpu::debug_layer` says so. The Windows job tries to add Graphics
   Tools and goes on if it cannot.
6. **The window.** `D3d11Gpu::for_window` makes a flip-model swap chain
   (`FLIP_DISCARD`, two RGBA8 buffers, `SetMaximumFrameLatency(1)`) with the
   frame-latency waitable object. Without a window the "window" of
   `BeginPass { target: None }` is an off-screen image of the window size,
   which `read_window` reads like a target. `Win32Platform` takes a
   duplicate of the frame-latency handle (`set_frame_latency_handle`) and
   `next_frame` waits on it, at most one second, instead of its 16 ms
   timer: at most one frame is queued.
7. **MSAA.** A target with `samples > 1` draws into a multisampled texture
   resolved with `ResolveSubresource` at `EndPass`; a pass that keeps the
   contents first draws the resolved texture back into it, as GL blits it.

## Alternatives considered

- **Direct3D's row order, flipped by the shell** — every place that samples
  or reads a target would need to know the backend.
- **Flip the rows in `read_texture` only** — sampling a target in a later
  pass would still be upside down.
- **A runtime shader compiler (`d3dcompiler_47.dll`)** — refused by
  ADR-T187-1: a DLL-planting hole and a compile at start-up.
- **DXC to DXIL** — needs shader model 6 and Direct3D 12.
- **PNG goldens** — would need an encoder in a test of `draw-gfx`; raw
  bytes are enough for 32×32 images.

## Consequences

- The renderer stays backend-blind; the PNG export and the selection image
  work on Windows unchanged.
- A shader change takes one CI round to get its bytecode.
- The tolerance hides differences under 3/255; a larger one is a bug in
  one of the two backends.

## Rollback plan

Revert the T189 commits; the GL backend does not depend on any of this.
