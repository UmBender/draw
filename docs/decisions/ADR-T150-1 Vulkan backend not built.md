---
id: ADR-T150-1
title: Vulkan backend not built
status: accepted
kind: decision
date: 2026-12-09
task: T150
builds_on: [ADR-T127-5]
amends: []
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr, 2.0, gpu]
---

# ADR-T150-1 Vulkan backend not built

## Context

[[ADR-T127-5 OpenGL ES 3.0 first, Vulkan optional]] allows a Vulkan backend
([[T150 Optional Vulkan backend for the Gpu trait]]) only if its condition
holds. The cutover to the own backend ([[T149 Cutover removing miniquad and macroquad]])
is done, so the condition can be judged. The owner decided on 2026-12-09
not to build it.

## Decision

We do not build the Vulkan backend. T150 is closed as not needed. OpenGL ES
3.0 (GLX where EGL is missing) stays the Linux `Gpu`.

### The condition

A new task may propose Vulkan only if one of these holds:

1. **Driver overhead is the ceiling** on the target.
2. **Frame pacing is the ceiling** on the target.
3. **The owner drops hardware without Vulkan.** This is an owner decision,
   not a measurement. It removes the reach argument and allows the question
   to be asked again.

### The measurements that trigger it

Taken on the target (the owner's i5-8250U with its UHD 620), with a release
build, the native backend and the scene of [[ADR-T24-5 Redraw budgets]]. The
result must repeat in a second run and be recorded in a task *Log*.

- **Driver overhead:** a frame misses a budget of [[ADR-T24-5 Redraw budgets]]
  or [[ADR-T26-2 Gesture frame budget]], and a CPU profile of those frames
  puts more than half of their time in the GL driver (Mesa and the kernel
  work it causes), not in draw's own code.
- **Frame pacing:** during continuous drawing, panning or zooming, more than
  1 % of frames miss a display refresh while their CPU time is within budget,
  and the cause is shown to be GL presentation (swap, buffering), not draw's
  platform layer or the compositor.

The `cpu` and `present` times of the [[Diagnostics log]] are where to start.
They cannot decide alone: `cpu` includes command submission, and `present`
includes the platform's wait for the next frame, so it is only an upper
bound. Neither times the GPU.

### What the repository shows today

No recorded measurement meets the condition.

| Source | Numbers | What it says about the condition |
|--------|---------|----------------------------------|
| T149 *Log*, `tests/perf.rs` | culling 297 µs, hit-test miss 394 µs, snap drag 970 µs, tessellate 10k glyphs 550 µs, autosave capture 1.9 ms | CPU work only; no driver or pacing time |
| T149 *Log*, `scripts/e2e.sh --backend all` | idle CPU check passes on Wayland and X11 | No cost at rest |
| [[T172 Retained renderer in the app]] *Log*, owner, Hyprland, 5 120 shapes | moved 0.56–1.89 ms, overlay 1.27–1.78 ms | Within the 2 ms budgets |
| Same entry, headless `GlGpu`, 1920×1080 | render time above the read-back baseline fell from 14.5 to 3.8 ms (zoom 1) and 29.5 to 10.6 ms (zoom 4) without window MSAA | The cost was our pipeline set-up, removed under OpenGL |
| [[2.0 baseline]] section 1 (macroquad backend) | full re-render median 7.1 ms, max 16.1 ms | Predates the own backend and the retained renderer |

One number is over budget: the T172 entry reports single frames of 50.8 and
75.4 ms when the zoom crosses a bucket. A bucket change drops every chunk
(`ChunkCache::set_zoom`), so that frame tessellates and uploads the whole
scene again. The cause is draw's own work, which a Vulkan backend would have
to do too. No measurement attributes it to the driver.

The T149 *Log* records no frame times on the native backend, although its
AC-3 asked for them. The condition is therefore **not shown**, which is
different from shown false. The task needs it to be shown before any code.

## Alternatives considered

- **Build it anyway** — much more `unsafe` code (device, swapchain,
  synchronisation, our own allocator) and a third backend to keep in step
  with OpenGL and [[ADR-T187-1 Direct3D 11 as the Windows Gpu|Direct3D 11]],
  with no measured gain.
- **Leave T150 open as `todo`** — it would stay on the board with nothing to
  act on. The condition lives here and does not need an open task.

## Consequences

- No Vulkan code, no new `unsafe`, no new system library.
- The `Gpu` trait keeps the shape that [[ADR-T140-1 The Gpu and Platform traits]]
  reviewed against Vulkan, so the option stays open.
- If the zoom-bucket frames need work, it belongs in the chunk cache, in its
  own task.

## Rollback plan

If a trigger above is met, or the owner drops hardware without Vulkan, write a
new task and an ADR that supersedes this one and cites the measurement. There
is no code to undo.
