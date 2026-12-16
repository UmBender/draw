---
id: T204
title: Windows e2e suite and release gate
status: done
wave: 83
branch: task/T204-windows-e2e-suite-and-release-gate
depends_on: [T203]
adrs: []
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

- **AC-1** — The e2e cases pass on Windows.
  - `--e2e-frame <path>` hook:
    - `src/shell/options.rs`: `E2eFiles` gains `pub frame: Option<PathBuf>`, parsed from `--e2e-frame <path>`; `src/main.rs` (`help_hides_the_test_flags`) includes `"--e2e-frame"`.
    - `src/shell/diag/e2e.rs`: `Hooks` stores `frame: Option<PathBuf>` and writes the settled frame as a binary PPM (`P6`) atomically to `frame` before writing `idle` when `frame_presented` is called.
    - `src/shell/app.rs`: `answer_sync` passes a frame read-back closure to `Hooks::frame_presented` that reads the rendered frame pixels from `CachedFrame` / `Gpu`.
    - Unit tests in `src/shell/diag/e2e.rs` (*all*): `frame_presented_writes_ppm_before_idle`, `from_files_with_frame_only_creates_hooks`; unit test in `src/shell/options.rs` (*all*): `e2e_frame_flag_sets_frame_path`.
  - Shared e2e helpers (`tests/common/e2e.rs`):
    - Extracts case parsing (`Case`, `Step`, `Ending`, `parse_input`), snapshot comparison (`select_sections`, `compare_snapshot`), image/PPM comparison (`Image`, `Tolerance`, `compare_images`, `hide_cursor_box`, `last_pointer`, `decode_png`), and backend golden resolution (`Backend::Wayland | Backend::X11 | Backend::D3d11`, `golden_path` preferring `<name>.<backend>.<ext>` before `<name>.<ext>`).
    - Unit tests in `tests/e2e_windows.rs` (*all*): `d3d11_golden_path_prefers_backend_file`, `d3d11_golden_path_falls_back_to_shared_file`, `step_to_simulated_translates_keys_and_pointer`.
  - Windows harness (`tests/e2e_windows.rs`):
    - `#[cfg(windows)] #[ignore] fn e2e_windows_every_case()` runs every case in `tests/e2e/` against `draw.exe` using `--e2e-dump`, `--e2e-idle`, `--e2e-clipboard`, and `--e2e-frame`, driving input via `draw_sys::win32::platform::send_simulated` (`process_window` for the `"draw"` window class) and enforcing per-step sync and exit timeouts.
    - `scripts/e2e.ps1` runs `cargo test --release --test e2e_windows e2e_windows_every_case -- --ignored --nocapture --test-threads=1` (with `--update` / `DRAW_UPDATE_SNAPSHOTS=1` and optional case filter).
    - `.github/workflows/nightly.yml` adds an `e2e-windows` job on `windows-latest` running `./scripts/e2e.ps1` and uploading `target/e2e/` on failure.
- **AC-2** — `scripts/release.sh` refuses a tag whose Windows job did not pass.
  - `scripts/release.sh` adds a `windows-ci` step before `package` that queries GitHub Actions (`gh run list` / `gh api`) for the current `HEAD` commit and fails unless the `windows` job of `.github/workflows/ci.yml` has `conclusion == "success"` (supporting `--dry-run` and `DRAW_RELEASE_FAIL=windows-ci`).
  - Tests in `tests/ci.rs` (*all*):
    - `release_requires_the_windows_job` — verifies `scripts/release.sh --dry-run` orders `windows-ci` before `package`, `DRAW_RELEASE_FAIL=windows-ci` stops before `package`, and with a stubbed `gh` on `PATH` `scripts/release.sh` refuses when the Windows job is missing/failed/pending and passes the gate when it succeeded.
    - `nightly_has_windows_e2e_job` — verifies `.github/workflows/nightly.yml` has an `e2e-windows` job on `windows-latest` running `./scripts/e2e.ps1`.

### Types and signatures

- `src/shell/options.rs`: `E2eFiles::frame: Option<PathBuf>`
- `src/shell/diag/e2e.rs`: `Hooks::frame_presented(&mut self, settled: bool, snapshot: impl FnOnce() -> String, frame: impl FnOnce() -> Option<(u32, u32, Vec<u8>)>) -> bool`
- `tests/common/e2e.rs`: `pub enum Backend { Wayland, X11, D3d11 }`, `pub fn golden_path(source: &Path, name: &str, backend: Backend) -> PathBuf`, `pub struct Image`, `pub struct Case`, `pub enum Step`, `pub enum Ending`, `pub fn parse_input(text: &str) -> Result<Case, String>`, `pub fn compare_snapshot(...) -> Result<(), String>`, `pub fn compare_images(...) -> Result<(), String>`


## Out of scope

- `main`, console, manifest, preflight ([[T192 Windows platform in main and the e2e suite]]).
- Clean exit and crash dump ([[T203 Windows clean exit and crash dump]]).
- Installer and signing ([[T193 Windows installer, signing and packages]]).

## Files owned

- `src/shell/diag/e2e.rs`, `src/shell/options.rs`, `src/shell/app.rs`, `src/main.rs` (the frame read-back hook `--e2e-frame` only)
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
- 2026-12-14 — BLOCKED (batch): implementing the frame read-back hook requires editing files outside *Files owned*: `src/shell/options.rs` (add `frame` to `E2eFiles` and parse `--e2e-frame`), `src/shell/app.rs` (read back the rendered frame and pass it to `e2e::Hooks` in `answer_sync`), and `src/main.rs` (add `--e2e-frame` to `help_hides_the_test_flags`). Recommended fix: add `src/shell/options.rs`, `src/shell/app.rs`, and `src/main.rs` to *Files owned* in `docs/tasks/T204 Windows e2e suite and release gate.md` (or widen *Policies* in `.batch/plan.md`).
- 2026-12-14 — owner: widened *Files owned* to include `src/shell/options.rs`, `src/shell/app.rs`, and `src/main.rs` (for the `--e2e-frame` read-back hook only).
- 2026-12-14 — UNATTENDED CHOICE: `--e2e-frame` writes binary PPM (`P6`) atomically before `--e2e-idle` (zero new dependencies, directly readable by `Image::parse_ppm`), `tests/e2e_windows.rs` drives `draw.exe` via `draw_sys::win32::platform::send_simulated` (already in `draw-sys` from T203), and `scripts/release.sh` checks the `windows` CI job for `HEAD` via `gh`.
- 2026-12-14 — docs: documented the Windows e2e harness, `--e2e-frame`, `scripts/e2e.ps1`, and per-backend goldens in `docs/features/End-to-end tests.md`; verified `scripts/check.sh` passes on Linux; set `status: review`.
- 2026-12-14 — integrated into `main`.
- 2026-12-15 — back to `review`: the Windows e2e job has never run and the release gate looks for the wrong job name. Done when [[T211 Release gate reads the right Windows job]] and [[T214 Windows end-to-end suite runs green]] are merged.
- 2026-12-16 — T211 and T214 are merged, and the Windows end-to-end job was green on the branch of T214 (https://github.com/UmBender/draw/actions/runs/49804393444); set to `done`.
