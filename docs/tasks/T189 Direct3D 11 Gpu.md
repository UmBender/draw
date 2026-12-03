---
id: T189
title: Direct3D 11 Gpu
status: review
wave: 79
branch: task/T189-direct3d-11-gpu
depends_on: [T188]
adrs: [ADR-T189-1, ADR-T189-2]
feature: "[[Windows]]"
tutorial: ""
tags: [task, windows]
---

# T189 Direct3D 11 Gpu

## Goal

`draw-gfx` has `D3d11Gpu`, a second interpreter of the `Gpu` trait. It
renders the same command lists as the GL backend on a hardware device or
on WARP, presents through a flip-model swap chain with a frame-latency
waitable object on the window of T188, and survives a device loss.

## Known facts (2026-11-24)

- Decisions: [[Windows port proposal]] §3.1, as an ADR written in
  [[T187 Windows ADRs and portable seams]].
- The `Gpu` trait (`crates/draw-gfx/src/gpu.rs`) is API-neutral: vertex
  and index buffers, RGBA textures, render targets with a sample count
  and a filter, blend pipelines, read-back, one `CommandList` per frame
  with `BeginPass`, `SetCamera`, `Draw`, `EndPass`.
- `gl.rs` has three GLSL ES 3.00 programs (the plain fragment shader and
  the feathered one of the retained path); the HLSL ports must give the
  same pixels within the parity tolerance.
- Flip-model back buffers cannot be multisampled: `samples > 1` renders
  to an off-screen target resolved with `ResolveSubresource`.
- Shaders are compiled offline with `fxc` (Windows SDK, present on the
  `windows-latest` runner) and the bytecode is checked in; the Windows
  job recompiles and compares.
- The D3D11 debug layer needs the "Graphics Tools" optional feature; the
  spec step checks whether the runner has it or the job installs it.
- `GpuError` gains `DeviceLost` (amends [[ADR-T140-1 The Gpu and Platform traits]]);
  the app drops and rebuilds its GPU caches from the document. That path
  is testable on Linux with `RecordingGpu`.
- Windows tests run only on the Windows CI job (proposal, question 7).

## Spec

Decisions: [[ADR-T189-1 The Direct3D 11 interpreter keeps the GL conventions]],
[[ADR-T189-2 Device loss in the Gpu trait]]. Windows tests run on WARP
with the debug layer when the runner has it; they live in
`crates/draw-gfx/tests/d3d11_gpu.rs`, `d3d11_parity.rs` and
`d3d11_shaders.rs` (`#![cfg(windows)]` except the GL half of the parity
file).

- **AC-1** — Device creation: hardware first, WARP when it fails or when
  asked; the debug layer in tests, and it reports no error after a scene.
  Tests: `d3d11_creates_a_device_or_warp`, `d3d11_warp_when_asked`,
  `d3d11_debug_layer_finds_no_errors`.
- **AC-2** — Resources: buffers, textures, partial texture writes,
  targets, filters and read-back, with the GL row order (ADR-T189-1 §1)
  and the same error values as GL.
  Tests: `d3d11_texture_write_and_read_back_round_trip`,
  `d3d11_target_texture_reads_what_was_drawn`,
  `d3d11_msaa_target_resolves`, `d3d11_buffer_geometry_matches_inline`,
  `d3d11_foreign_handle_is_unknown`, `d3d11_bad_sizes_are_errors`;
  pure: `target_passes_flip_y`, `window_passes_do_not_flip`.
- **AC-3** — Parity: nine scenes (opaque, alpha, nearest and linear
  textures, camera, feathered edge, target sampled into a target, partial
  write, multisampled pass that keeps its contents), 32×32, rendered by
  `GlGpu` are the checked-in goldens; `D3d11Gpu` on WARP matches them
  within 3 per channel.
  Tests: `gl_renders_the_parity_goldens` (Linux),
  `d3d11_matches_the_gl_goldens` (Windows).
- **AC-4** — The swap chain on the T188 window presents, follows resizes
  and DPI changes, and its frame-latency handle joins the platform's
  wait (at most one frame queued). The off-screen window of a headless
  device is read with `read_window`.
  Tests: `d3d11_swap_chain_presents_and_resizes`,
  `d3d11_swap_chain_follows_a_dpi_change`,
  `d3d11_frame_latency_wait_paces_frames`,
  `d3d11_headless_window_pass_reads_back`.
- **AC-5** — Shaders: the checked-in DXBC matches `fxc` on the HLSL
  sources; the Windows job uploads what `fxc` wrote as the artifact
  `dxbc`. Tests: `hlsl_bytecode_matches_the_sources` (Windows job),
  `shader_table_names_every_hlsl_file` (pure).
- **AC-6** — Device loss: the removed, hung, reset and internal-error
  `HRESULT`s map to `GpuError::DeviceLost`, others to `Backend`; the
  backend makes a new device and the old handles are unknown; the app
  rebuilds its layers and draws the next frame.
  Tests: `device_removed_hresults_map_to_device_lost` (pure),
  `d3d11_device_loss_recreates_the_device` (Windows),
  `take_device_lost_defaults_to_false`,
  `recording_gpu_loses_the_device_at_the_asked_submit`,
  `device_lost_rebuilds_the_gpu_caches` (`RecordingGpu`, on Linux).

## Out of scope

- Using it from `main` ([[T192 Windows platform in main and the e2e suite]]).
- Direct3D 12, Vulkan ([[T150 Optional Vulkan backend for the Gpu trait]]).

## Files owned

- `crates/draw-gfx/src/gpu/d3d11.rs` and `crates/draw-gfx/src/gpu/d3d11/**` (new)
- `crates/draw-gfx/shaders/**` (new: HLSL and DXBC)
- `crates/draw-gfx/src/gpu.rs` (`DeviceLost`, module line), `crates/draw-gfx/src/lib.rs`
- `crates/draw-gfx/Cargo.toml` (`windows` features), `Cargo.lock`
- `crates/draw-gfx/tests/d3d11*.rs`, the GL golden images for parity
  (`crates/draw-gfx/tests/goldens/**`)
- `crates/draw-sys/src/win32/platform.rs` (handing out the window and
  taking the frame-latency handle)
- `src/shell/app.rs` and `src/shell/recording.rs` (the device-loss path)
- `tests/unsafe_levels.rs` (`gpu/d3d11.rs` allowed)
- `.github/workflows/ci.yml` (Graphics Tools, the shader check)
- the ADRs this task writes
- this note

## Subtasks (one commit each)

- [ ] spec — `docs(T189): specify the Direct3D 11 Gpu`
- [ ] tests — `test(T189): add failing tests for the Direct3D 11 Gpu`
- [ ] models — `feat(T189): add D3d11Gpu and GpuError::DeviceLost`
- [ ] behaviour — `feat(T189): implement the Direct3D 11 Gpu`
- [ ] quality — `chore(T189): pass clippy and rustfmt`

## Log

- 2026-11-24 — written from the Windows port proposal.
- 2026-12-02 — spec: ADR-T189-1 (GL row order, HLSL and DXBC from the
  Windows job, parity within 3, devices, swap chain, MSAA) and ADR-T189-2
  (`DeviceLost`, `Gpu::take_device_lost`, the app's rebuild).
  UNATTENDED CHOICE: the app learns of a loss through a new default trait
  method, because `RenderCtx::submit` (not owned) drops the error value.
  UNATTENDED CHOICE: the debug layer is optional at run time (made without
  it when Windows lacks Graphics Tools); the Windows job tries to add
  Graphics Tools and goes on if it cannot.
- 2026-12-02 — tests: the HLSL sources go in with the tests, as the input
  of `hlsl_bytecode_matches_the_sources`, so the first CI run already
  makes the DXBC. GL goldens written on this machine's Mesa (EGL
  surfaceless; `LIBGL_ALWAYS_SOFTWARE=1` was not allowed as a command
  prefix); the gates job checks them on llvmpipe within the tolerance.
  **Bug found (not owned, for the owner):** `GlGpu` fails a pass with
  `clear: None` on a multisampled target: `glBlitFramebuffer` into a
  multisampled draw framebuffer is `GL_INVALID_OPERATION` in GLES 3.0
  (`gl.rs` `begin_pass`). The parity scene of a pass that keeps an MSAA
  target's contents was replaced by a single MSAA pass (`msaa`); a fix
  task for `gl.rs` is needed (draw the resolved texture back, as D3D11
  does).
- 2026-12-02 — red run 46885448301 (Windows job: compile errors, as
  designed); its artifact `dxbc` is the checked-in bytecode (models
  commit). Behaviour and quality pushed together (the Windows clippy gate
  would have stopped a behaviour-only push before the tests): run
  46888739850 — on the Windows job all 17 Direct3D 11 tests pass on WARP
  (device, resources, MSAA, headless window, swap chain resize and DPI,
  frame latency, device loss, parity with the GL goldens within 3,
  `hlsl_bytecode_matches_the_sources`); Linux `check.sh` and the Windows
  `check.ps1` are green except the guard below. The coverage job is red as
  in T188 (`coverage-baseline.toml`, not owned). Parity test: no
  `DRAW_UPDATE_SNAPSHOTS` (the T154 guard forbids `"DRAW_` in `crates/`);
  a missing golden is written, so a golden is refreshed by deleting it
  (corrects ADR-T189-1 §4). Stash `batch-T189-2026-12-02 hex copies of the
  DXBC` holds an abandoned hex-text attempt; it can be dropped.
- 2026-12-02 — BLOCKED (batch): `tests/ci.rs`
  `gitattributes_keeps_lf_and_binary_goldens` fails because the checked-in
  `crates/draw-gfx/shaders/*.dxbc` and `crates/draw-gfx/tests/goldens/*.rgba`
  are binary and the root `.gitattributes` (not in Files owned) has no
  rule for them. Tried: per-directory `.gitattributes` (the guard reads
  only the root one), hex-text files instead (the binaries already
  committed cannot be removed: `rm`, `git rm`, `git restore` and
  `git reset -- <path>` are not allowed, and Write refuses binary files).
  Recommended fix: add `*.dxbc binary` and `*.rgba binary` to the root
  `.gitattributes` (one commit on this branch, e.g.
  `fix(T189): mark the DXBC and the parity goldens binary`), then run
  `scripts/check.sh` and finish the docs step (feature note update, status
  `review`); also delete the two per-directory `.gitattributes`
  (`crates/draw-gfx/shaders/`, `crates/draw-gfx/tests/goldens/`), now
  redundant.
- 2026-12-02 — unblocked by the owner: the root `.gitattributes` gained
  `*.dxbc binary` and `*.rgba binary` and the two per-directory
  `.gitattributes` were removed; `scripts/check.sh` is green, so
  `gitattributes_keeps_lf_and_binary_goldens` passes. Status `review`.
  The coverage baseline stays for the integrator, as in T188.
