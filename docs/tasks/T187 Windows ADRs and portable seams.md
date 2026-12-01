---
id: T187
title: Windows ADRs and portable seams
status: review
wave: 77
branch: task/T187-windows-adrs-and-portable-seams
depends_on: []
adrs: [ADR-T187-1, ADR-T187-2, ADR-T187-3, ADR-T187-4, ADR-T187-5, ADR-T187-6, ADR-T187-7]
feature: ""
tutorial: ""
tags: [task, windows]
---

# T187 Windows ADRs and portable seams

## Goal

The decisions of the [[Windows port proposal]] are accepted ADRs; the
workspace compiles for `x86_64-pc-windows-msvc`, its portable tests pass
on a Windows CI job, and `check.sh` lints the Windows target from Linux.
No window yet. Linux behaves exactly as before.

## Known facts (2026-11-24)

- The owner accepted the proposal on 2026-11-24 (§8a): Windows 10 1809
  or later, `x86_64`, saves and exports in `Documents\draw`, per-user
  MSI with the `.draw` association, signed releases, Windows on ARM
  later.
- Linux-only today (measured): `draw-sys` `wayland/`, `x11/`, `egl.rs`,
  `glx.rs`, `loader.rs`, `signal.rs`; `draw-gfx/src/gpu/gl.rs`;
  `src/shell/gpu_native.rs`; `run_wayland` and `run_x11` in `main.rs`;
  the `std::os::unix` use of `autosave.rs`; `preflight.rs`; tests that
  use `std::os::unix` or start sway and Xvfb (`tests/e2e.rs`,
  `crates/draw-sys/tests/wayland*.rs`, `x11*.rs`, `egl.rs`, `glx.rs`,
  `loader.rs`, among others).
- Seven sites read `HOME` or `XDG_STATE_HOME`: `app.rs` (save, PNG and
  SVG export, state), `crash.rs`, `diag/mod.rs`.
- The root crate is `#![forbid(unsafe_code)]`: the Known Folders call
  (`SHGetKnownFolderPath`) lives in `draw-sys`, behind a safe function.
- Git for Windows checks text out with CRLF by default: without a
  `.gitattributes`, the snapshot goldens and fixtures change on the
  Windows runner and the tests fail.
- **Owner step before the run**: `rustup target add x86_64-pc-windows-msvc`
  on the Linux machine, for the new clippy gate (an unattended session
  may not install toolchains).
- **Open question 7 of the proposal**: Windows tests run only in CI; this
  task's Windows job is proven by pushing the branch.

## Spec

ADRs (one per decision of the proposal's §3 and §6, all `accepted`: the
owner accepted the proposal on 2026-11-24):

- [[ADR-T187-1 Direct3D 11 as the Windows Gpu]] (§3.1, amends ADR-T140-1)
- [[ADR-T187-2 The windows crate on the Windows target only]] (§3.2,
  amends ADR-T127-3 and ADR-T132-1)
- [[ADR-T187-3 System DLLs linked and the DLL search path]] (§3.3)
- [[ADR-T187-4 A window thread on Windows]] (§3.4, exception to §7 of the
  2.0 proposal)
- [[ADR-T187-5 One paths module with Known Folders on Windows]] (§3.8,
  amends ADR-T47-1 and ADR-T94-1)
- [[ADR-T187-6 Linux-only scope of the Linux decisions]] (§6: ADR-T142-1,
  ADR-T145-1, ADR-T48-1, ADR-T27-1, ADR-T27-2, ADR-T77-1)
- [[ADR-T187-7 Windows gates from Linux and on a Windows CI job]] (§4: the
  Windows clippy, the CI job, `check.ps1`, `.gitattributes`)

Tests marked *(Windows)* are `#[cfg(windows)]` and run on the Windows CI
job only; tests marked *(Linux)* are `#[cfg(target_os = "linux")]`.

- **AC-1** — The workspace type-checks and lints for Windows from Linux:
  `check.sh` runs
  `cargo clippy --target x86_64-pc-windows-msvc --workspace --all-targets -- -D warnings`
  (gate `clippy-windows`), and says how to install the target when it is
  missing (then skips that gate, ADR-T187-7); the `gates` CI job installs
  the target. Tests (`tests/ci.rs`): `check_sh_lints_the_windows_target`,
  `check_sh_says_how_to_install_the_windows_target`,
  `ci_gates_job_installs_the_windows_target`.
- **AC-2** — `shell::paths` gives the state and files folders: on Linux
  exactly today's rules; on Windows `%LOCALAPPDATA%\draw` and
  `Documents\draw` from Known Folders.
  Tests: `linux_state_dir_follows_xdg_state_home_then_home` (Linux),
  `linux_files_dir_is_home` (Linux) in `src/shell/paths.rs`;
  `windows_dirs_come_from_known_folders` (Windows) in `paths.rs`;
  `known_folders_are_absolute_directories` (Windows) in
  `draw-sys/src/win32/folders.rs`.
- **AC-3** — No source outside `shell::paths` reads `HOME` or
  `XDG_STATE_HOME`. Test: `home_and_xdg_are_read_only_in_paths`
  (source guard in `paths.rs`).
- **AC-4** — The `windows` crate is a dependency of `draw-sys` and
  `draw-gfx` for the Windows target only, pinned with `=`; Linux builds do
  not compile it. Tests (`tests/deps.rs`):
  `windows_crate_only_on_the_windows_target`, and
  `reader_finds_every_dependency_table` learns the target of a table.
- **AC-5** — `.gitattributes` keeps LF on every text file and marks the
  binary goldens. Test: `gitattributes_keeps_lf_and_binary_goldens`
  (`tests/ci.rs`): `* text=auto eol=lf`, and every tracked file that is
  not UTF-8 text has a `binary` rule for its extension.
- **AC-6** — A `windows` job in `ci.yml` runs `scripts/check.ps1` (fmt,
  clippy, `cargo test --workspace --all-targets`, docs) on
  `windows-latest`; `scripts/check.ps1` runs the same gates as `check.sh`
  except the Linux-only ones (`clippy-windows`, `compile-fail`).
  Tests (`tests/ci.rs`): `ci_has_a_windows_job_with_the_gates`,
  `check_ps1_and_check_sh_run_the_same_gates`.
- **AC-7** — On Windows `draw --help`, `--version` and `--from-md` work;
  starting the app itself prints that the Windows window is not ready
  yet and exits with status 1 (until
  [[T192 Windows platform in main and the e2e suite]]).
  Tests: the existing `main.rs` and `tests/options.rs` tests, run by
  the Windows job; `windows_without_a_window_backend_exits_with_a_message`
  (Windows, `tests/ci.rs`).
- **AC-8** — Linux behaves exactly as before: every existing test passes
  on Linux; Linux-only tests carry `#![cfg(target_os = "linux")]`.

## Out of scope

- Window, GPU, input, clipboard, pen (T188–T191); `main` wiring and e2e
  (T192); packaging (T193).
- `--backend` values for Windows: T192.

## Files owned

- The ADRs this task writes
- `.gitattributes` (new)
- `crates/draw-sys/Cargo.toml`, `crates/draw-gfx/Cargo.toml`, `Cargo.lock`
- `crates/draw-sys/src/lib.rs` (the `cfg` of the module lines),
  `crates/draw-sys/src/win32/mod.rs` and `crates/draw-sys/src/win32/folders.rs` (new)
- `crates/draw-gfx/src/lib.rs`, `crates/draw-gfx/src/gpu.rs` (the `cfg` of the module lines)
- `src/main.rs`, `src/shell/mod.rs`, `src/shell/paths.rs` (new),
  `src/shell/app.rs`, `src/shell/crash.rs`, `src/shell/diag/mod.rs`,
  `src/shell/autosave.rs`, `src/shell/preflight.rs`,
  `src/shell/gpu_native.rs`, `src/shell/backend.rs` (`cfg` and path calls only)
- `tests/*.rs` and `crates/*/tests/*.rs` (`cfg` lines only), `tests/ci.rs`, `tests/deps.rs`
- `scripts/check.sh`, `scripts/check.ps1` (new), `.github/workflows/ci.yml`
- `docs/process/Quality Gates.md` (the Windows gates)
- this note

## Subtasks (one commit each)

- [x] spec — `docs(T187): specify the Windows seams and write the ADRs`
- [x] tests — `test(T187): add failing tests for the Windows seams`
- [x] models — `feat(T187): add shell::paths and the Windows module`
- [x] behaviour — `feat(T187): build and test the workspace on Windows`
  (plus two fixes the Windows job found: `fix(T187): check the repository
  out on the Windows runner`, `fix(T187): run the source guards on Linux
  only`)
- [x] quality — `chore(T187): pass clippy and rustfmt`
- [x] docs — `docs(T187): update the notes and the quality gates`

## Log

- 2026-11-24 — written from the Windows port proposal, after the owner's
  decisions.
- 2026-12-01 — spec (batch run, base `task/T202-diagnostics-trace-export`).
  UNATTENDED CHOICE: Linux-only code is `cfg(target_os = "linux")`, not
  `cfg(unix)` (ADR-T187-6). UNATTENDED CHOICE: a missing Windows target
  makes `check.sh` print the `rustup target add` line and skip the
  `clippy-windows` gate instead of failing, because the nightly
  `check.sh --fuzz` job (`nightly.yml`, not owned) installs no Windows
  target; the `gates` job installs it (ADR-T187-7). UNATTENDED CHOICE:
  ADR-T187-7 records the gates of §4, beyond the six ADRs listed.
  UNATTENDED CHOICE: `windows` pinned at `=0.101.0`, the latest release.
- 2026-12-01 — tests red on Linux (paths.rs did not compile; 11 `ci.rs`
  tests and `windows_crate_only_on_the_windows_target` failed). CI run
  46739077404 on the tests commit: red as expected; the Windows job did
  not exist yet (it comes with the behaviour step).
- 2026-12-01 — behaviour. CI run 46741370294: the Windows job could not
  check out the repository: `docs/tasks/T152 Command line and DRAW_*
  variables audit.md` has a `*`, which Windows refuses. The note is
  outside *Files owned*, so `ci.yml`'s `windows` job sets
  `core.protectNTFS false` and leaves that one note out of a sparse
  checkout (UNATTENDED CHOICE; **leftover for the owner**: rename the note
  and its links, then drop the two lines). CI run 46742876434: the Windows
  job built everything and passed the root library's 542 tests, then
  `tests/unsafe_levels.rs` failed: the guards compare paths written with
  `/`, Windows prints `\`. `unsafe_levels`, `unsafe_refs` and `no_dyn`
  became Linux-only (`cfg` lines; the sources are the same on every OS).
  CI run 46743923859 on `9c3ab68`: **all green** — `gates`, `msrv`,
  `coverage` and `windows`; the Windows log shows
  `windows_dirs_come_from_known_folders`,
  `known_folders_are_absolute_directories`,
  `windows_without_a_window_backend_exits_with_a_message`,
  `check_ps1_and_check_sh_run_the_same_gates`,
  `gitattributes_keeps_lf_and_binary_goldens` passing.
- 2026-12-01 — quality: `check.sh` green with the new `clippy-windows`
  gate. One `check.sh` run had `wayland_keyboard_typed_text_arrives` fail
  under the capped scope; it passed alone and on the next full run (a
  timing flake of the sway test, not touched here). Run 46742876434's
  `coverage` job asked to raise `shell` from 90.7 to 91.4 in
  `coverage-baseline.toml` (not owned; the unpushed T200–T202 chain adds
  shell tests too); run 46743923859 passed the ratchet. The integrator may
  want `scripts/coverage.sh --update` after the merge.
- 2026-12-01 — leftovers for later tasks: a PNG or SVG export without a
  Documents folder logs `HOME is not set` on Windows (`export.rs` is not
  owned; T192); retrying a write on a sharing violation (ADR-T187-5) is
  T192's. The Linux-only scope uses `cfg(target_os = "linux")`
  throughout; Linux behaviour is unchanged (every Linux test passes).
- No feature or tutorial note: the task has neither (`feature: ""`,
  `tutorial: ""`); the gates are in [[Quality Gates#Windows]].
