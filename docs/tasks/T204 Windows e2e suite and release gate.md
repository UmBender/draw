---
id: T204
title: Windows e2e suite and release gate
status: review
wave: 83
branch: task/T204-windows-e2e-suite-and-release-gate
depends_on: [T203]
adrs: [ADR-T204-1, ADR-T204-2]
feature: "[[Windows]]"
tutorial: ""
tags: [task, windows]
---

# T204 Windows e2e suite and release gate

## Goal

The end-to-end suite passes on the Windows CI job against `draw.exe`, and
`scripts/release.sh` refuses a tag whose Windows job did not pass.

## Known facts (2026-11-24)

- Decisions: [[Windows port proposal]] §3.9 and §4.
- The e2e suite of [[T75 End-to-end test suite]] drives the app in a
  headless sway and takes screenshots with `grim`. On Windows the
  harness drives `draw.exe` with `SendInput` and reads snapshots and
  pixels through the app's own e2e hooks (`--e2e-dump`, `--e2e-idle`
  and a new frame read-back hook). Same case folders, per-backend pixel
  goldens where D3D11 and GL differ.
- The release gate of [[T129 Release gate with end-to-end on X11 and Wayland]]
  adds the Windows job's result for the tagged commit.
- Windows tests run only on the Windows CI job (proposal, question 7).

## Spec

Design: [[ADR-T204-1 Windows e2e through a PowerShell input server and a frame read-back]],
with the read-back of [[ADR-T204-2 Frame read-back through the Gpu trait]].
Tests marked *all* run on Linux too; *win* run only in the Windows CI job.

- **AC-1** — The e2e cases pass on Windows against `draw.exe`, each
  `draw.exe` killed after `CASE_LIMIT` (the case then fails). Test (*win*):
  `e2e_windows_every_case` in `tests/e2e_windows.rs`, `#[ignore]`d and
  refusing to start unless `DRAW_E2E_WINDOWS=1` (set by
  `scripts/e2e.ps1`); test (*all*): `e2e_windows_refuses_outside_its_script`
  (the check function `require_script(value: Option<&str>) -> Result<(), String>`).
- **AC-2** — The frame read-back hook (`src/shell/diag/e2e.rs`). Tests
  (*all*, unit):
  - `encode_ppm_flips_bottom_up_rows_and_drops_alpha` — a 2×2 bottom-up
    RGBA frame gives `P6\n2 2\n255\n` and the top row first, RGB only;
  - `encode_ppm_short_buffer_is_none` — fewer than `w*h*4` bytes → `None`;
  - `frame_file_is_the_idle_path_with_ppm` — `run/idle` → `run/idle.ppm`;
  - `hooks_with_read_back_write_the_frame_before_idle` — with the
    read-back on and a fake reader, the PPM exists when the idle count is
    written;
  - `hooks_without_read_back_write_no_frame` — `from_files` off Windows
    never calls the reader and writes no PPM;
  - `gpu_without_window_read_back_says_so` (`src/shell/recording.rs`) —
    the provided `Gpu::read_window_image` is an `Err` (ADR-T204-2).
- **AC-3** — The harness turns case `input` lines into input-server
  lines (`tests/e2e_windows.rs`, *all*):
  - `vk_of_letters_digits_and_named_keys` — `a`→`0x41`, `9`→`0x39`,
    `Return`→`0x0D`, `Escape`→`0x1B`, `F2`→`0x71`, `ctrl`→`0x11`,
    `shift`→`0x10`, `alt`→`0x12`, `Delete`→`0x2E`, unknown → `None`;
  - `translate_chord_presses_in_order_and_releases_in_reverse`;
  - `translate_click_is_move_down_up` and
    `translate_drag_interpolates_the_moves` (`DRAG_SEGMENTS` moves);
  - `translate_wheel_is_signed_notches` (`up` → `wheel 1`);
  - `translate_text_and_resize_pass_through`;
  - `parse_reports_an_unknown_directive_with_its_line`;
  - `case_with_sigint_or_end_keyboard_is_skipped`;
  - `golden_prefers_the_d3d11_file` — `expected.d3d11.ppm` if present,
    else `expected.ppm`;
  - `decode_ppm_reads_what_encode_ppm_writes` (P6, 8-bit).
- **AC-4** — A hung `draw.exe` is killed, not waited for. Test (*all*):
  `wait_with_limit_kills_a_hung_child` (a child sleeping 30 s, limit
  200 ms → `Err` mentioning the limit, child reaped).
- **AC-5** — CI runs the suite. Test (*all*, `tests/ci.rs`):
  `ci_windows_job_runs_the_e2e_script` — the `windows` job runs
  `scripts/e2e.ps1` with its own `timeout-minutes` and uploads
  `target/e2e` with `if: failure()`.
- **AC-6** — `scripts/release.sh` refuses a tag whose Windows job did not
  pass. `release.sh --windows-job <commit>` asks `gh run list` for the
  `ci.yml` run of the commit and `gh run view` for the conclusion of the
  job named `windows (stable)`; only `success` passes. The release runs it
  as its first step `windows`. Tests (`tests/ci.rs`, *unix*, a fake `gh`
  first on `PATH`):
  - `release_requires_the_windows_job` — `failure`, `cancelled`, an
    empty conclusion (in progress) and a missing job all exit non-zero
    and name the job;
  - `release_accepts_a_green_windows_job` — `success` exits 0;
  - `release_lists_the_windows_step_first` — the dry run prints
    `==> windows` before `==> check`.

Types and signatures (models step):

- `src/shell/diag/e2e.rs`: `pub struct Frame { pub width: u32, pub height: u32, pub rgba: Vec<u8>, pub bottom_up: bool }`;
  `pub fn encode_ppm(frame: &Frame) -> Option<Vec<u8>>`;
  `pub fn frame_file(idle: &Path) -> PathBuf`;
  `Hooks::with_read_back(self) -> Self` (turns it on; `from_files` does
  it only under `cfg(windows)`);
  `Hooks::frame_presented_reading(&mut self, settled: bool, snapshot: impl FnOnce() -> String, read: impl FnOnce() -> Option<Frame>) -> bool`
  (ADR-T204-2; replaces the `ReadBack` of the first models step).
- `crates/draw-gfx/src/gpu.rs`: `pub struct WindowImage { pub width: u32, pub height: u32, pub rgba: Vec<u8> }`;
  provided `Gpu::read_window_image(&mut self) -> Result<WindowImage, GpuError>`
  (default `Err`), overridden by `D3d11Gpu`.
- `tests/e2e_windows.rs`: `enum Directive`, `struct Case { steps, ending, screenshot, skip: Option<String> }`,
  `fn parse_input(text: &str) -> Result<Case, String>`,
  `fn vk_of(keysym: &str) -> Option<u16>`,
  `fn translate(step: &Directive) -> Result<Vec<String>, String>`,
  `fn golden(source: &Path, name: &str) -> PathBuf`,
  `fn decode_ppm(bytes: &[u8]) -> Result<Image, String>`,
  `fn wait_with_limit(child: &mut Child, limit: Duration) -> Result<ExitStatus, String>`,
  `fn require_script(value: Option<&str>) -> Result<(), String>`,
  `const CASE_LIMIT: Duration` (120 s), `const DRAG_SEGMENTS: u32 = 4`.
  The Windows-only driver (`Server`, `run_case`) is `#[cfg(windows)]`.
- `scripts/e2e.ps1`: no argument builds and runs
  `cargo test --test e2e_windows -- --ignored` with `DRAW_E2E_WINDOWS=1`;
  `-Serve` is the input server of the ADR.


## Out of scope

- `main`, console, manifest, preflight ([[T192 Windows platform in main and the e2e suite]]).
- Clean exit and crash dump ([[T203 Windows clean exit and crash dump]]).
- Installer and signing ([[T193 Windows installer, signing and packages]]).

## Files owned

- `src/shell/diag/e2e.rs` (the frame read-back hook)
- `crates/draw-gfx/src/gpu.rs`, `crates/draw-gfx/src/gpu/d3d11.rs`
  (`Gpu::read_window_image`, ADR-T204-2), `src/shell/recording.rs` (its test)
- `src/shell/app.rs` (only the reader `answer_sync` passes, ADR-T204-2)
- `tests/e2e_windows.rs` (new), `tests/common/**`, `tests/e2e/**`
  (per-backend goldens), `tests/ci.rs`
- `scripts/e2e.ps1` (new), `scripts/release.sh`,
  `.github/workflows/ci.yml`, `.github/workflows/nightly.yml`
- `docs/features/End-to-end tests.md` (the Windows harness)
- the ADRs this task writes
- this note

## Subtasks (one commit each)

- [x] spec — `docs(T204): specify the Windows e2e suite and release gate`
- [x] tests — `test(T204): add failing tests for the Windows e2e suite`
- [x] models — `feat(T204): add the Windows e2e harness types`
- [x] behaviour — `feat(T204): run the e2e suite on Windows and gate the release`
- [x] quality — `chore(T204): pass clippy and rustfmt`
- [x] docs — `docs(T204): document the Windows harness`

## Log

- 2026-12-02 — split out of T192 (batch size gate): its e2e suite and release gate.
- 2026-12-10 — spec (batch): branch from `task/T203-windows-clean-exit-and-crash-dump`;
  design in ADR-T204-1 (PowerShell input server, frame read-back derived
  from `--e2e-idle` so `options.rs`/`app.rs` stay untouched, `.d3d11.`
  goldens, skipped `sigint`/`end-keyboard` cases, `gh` release gate).
  UNATTENDED CHOICE: the release tests go in `tests/ci.rs` (owned), not
  beside the T129 ones in `tests/e2e.rs` (not owned); `nightly.yml` is
  left as it is (no Windows job there). Windows pixel goldens are made
  in CI from the uploaded `target/e2e`.
  Next: tests step (push after it and read the Windows job).
- 2026-12-10 — tests (batch): red by design (`tests/e2e_windows.rs` and the
  `e2e.rs` unit tests do not compile yet; the 4 new `tests/ci.rs` tests
  fail). Names the models step must give, pinned by the tests:
  `Directive::{Key(String), Chord(Vec<String>), Text(String), Click(i32, i32),
  Drag { from: (i32, i32), to: (i32, i32), segments: u32 }, Wheel(i32),
  Resize(u32, u32)}` (+ variants for the other `input` directives, `PartialEq`,
  `Debug`); `struct Image { width: u32, height: u32, rgb: Vec<u8> }`
  (`PartialEq`, `Debug`); `fn run_every_case() -> Result<(), String>`
  (drives the suite on Windows, `Err` elsewhere); `Case: Debug`.
  UNATTENDED CHOICE: server key lines use decimal codes (`key down 90`);
  `require_script` errors name `DRAW_E2E_WINDOWS` and `scripts/e2e.ps1`;
  `wait_with_limit` errors contain the limit as `{limit:?}` (`200ms`);
  `decode_ppm` refuses `P3`, short data and a maxval other than 255;
  added `wait_with_limit_returns_the_status_of_a_quick_child` (AC-4).
  The release tests use a fake `gh` that ignores `--jq`/`--json`: it
  prints `42` for `run list` and the conclusion line for `run view`, so
  `release.sh` must read the run id and the conclusion as plain stdout,
  call `gh run view 42 …` and name `windows (stable)` on stderr when it
  refuses. The `windows` job already has a job-level `timeout-minutes: 60`;
  the e2e step needs its own `timeout-minutes` (fit it inside the job's).
- 2026-12-10 — models (batch): `Frame`, `ReadBack`, `encode_ppm`,
  `frame_file`, `Hooks::with_read_back` (field `read_back`) in `e2e.rs`;
  the harness types and signatures in `tests/e2e_windows.rs`, all bodies
  `todo!()`. `Case` also keeps `scene`, `recover`, `sections`, `export`
  (as in `tests/e2e.rs`); `Ending` has only `Close` (sigint cases are
  skipped); `Directive` adds `Clipboard`, `Hold`, `Move`, `Press(Button)`,
  `Release(Button)`, `Checkpoint`. Compiles; tests red. Dead-code warnings
  go away with the behaviour step. Next: behaviour (`from_files` read-back
  under `cfg(windows)`, `scripts/e2e.ps1`, `ci.yml`, `release.sh`).
- 2026-12-10 — behaviour (batch): done, AC tests green on Linux; also
  `ci.yml` e2e step and `release.sh --windows-job`; `tests/ci.rs` lists
  `powershell`/`cmd` as runner programs. Next: quality (dead-code
  warnings off Windows in `tests/e2e_windows.rs`). Earlier notes —
  `e2e.rs` read-back (read in `frame_presented`, written in `after_swap`),
  `tests/e2e_windows.rs` bodies and Windows driver, `scripts/e2e.ps1`.
  UNATTENDED CHOICE: cases with `scene`, `recover` or `export` are skipped
  and listed on Windows (Linux-only start states/export check); `hold`
  sends a server `sleep <ms>` line. Left: `ci.yml` e2e step, `release.sh
  --windows-job` + first step `windows`, run the tests, commit.
- 2026-12-10 — BLOCKED (batch): quality step. `scripts/check.sh` is red at
  the `clippy-windows` gate: `read_screen` in `src/shell/diag/e2e.rs:99`
  calls `macroquad::texture::get_screen_data()`, but the project has no
  `macroquad` (it renders through `draw-gfx`). The real read-back is
  `D3d11…::read_window(&mut self)` (`crates/draw-gfx/src/gpu/d3d11.rs:1080`,
  rows from the top), which needs the live device; the spec'd
  `ReadBack = fn() -> Option<Frame>` cannot reach it without a global, and
  passing a reader in means changing the renderer/`src/shell/app.rs` call of
  the hooks, outside *Files owned* (and against ADR-T204-1's "app.rs stays
  untouched"). The fmt and Linux clippy fixes are done and kept in
  `git stash` `batch-T204-2026-12-10 quality: fmt + clippy fixes` (`as_chunks`
  in `encode_ppm`, merged `package_of_test_program` arms, collapsed `if let`
  in `vk_of`, method path in a test, `#[expect(unnecessary_wraps)]` on the
  `fake_frame` test helper). Recommended fix (owner): a new ADR letting
  `ReadBack` take the frame from the renderer (e.g. `frame_presented` gets a
  `read: impl FnOnce() -> Option<Frame>` from the caller, which calls
  `read_window` on Windows) and adding the renderer/`app.rs` call site to
  *Files owned*; then `git stash pop` and finish the quality step.
- 2026-12-10 — unblocked (owner): ADR-T204-2 — `Gpu::read_window_image`
  (provided, `Err` by default, D3D11 overrides), the hooks take the reader
  from `answer_sync` in `app.rs`; *Files owned* widened. Stash popped.
  Next: tests for the new API, the read-back, then the quality step.
- 2026-12-10 — read-back (owner): `Gpu::read_window_image` (D3D11 overrides
  it; its private `WindowImage` kept, the public one imported as
  `ReadImage`), `answer_sync` passes the reader. Quality: the stashed
  fmt/clippy fixes plus `as_chunks` and an exhaustive `Directive` match in
  the Windows-only harness. All gates green: fmt, clippy, clippy-windows,
  tests (3107 passed), compile-fail, docs. Next: docs step.
- 2026-12-10 — docs (owner): Windows section in [[End-to-end tests]].
  Task at review. Owner checks: push and read the `windows (stable)` job
  (first run of the suite and of `read_window_image` on a real device);
  make the `.d3d11.` goldens from the uploaded `target/e2e`.
