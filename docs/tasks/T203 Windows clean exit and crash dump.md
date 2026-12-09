---
id: T203
title: Windows clean exit and crash dump
status: ready
wave: 82
branch: task/T203-windows-clean-exit-and-crash-dump
depends_on: [T192]
adrs: []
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

Draft; the spec step names the final tests.

- **AC-1** — `draw.exe` opens, draws and closes with exit code 0;
  log-off (`WM_ENDSESSION`) flushes the autosave.
  Tests (Windows): `draw_exe_opens_and_closes_cleanly`,
  `end_session_flushes_the_autosave`.
- **AC-2** — A native fault writes the diagnostics line and the
  minidump. Test (Windows): `native_fault_writes_a_minidump`.

Manual check (the owner's friend): log off with unsaved work and sign in
again; the autosave is there.

## Out of scope

- `main`, console, manifest, preflight ([[T192 Windows platform in main and the e2e suite]]).
- The e2e suite ([[T204 Windows e2e suite and release gate]]).

## Files owned

- `src/shell/crash.rs`, `src/shell/app.rs` (end of session)
- `crates/draw-sys/src/win32/crash.rs` (new), `crates/draw-sys/src/win32/platform.rs`
- `tests/windows_process.rs` (new)
- `.github/workflows/ci.yml` (only `timeout-minutes: 60` on the `windows` job; owner, 2026-12-09)
- `docs/features/Windows.md` (the crash dump and log-off)
- the ADRs this task writes
- this note

## Subtasks (one commit each)

- [ ] spec — `docs(T203): specify the Windows clean exit and crash dump`
- [ ] tests — `test(T203): add failing tests for the Windows process`
- [ ] models — `feat(T203): add the crash filter types`
- [ ] behaviour — `feat(T203): exit cleanly and write a minidump on Windows`
- [ ] quality — `chore(T203): pass clippy and rustfmt`
- [ ] docs — `docs(T203): document the Windows exit and crash dump`

## Log

- 2026-12-02 — split out of T192 (batch size gate): its clean exit and crash dump.
- 2026-12-09 — owner (batch plan): the T192 run hung the Windows job for 50 min because a test waited on a `draw.exe` that never exited. This task puts `timeout-minutes: 60` on the `windows` job of `ci.yml` (that line only), and every test that starts `draw.exe` kills it after its own time limit and fails instead of waiting forever.
