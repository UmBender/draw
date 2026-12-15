---
id: T213
title: Native fault exit code on Windows
status: ready
wave: 92
branch: task/T213-native-fault-exit-code
depends_on: []
adrs: []
feature: "[[Windows]]"
tutorial: ""
tags: [task, windows]
---

# T213 Native fault exit code on Windows

## Goal

A native fault in `draw.exe` writes the diagnostics line and the minidump and ends with the exception code, and the `windows (stable)` job is green.

## Known facts (2026-12-15)

- `native_fault_writes_a_minidump` is the only failing test of run 49444816529 (`e77879f`): the exit code is `0xC0000409`, not `0xC0000005`. `check.ps1` stops there, so `docs` has not run either.
- stderr holds the `fatal exception: access violation` line, so the filter runs and `on_fault` (`src/shell/crash.rs`) reaches its first write. The process dies after that: in the rest of `on_fault` (`state_dir`, `append`) or in the dump.
- `0xC0000409` is the code of `__fastfail`: a Rust abort, a Control Flow Guard failure or a `/GS` check. T193 turned on CFG, CET and a static CRT (`.cargo/config.toml`). Which one it is here is **not known**.
- `52759f7` adds breadcrumbs around the dump. It has not run on CI yet; the first push of this branch runs it.
- ADR-T203-1 and the code differ: the ADR says the filter returns `EXCEPTION_CONTINUE_SEARCH`, the code returns `EXCEPTION_EXECUTE_HANDLER`.

## Spec

- **AC-1** — The cause of `0xC0000409` is found from CI evidence and written in the *Log* with the run URL, before the fix.
- **AC-2** — The fault test passes unchanged in what it checks: exit code `0xC0000005`, the stderr line and a `crash.dmp` starting with `MDMP`. *Test:* `native_fault_writes_a_minidump` (Windows).
- **AC-3** — The other process tests still pass. *Test:* `draw_exe_opens_and_closes_cleanly`, `end_session_flushes_the_autosave` (Windows).
- **AC-4** — The whole `windows (stable)` job is green on the branch head, with the run URL in the *Log*.
- **AC-5** — ADR and code agree on what the filter returns: a new ADR if the decision changes (ADR-T203-1 is never edited).

## Out of scope

- Turning off CFG, CET or the static CRT (T193 AC-1).
- Weakening, ignoring or retrying the fault test.

## Files owned

- `crates/draw-sys/src/win32/crash.rs`
- `src/shell/crash.rs`
- `tests/windows_process.rs`
- `docs/features/Windows.md`
- the ADRs this task writes
- this note

## Subtasks (one commit each)

- [ ] spec — `docs(T213): …`
- [ ] tests — `test(T213): pin the cause of the fault exit code`
- [ ] behaviour — `fix(T213): …`
- [ ] quality — `chore(T213): pass clippy and rustfmt`
- [ ] docs — `docs(T213): …`

No models step: no new types are expected (say so in the *Log* if that changes).

## Log

- 2026-12-15 — written from the review of the push to `main`; finishes T203 AC-3. The existing test is the regression test, already red on CI; the tests step adds only what the diagnosis needs.
