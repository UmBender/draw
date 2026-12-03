---
id: T192
title: Windows platform in main and the e2e suite
status: ready
wave: 81
branch: task/T192-windows-platform-in-main-and-the-e2e-suite
depends_on: [T189, T191]
adrs: []
feature: "[[Windows]]"
tutorial: ""
tags: [task, windows]
---

# T192 Windows platform in main and the e2e suite

## Goal

`main` runs `app::run::<Win32Platform, D3d11Gpu>` on Windows and the
process is a Windows program at startup: no console window (except for
the command-line modes), the manifest embedded, and a preflight that
checks the Windows version and falls back to WARP. Clean exit, crash dump
and the end-to-end suite are [[T203 Windows clean exit and crash dump]] and
[[T204 Windows e2e suite and release gate]].

## Known facts (2026-11-24)

- Decisions: [[Windows port proposal]] §3.3, §3.6 and §4.
- `main` keeps the `match` over backends with no `dyn`
  ([[ADR-T131-1 No dyn outside an allow-list]]); on Windows there is one
  arm.
- `#![cfg_attr(windows, windows_subsystem = "windows")]` hides the
  console; `--help`, `--version` and `--from-md` attach to the parent
  console with `AttachConsole(ATTACH_PARENT_PROCESS)`.
- The first call is `SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32)`.
- The application manifest (Per-Monitor V2, `supportedOS`, UTF-8 code
  page, long paths) is embedded through MSVC linker arguments from a new
  `build.rs`, which does nothing when the target is not Windows, so the
  Linux clippy of T187 still runs.
- Preflight on Windows checks the version (10 1809 or later) and that a
  D3D11 device or WARP can be created. A hidden debugging flag
  `--gpu warp` forces WARP (no environment variables:
  `tests/no_draw_env.rs`).
- Windows tests run only on the Windows CI job (proposal, question 7).
- The task was split on 2026-12-02 (it had 8 ACs and 17 owned-file lines,
  too big for the batch): the crash filter and clean exit went to T203, the
  e2e suite and the release gate to T204. The file name keeps the old
  title so the links in other notes stay valid; rename it at integration.

## Spec

Draft; the spec step names the final tests.

- **AC-1** — `main` runs the Windows arm; `--backend` on Windows warns
  and is ignored. Tests: `main_runs_the_windows_arm` (source test),
  `backend_flag_is_ignored_on_windows`.
- **AC-2** — Console: only `--help`, `--version` and `--from-md` attach
  to the parent console. Tests: `console_attach_only_for_cli_modes`
  (pure), `draw_exe_prints_the_version_in_a_console` (Windows).
- **AC-3** — The manifest is embedded: Per-Monitor V2 and the UTF-8
  code page are active in `draw.exe`.
  Test (Windows): `draw_exe_has_the_manifest`.
- **AC-4** — Preflight refuses Windows older than 10 1809 and falls back
  to WARP when no hardware device works. Tests:
  `windows_preflight_needs_1809` (pure), `windows_preflight_falls_back_to_warp`.

Manual check (the owner's friend): the CI build of the branch starts
from Explorer and from a terminal without a console window.

## Out of scope

- Clean exit, log-off flush and the crash dump ([[T203 Windows clean exit and crash dump]]).
- The e2e suite and the release gate ([[T204 Windows e2e suite and release gate]]).
- Installer, signing, icon, hardening flags
  ([[T193 Windows installer, signing and packages]]).

## Files owned

- `src/main.rs`, `build.rs` (new), `packaging/windows/draw.manifest` (new)
- `src/shell/preflight.rs`, `src/shell/options.rs`, `src/shell/backend.rs`,
  `src/shell/gpu_native.rs`
- `crates/draw-sys/src/win32/console.rs` (new), `crates/draw-sys/src/win32/platform.rs`
- `tests/options.rs`, `tests/windows_main.rs` (new)
- `docs/features/Windows.md` (extend the note from T188)
- the ADRs this task writes
- this note

## Subtasks (one commit each)

- [ ] spec — `docs(T192): specify the Windows main, console and preflight`
- [ ] tests — `test(T192): add failing tests for the Windows main`
- [ ] models — `feat(T192): add the Windows arm, console and preflight types`
- [ ] behaviour — `feat(T192): run draw.exe on Windows`
- [ ] quality — `chore(T192): pass clippy and rustfmt`
- [ ] docs — `docs(T192): extend the Windows feature note`

## Log

- 2026-11-24 — written from the Windows port proposal.
- 2026-12-02 — split (batch size gate): clean exit and the crash dump went
  to T203, the e2e suite and the release gate to T204.
