---
id: T218
title: Present the frames on Windows
status: done
wave: 93
branch: task/T218-present-frames-on-windows
depends_on: []
adrs: ["[[ADR-T218-1 The frame loop presents through the Gpu trait]]"]
feature: "[[Windows]]"
tutorial: ""
tags: [task, windows, rendering]
---

# T218 Present the frames on Windows

## Goal

`draw.exe` shows what it draws: every drawn frame reaches the window, the picture follows the window's size, and the frames are paced by the swap chain.

## Known facts (2026-12-16)

- The window is blank on Windows. Found by T214: 8 of its 14 cases that run fail on pixels, https://github.com/UmBender/draw/actions/runs/49726896599 (*Log* of T214, on its branch).
- `D3d11Gpu::present`, `set_window_size` and `frame_latency_handle`, and `Win32Platform::set_frame_latency_handle`, exist and are tested in `crates/draw-gfx/tests/d3d11_gpu.rs`. The app calls none of them.
- On Linux the platform swaps the buffers in `next_frame`, and `SizedGpu` (`src/shell/gpu_native.rs`) passes the window size on.
- With a latency handle, `Win32Platform::next_frame` waits up to one second when nothing was presented since the last wait. So a turn that presents nothing must not wait on the handle.
- `CachedFrame::present` returns `None` both when it skips the frame and when it only blits an unchanged layer. Its result does not say whether the window was drawn.
- A device loss makes a new swap chain, so the old latency handle is no longer the right one.

## Spec

Design (ADR-T218-1): three methods with defaults that do nothing, so the Linux code does not change.

- `Gpu::resize_window(&mut self, size: (u32, u32)) -> Result<(), GpuError>`, default `Ok(())`.
- `Gpu::present(&mut self) -> Result<(), GpuError>`, default `Ok(())`.
- `Gpu::frame_latency_handle(&self) -> Option<usize>`, default `None`.
- `Platform::pace_frames(&mut self, handle: Option<usize>)`, default does nothing; `Win32Platform` sets its latency handle, and on an error says so on stderr and keeps its timer.

`D3d11Gpu` forwards the three `Gpu` methods to the ones it has. `app::run` calls `pace_frames` before the loop and after a device loss, `resize_window` each turn before drawing, and `present` after drawing and before `next_frame`.

Acceptance criteria:

- **AC-1** — A turn that drew to the window presents exactly once, after its last submit and before `next_frame`, so also before `Hooks::after_swap`. *Test:* `src/shell/app.rs` `run_presents_each_drawn_frame_before_the_wait`.
- **AC-2** — A paused or skipped turn presents nothing and does not wait on the latency handle, also with the end-to-end hooks on. *Tests:* `src/shell/app.rs` `run_presents_nothing_when_idle_or_paused`; `crates/draw-sys/tests/` or `crates/draw-gfx/tests/d3d11_gpu.rs` `win32_turn_without_present_does_not_block` (Windows).
- **AC-3** — The swap chain gets the window's size in physical pixels before the frame is drawn; a zero size (minimized) is not passed on. *Test:* `src/shell/app.rs` `run_resizes_the_window_target_before_drawing`.
- **AC-4** — The platform gets the latency handle before the first frame, and the new one after a device loss. *Test:* `src/shell/app.rs` `run_paces_frames_and_again_after_a_device_loss`.
- **AC-5** — A failed `present` or `resize_window` is logged and does not end the app; a device loss goes through `rebuild_after_device_loss`. *Test:* `src/shell/app.rs` `run_survives_a_failed_present`.
- **AC-6** — On Windows the real `draw.exe` presents: the log has one line for the first presented frame. *Test:* `tests/windows_process.rs` `draw_exe_presents_a_frame`.
- **AC-7** — `scripts/check.sh` is green, and so is the `windows (stable)` job of a CI run on the last code commit, with its URL in the *Log*.

## Out of scope

- Comparing the pixels of the window: T214, which resumes after this task.
- Presenting on Linux: the platforms keep swapping the buffers.
- The vsync mode and the number of buffers of the swap chain.

## Files owned

- `crates/draw-gfx/src/gpu.rs` (the trait), `crates/draw-gfx/src/gpu/d3d11.rs`
- `crates/draw-gfx/tests/d3d11_gpu.rs`
- `crates/draw-sys/src/platform.rs` (the trait), `crates/draw-sys/src/win32/platform.rs`
- `src/shell/app.rs` (the frame loop and its tests)
- `src/shell/recording.rs`
- `tests/windows_process.rs`
- `docs/features/Windows.md`
- `docs/decisions/ADR-T218-1 The frame loop presents through the Gpu trait.md`
- this note

## Subtasks (one commit each)

- [x] spec — `docs(T218): specify presenting the frames on Windows`
- [x] tests — `test(T218): pin present, resize and pacing in the frame loop`
- [x] models — `feat(T218): add present, resize and pacing to the traits`
- [x] behaviour — `fix(T218): present the frames on Windows`
- [x] quality — `chore(T218): pass clippy and rustfmt`
- [x] docs — `docs(T218): describe how frames reach the window on Windows`

## Log

- 2026-12-16 — written from the blocker of T214. The cause was read from the code; the fix has not been tried.
- 2026-12-16 — tests written; they do not compile until the models step adds the four trait methods. With temporary defaults the five `run_*` tests of AC-1 to AC-5 failed on their asserts and the tests of the recording doubles passed; the two Windows tests were only type-checked, not run.
- 2026-12-16 — UNATTENDED CHOICE: a turn that presents nothing, or whose present failed, takes the latency handle away with `pace_frames(None)` before it waits; the next presented turn gives it back.
- 2026-12-16 — UNATTENDED CHOICE: the log line of AC-6 is `first frame presented`, level info, once per session.
- 2026-12-16 — UNATTENDED CHOICE: `RecordingGpu` keeps present and resize in their own list (`WindowCall`), because new `GpuCall` variants would break the exhaustive match in `tests/recorder.rs`, which this task does not own.
- 2026-12-16 — behaviour written: `Presenter` in `src/shell/app.rs`. `cargo test` is green on Linux; the Windows code compiles (`cargo check --target x86_64-pc-windows-msvc`) but has not run yet.
- 2026-12-16 — UNATTENDED CHOICE: the behaviour commit also corrects the last assert of `run_paces_frames_and_again_after_a_device_loss`. It took the second submit for the last one of the first frame, but that frame has dozens, so no loop could pace before the third. It now asks for the new handle before the first submit after the lost frame, and that the second turn draws. Owner: please review.
- 2026-12-16 — UNATTENDED CHOICE: a turn that loses the device before its present does not present, as the new device has no image yet; the next turn draws and presents. A failure that repeats every frame is logged once.
- 2026-12-16 — what is left: in the quality step, six clippy lints in `src/shell/app.rs` (four `similar_names`: `presenter` and `presented`, so rename it; `too_many_lines` in `run`; `struct_excessive_bools` in `CachedFrame`), then `scripts/check.sh`, push and the `windows (stable)` job of AC-7, the first run of the two Windows tests.
- 2026-12-16 — quality: the six lints are gone (`Presenter::recover` holds the device-loss branch of `run`) and `scripts/check.sh` is green. Left: push, the `windows (stable)` job with its URL here, then the docs step.
- 2026-12-16 — AC-7: CI run 1 of 8, on the last code commit `25b8671`: https://github.com/UmBender/draw/actions/runs/49751261991. `windows (stable)` is green in 4m14s, and `win32_turn_without_present_does_not_block` and `draw_exe_presents_a_frame` ran and passed there. Left: the docs step only.
- 2026-12-16 — the `coverage (ratchet)` job of that run is red because the `shell` coverage rose from 91.3 to 91.9. Integrator: raise it with `scripts/coverage.sh --update` when merging; `coverage-baseline.toml` is not a file of this task.
- 2026-12-16 — docs: [[Windows]] describes the present, resize and pacing. No tutorial: a fix of an existing feature, with nothing new to use. `scripts/check.sh` is green; no code changed since `25b8671`, so the CI run above stands. Left for the owner: open `draw.exe` on a real Windows machine, then draw, resize, minimize and restore.
- 2026-12-16 — integrated into `main`.
