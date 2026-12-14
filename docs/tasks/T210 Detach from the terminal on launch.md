---
id: T210
title: Detach from the terminal on launch
status: done
wave: 91
branch: task/T210-detach-from-terminal
depends_on: []
adrs: []
feature: ""
tutorial: ""
tags: [task, cli, shell]
---

# T210 Detach from the terminal on launch

## Goal

Running `draw --detach <file.draw>` (or `draw --detach`) launches the window in a detached background process and returns the shell prompt immediately, so the user does not have to keep a terminal open or wrap the command with `setsid` / `& disown`.

## Spec

Design (no `unsafe`, no new dependency, so no `pre_exec`/`libc::setsid`):

- `Options` gets `pub detach: bool` (default `false`).
- `src/shell/options.rs` gets pure, public helpers:
  - `pub fn without_detach(args: impl IntoIterator<Item = OsString>) -> Vec<OsString>` — the arguments with every `--detach` removed.
  - `pub fn detach_command(exe: &Path, args: &[OsString]) -> std::process::Command` — the command that starts the detached copy: on Unix `setsid --fork <exe> <args…>` (util-linux); on Windows `<exe> <args…>` with creation flags `DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP`. stdin, stdout, stderr are `Stdio::null()`.
  - `pub fn detach(args: impl IntoIterator<Item = OsString>) -> std::io::Result<()>` — builds the command from `std::env::current_exe()` and `without_detach(args)`, spawns it without waiting. On Unix, if `setsid` is not found, falls back to the plain executable with `CommandExt::process_group(0)`.
- `main` calls `detach` only after help, version, refusal, `--report`, `--trace-export` and `--from-md` are handled, right before `start(options)`. On `Ok` it exits `0`; on `Err` it prints `draw: cannot detach: <error>` and exits `1`.
- UNATTENDED CHOICE: Unix detach uses the external `setsid` program (with a `process_group(0)` fallback) because safe std has no `setsid` call and `unsafe`/new crates are not allowed. The owner may replace it with a `libc` call later (needs an ADR).
- Windows (AC-3): `DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP`; `--help` says `--detach` works on Linux and Windows.

Acceptance criteria:

- **AC-1** — `draw` accepts `--detach` (no value); `--detach=<value>` is refused like `--frame-times`. *Tests:* `tests/options.rs` `detach_flag_sets_option`, `detach_defaults_to_off`, `detach_flag_refuses_value`.
- **AC-2** — The detached copy runs in a new session with null stdio and without `--detach`; the parent exits `0` at once. *Tests:* `tests/options.rs` `without_detach_removes_only_the_flag`, `detach_command_runs_setsid_fork_on_unix` (`#[cfg(unix)]`: program `setsid`, args `--fork`, exe, rest).
- **AC-3** — Windows detaches with `DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP`; documented in `--help`. *Tests:* `detach_command_runs_the_exe_directly_on_windows` (`#[cfg(windows)]`), `help_lists_the_flags` in `src/main.rs` (extended with `--detach`).
- **AC-4** — Non-window commands and invalid flags are handled before detaching. *Tests:* `tests/options.rs` `detach_with_help_or_version_still_wins`, `detach_with_unknown_flag_is_refused`, `detach_with_cli_modes_parses_normally`; `tests/detach_cli.rs` `detach_with_version_prints_in_the_foreground`, `detach_with_bad_flag_exits_2` (run the binary via `CARGO_BIN_EXE_draw`; no window opens).
- **AC-5** — `--help` lists `--detach` with a short description. *Test:* `src/main.rs` `help_lists_the_flags` (extended with `--detach`).

## Out of scope

- Opening multiple `.draw` files in separate windows from a single `draw *.draw` invocation (each invocation still opens at most one file per `path_from_args`).
- Changing the default (non-detached) foreground behaviour when `--detach` is not passed.

## Files owned

- `src/shell/options.rs`
- `src/main.rs`
- `tests/options.rs`
- `tests/detach_cli.rs` (new)
- `README.md` (if CLI flags are listed there)
- this note

## Subtasks (one commit each)

- [x] spec — `docs(T210): specify --detach flag`
- [x] tests — `test(T210): add option and detach launch tests`
- [x] models — `feat(T210): add detach field to Options`
- [x] behaviour — `feat(T210): detach process on launch when --detach is passed`
- [x] quality — `chore(T210): pass clippy and rustfmt`
- [x] docs — `docs(T210): document --detach in help and docs`

## Learning path

Not a user-facing drawing tool; no tutorial needed.

## Log

- 2026-12-14 — quality: clippy `-D warnings` flagged `tests/detach_cli.rs` (`expect_used`, `assert_is_empty`); fixed with `#![allow(clippy::expect_used)]` (as other test files) and an equivalent `assert_ne!` on the length. fmt and clippy are green; `detach_cli` tests pass. `scripts/check.sh` still fails in this environment on `draw-gfx` `gl_glx` (Xvfb is not installed), unrelated to T210.
- 2026-12-14 — docs: `--detach` row added to the README flag table (`--help` already lists it). No feature or tutorial note (none in the task frontmatter).
- 2026-12-14 — BLOCKED (batch): `scripts/check.sh` is red only on `draw-gfx` test `gl_glx::glx_gpu_draws_triangle` (Xvfb is not installed here); format, clippy and every other test pass. Recommended fix: install `xvfb` (or accept this environment failure) and re-run `scripts/check.sh`.
- 2026-12-14 — BLOCKED (batch): `gl_glx` now passes, but `scripts/check.sh` is red on `draw-sys` `wayland_clipboard` tests (`wtype is required for the Wayland input tests: NotFound`); all `draw`, `draw-core`, `draw-gfx`, and other `draw-sys` tests pass. Recommended fix: install `wtype` and re-run `scripts/check.sh`.
- 2026-12-14 — review: re-ran `scripts/check.sh`; all checks passed (`fmt`, `clippy`, tests, `compile-fail`, `docs`).
- 2026-12-14 — integrated into `main`.
