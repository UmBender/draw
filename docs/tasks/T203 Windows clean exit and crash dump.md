---
id: T203
title: Windows clean exit and crash dump
status: done
wave: 82
branch: task/T203-windows-clean-exit-and-crash-dump
depends_on: [T192]
adrs: [ADR-T203-1]
feature: "[[Windows]]"
tutorial: ""
tags: [task, windows]
---

# T203 Windows clean exit and crash dump

## Goal

`draw.exe` opens, draws and closes with exit code 0; log-off flushes the
autosave; a native fault writes a diagnostics line and a minidump to
`%LOCALAPPDATA%\draw\crash.dmp`.

## Known facts (2026-11-24)

- Decisions: [[Windows port proposal]] §3.6 and §3.9.
- Log-off arrives as `WM_ENDSESSION`; [[T188 Win32 window thread and message loop]]
  decodes it and bounds the flush wait to 5 s (ADR-T188-1).
- Native faults go to `SetUnhandledExceptionFilter`: a diagnostics line
  and a minidump, with `dbghelp` loaded from System32 only. The panic hook
  stays ([[ADR-T27-3 Crash report from a panic hook and split debug symbols]]).
- Windows tests run only on the Windows CI job (proposal, question 7).

## Spec

Decision: [[ADR-T203-1 A native fault filter and a minidump on Windows]].
Windows tests run only in the Windows CI job; the tests marked *all* run
everywhere.

- **AC-1** — `draw.exe` opens, draws and closes with exit code 0.
  `tests/windows_process.rs` (Windows): `draw_exe_opens_and_closes_cleanly`
  starts `draw.exe --skip-preflight`, waits for its window, draws a stroke
  with `Simulated::Pointer` messages (button 1 down, moves, up), sends
  `Simulated::Close`, and expects exit code 0.
- **AC-2** — Log-off (`WM_QUERYENDSESSION` + `WM_ENDSESSION`) flushes the
  autosave and the process exits with code 0. Test (Windows):
  `end_session_flushes_the_autosave` draws a stroke, sends
  `Simulated::EndSession`, then expects `%LOCALAPPDATA%\draw\autosave.snap`
  written after the test started and exit code 0.
- **AC-3** — A native fault writes the diagnostics line and the minidump.
  Test (Windows): `native_fault_writes_a_minidump` faults the running
  `draw.exe` with `crash::fault_process(pid)`, then expects exit code
  `0xC0000005`, stderr holding `fatal exception: access violation
  (0xc0000005)`, and `%LOCALAPPDATA%\draw\crash.dmp` starting with `MDMP`.
  Unit tests in `crates/draw-sys/src/win32/crash.rs` (Windows):
  `write_minidump_writes_an_mdmp_file`, `dbghelp_loads_from_system32`.
  Unit tests in `src/shell/crash.rs` (*all*): `crash_dump_path_is_in_state_dir`,
  `exception_line_names_known_codes`, `exception_line_shows_unknown_codes_in_hex`.
- **AC-4** — No test hangs the Windows job: every test that starts
  `draw.exe` kills it after its own limit (window 30 s, exit 20 s) and
  fails; the `windows` job of `ci.yml` has `timeout-minutes: 60`.
  Test (*all*, in `tests/windows_process.rs`):
  `windows_job_has_a_time_limit`.

The three process tests share `%LOCALAPPDATA%\draw` (Known Folder, no
override), so they hold one `static` lock while they run.

### Types and signatures

`crates/draw-sys/src/win32/crash.rs` (new, `pub mod crash` in `win32/mod.rs`):

- `pub struct FaultInfo { pub code: u32, pub address: usize }`
- `pub fn install_filter(dump_path: PathBuf, on_fault: fn(&FaultInfo)) -> bool`
  — `false` when it was already installed.
- `pub fn write_minidump(path: &Path) -> Result<(), Win32Error>` — dumps
  the current process (used by the filter and the unit test).
- `pub fn dbghelp_path() -> Option<PathBuf>` — where the loaded
  `dbghelp.dll` lives.
- `pub fn fault_process(pid: u32) -> Result<(), Win32Error>` — test aid.

`crates/draw-sys/src/win32/platform.rs`:

- `pub fn process_window(pid: u32, class: &str) -> Option<usize>` — the
  top-level window of `pid` with that class.
- `pub fn send_simulated(handle: usize, message: Simulated) -> bool` — the
  same messages as `Win32Platform::simulate`, to another process's window
  (`Pen` and the modal loop are refused with `false`).

`src/shell/crash.rs`:

- `pub const DUMP_FILE: &str = "crash.dmp"`
- `pub fn crash_dump_path(state_dir: Option<&Path>) -> Option<PathBuf>`
- `pub fn exception_name(code: u32) -> &'static str` — `access violation`,
  `stack overflow`, `illegal instruction`, `integer divide by zero`,
  `unknown exception`.
- `pub fn exception_line(code: u32, address: usize) -> String` —
  `fatal exception: <name> (0x<code:08x>) at 0x<address:x>`.
- `install_hook` also installs the filter on Windows (`main.rs` unchanged).

`src/shell/app.rs`: the end-of-session path (flush, drop the platform,
exit code 0) if the tests show it missing.

Manual check (the owner's friend): log off with unsaved work and sign in
again; the autosave is there.

## Out of scope

- `main`, console, manifest, preflight ([[T192 Windows platform in main and the e2e suite]]).
- The e2e suite ([[T204 Windows e2e suite and release gate]]).

## Files owned

- `src/shell/crash.rs`, `src/shell/app.rs` (end of session)
- `crates/draw-sys/src/win32/crash.rs` (new), `crates/draw-sys/src/win32/platform.rs`
- `crates/draw-sys/src/win32/mod.rs` (only `pub mod crash;`) and
  `crates/draw-sys/Cargo.toml` (only the `windows` crate features the
  filter needs) — see the *Log*, 2026-12-09
- `tests/windows_process.rs` (new)
- `.github/workflows/ci.yml` (only `timeout-minutes: 60` on the `windows` job; owner, 2026-12-09)
- `docs/features/Windows.md` (the crash dump and log-off)
- the ADRs this task writes
- this note

## Subtasks (one commit each)

- [x] spec — `docs(T203): specify the Windows clean exit and crash dump`
- [x] tests — `test(T203): add failing tests for the Windows process`
- [x] models — `feat(T203): add the crash filter types`
- [x] behaviour — `feat(T203): exit cleanly and write a minidump on Windows`
- [x] quality — `chore(T203): pass clippy and rustfmt`
- [x] docs — `docs(T203): document the Windows exit and crash dump`

## Log

- 2026-12-02 — split out of T192 (batch size gate): its clean exit and crash dump.
- 2026-12-09 — owner (batch plan): the T192 run hung the Windows job for 50 min because a test waited on a `draw.exe` that never exited. This task puts `timeout-minutes: 60` on the `windows` job of `ci.yml` (that line only), and every test that starts `draw.exe` kills it after its own time limit and fails instead of waiting forever.
- 2026-12-09 — spec: ACs name their tests; ADR-T203-1 (filter, System32
  `dbghelp`, `MiniDumpNormal`, fault injected from the test by a remote
  thread).
- 2026-12-09 — UNATTENDED CHOICE: the tests make `draw.exe` fault from
  outside (`fault_process`) instead of a hidden flag or a `DRAW_` variable
  (ADR-T154-1; `main.rs` and options are not owned); `install_hook`
  installs the filter so `main.rs` stays unchanged.
- 2026-12-09 — UNATTENDED CHOICE: *Files owned* widened by two one-line
  edits the new `win32/crash.rs` cannot compile without:
  `pub mod crash;` in `crates/draw-sys/src/win32/mod.rs` and the `windows`
  crate features in `crates/draw-sys/Cargo.toml`. Owner to confirm.
- 2026-12-09 — tests: red as planned (`windows_job_has_a_time_limit` fails
  on Linux; the shell unit tests and the Windows tests do not compile yet).
- 2026-12-09 — UNATTENDED CHOICE: `platform` is a private module, so the
  `pub use platform::{…}` line of `win32/mod.rs` also re-exports
  `process_window` and `send_simulated` (the tests import them as
  `draw_sys::win32::{process_window, send_simulated}`). Owner to confirm.
- 2026-12-09 — models: the signatures of *Types and signatures* with
  `todo!()` bodies; `draw-sys` tests and `windows_process` type-check for
  `x86_64-pc-windows-msvc`; the shell unit tests compile and fail on
  `todo!()`. Next: behaviour.
- 2026-12-09 — behaviour: shell `crash_dump_path`/`exception_*` and the
  filter install in `install_hook`; `win32/crash.rs` calls kernel32 and
  `dbghelp` (loaded by its full System32 path) through `GetProcAddress`,
  as `attach_parent_console` does, so `Cargo.toml` is unchanged; the
  filter returns `EXCEPTION_EXECUTE_HANDLER` (exit code = exception code,
  no WER dialog). `simulate` and `send_simulated` share one message table.
  `timeout-minutes: 60` on the `windows` job. `app.rs` unchanged: a
  session end already counts as a close request; the Windows CI job is
  the judge (the Windows tests cannot run here). Linux tests green;
  `cargo check --target x86_64-pc-windows-msvc --all-targets` clean.
- 2026-12-09 — UNATTENDED CHOICE: `cargo fmt --all` also reformatted
  `tests/windows_process.rs` (whitespace only, committed unformatted in
  the tests step); kept, since restoring it was not allowed. Next: quality.
- 2026-12-10 — quality: Windows clippy fixes (an `OnFault` alias for the
  filter callback, no self-transmute of `GetCurrentProcess`, the `simulate`
  catch-all lists its variants) and `// TEST:` markers on every unsafe use
  of `win32/crash.rs` and `process_window`; `scripts/check.sh` green.
  Next: docs.
- 2026-12-10 — docs: [[Windows]] feature note (log-off, crash dump, the
  filter, the process tests and their limits); ADR-T203-1 accepted; status
  `review`. Owner to check: the Windows CI job runs the process tests (they
  cannot run here) and the log-off manual check; confirm the
  UNATTENDED CHOICE lines above.
- 2026-12-14 — integrated into `main`.
- 2026-12-15 — back to `review`: `native_fault_writes_a_minidump` is red on the `windows (stable)` job (run 49444816529). Done when [[T213 Native fault exit code on Windows]] is merged.
- 2026-12-16 — T213 is merged and `windows (stable)` is green on `main` (https://github.com/UmBender/draw/actions/runs/49894346566); set to `done`. Left for the owner: the log-off check on a real Windows machine.
