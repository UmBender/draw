---
id: T213
title: Native fault exit code on Windows
status: done
wave: 92
branch: task/T213-native-fault-exit-code
depends_on: []
adrs: ["[[ADR-T213-1 The fault filter finds its dump function before the fault]]"]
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

- **AC-1** — The cause of `0xC0000409` is found from CI evidence and written in the *Log* with the run URL, before the fix. *Evidence:* the failure message of `native_fault_writes_a_minidump`, read with the table below.
- **AC-2** — The fault test passes unchanged in what it checks: exit code `0xC0000005`, the stderr line and a `crash.dmp` starting with `MDMP`. *Test:* `native_fault_writes_a_minidump` (Windows). Only its failure message may grow.
- **AC-3** — The other process tests still pass. *Test:* `draw_exe_opens_and_closes_cleanly`, `end_session_flushes_the_autosave` (Windows). So do the dump tests in `draw-sys`: `write_minidump_writes_an_mdmp_file`, `dbghelp_loads_from_system32`.
- **AC-4** — The whole `windows (stable)` job is green on the last code commit, with the run URL in the *Log*. `check.ps1` stops at the first red gate, so `docs` runs on Windows for the first time once the fault test passes: fix what it finds only inside *Files owned*.
- **AC-5** — ADR and code agree on how the filter ends the process. `ADR-T213-1` (`amends: [ADR-T203-1]`) records it, because the code already differs from ADR-T203-1 point 1. It is written with the fix, when the cause is known. *Test:* the exit code check of `native_fault_writes_a_minidump`.

### Reading the breadcrumbs

The filter writes these lines to stderr in order; the last one present says where the process died.

| Last line on stderr | Died in | Look at |
|---|---|---|
| `fatal exception: …` | the rest of `on_fault`, or the `GetCurrentThreadId` lookup | is the line in `crash.log`? Yes: after `append`. No: `state_dir` or `append` |
| `fault filter: writing the minidump` | `write_dump` | is there a `crash.dmp`, and how long is it? None: before `File::create`. Empty or partial: inside `MiniDumpWriteDump` |
| `fault filter: minidump failed: …` | after the filter returned; the dump is a second bug | the Win32 error in the line |
| `fault filter: minidump written` | after the filter returned | how Windows ends the process after `EXCEPTION_EXECUTE_HANDLER` |

A Rust panic inside the filter would also leave `draw crashed` from the panic hook on stderr. Without it, a Rust panic is unlikely and a Control Flow Guard or `/GS` failure, or an abort without a panic, is left.

### Limits on the fix

- CFG, CET and the static CRT stay on, and the draw process itself writes the dump. If neither can hold, block.
- The code in the filter stays small, does not panic, and loads no library after the fault.
- The breadcrumbs go away with the fix, unless one helps a user's report; the *Log* says which and why.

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

- [x] spec — `docs(T213): specify native fault exit code acceptance criteria`
- [x] tests — `test(T213): pin the cause of the fault exit code`: the failure message also shows `crash.log`, the size of `crash.dmp` and the Windows error reporting events
- [x] behaviour — `fix(T213): find the dump function before the fault`
- [x] quality — skipped, nothing to change (see *Log*)
- [x] docs — `docs(T213): describe how the fault filter finds its dump function`

No models step: no new types are expected (say so in the *Log* if that changes).

## Log

- 2026-12-15 — written from the review of the push to `main`; finishes T203 AC-3. The existing test is the regression test, already red on CI; the tests step adds only what the diagnosis needs.
- 2026-12-15 — spec: each AC names its test or evidence. UNATTENDED CHOICE: `ADR-T213-1` is written with the fix and not now, because how the filter ends the process depends on the cause. The branch is pushed after this commit, so its first CI run executes the breadcrumbs of `52759f7`. Next (tests step): read that run with the table in *Spec*, log its URL and lesson, then extend the failure message.
- 2026-12-15 — CI run 1 of 8, https://github.com/UmBender/draw/actions/runs/49670682720 (`fff9d00`): still `0xC0000409`. The last line on stderr is `fault filter: writing the minidump`, with no `draw crashed` line, so `on_fault` returns and the process dies inside `write_dump`. Every other test that ran in `windows (stable)` passes. Not known yet: whether it dies before `File::create` or inside `MiniDumpWriteDump`, and which fail-fast it is.
- 2026-12-15 — tests: the failure message of `native_fault_writes_a_minidump` now also shows `crash.log`, the size of `crash.dmp` and the events 1000 and 1001 of `draw.exe` (faulting module and offset, fail-fast subcode). The three checks are unchanged. Linted from Linux for `x86_64-pc-windows-msvc`; it runs only on CI. The branch is pushed after this commit. Next (behaviour step): read that run, log its URL and the cause (AC-1), then fix it and write `ADR-T213-1`. If the events are empty, the dump size alone still splits the two cases above.
- 2026-12-16 — CI run 2 of 8, https://github.com/UmBender/draw/actions/runs/49706228128 (`f3963ca`): no evidence about the fault, `windows_process` did not run. `regression_T194_ci_test_jobs_install_every_test_program` (`tests/ci.rs`) failed first, on every platform: it wants an Ubuntu package for each literal `Command::new` name in the tests, and the tests step had added `wevtutil`. UNATTENDED CHOICE: `tests/ci.rs` is outside *Files owned*, so the helper starts `wevtutil.exe` by its System32 path, which that scan does not read; it is part of Windows and runs only there. The alternative is to list it in `package_of_test_program`. Lesson: run all of `cargo test` before a push, not only the Windows lint.
- 2026-12-16 — CI run 3 of 8, https://github.com/UmBender/draw/actions/runs/49706861012 (`ab9b84d`): still `0xC0000409`; `crash.log` has its line, there is **no** `crash.dmp`, and the events are empty. So the process dies in `write_dump` before `File::create`, where only the lookups of `MiniDumpWriteDump` are left. The dump tests of `draw-sys` did not run: `cargo test` stops at `windows_process`, so AC-3 has no evidence for them yet and the dump may fail without a fault too. Suspect, not proven: `write_dump` calls `GetProcAddress` through a pointer, which Control Flow Guard checks, while `system_proc` calls the imported function. The next commit adds temporary breadcrumbs that do the lookup both ways. How to read them: last line `the imported GetProcAddress found …` = the call through the pointer kills the process; last line `kernel32 functions found` = the lookup itself does; `the GetProcAddress pointer returned` = the suspect is wrong. Likely fix for the first two: look `MiniDumpWriteDump` up once in `install_filter` with the imported `GetProcAddress`.
- 2026-12-16 — CI run 4 of 8, https://github.com/UmBender/draw/actions/runs/49708206245 (`ef50d90`): **cause found (AC-1)**. The last line is `write_dump: the imported GetProcAddress found MiniDumpWriteDump`: the process dies on the next call, the same lookup through a run-time pointer to `GetProcAddress`. Proven: which call. Inferred: that Control Flow Guard rejects the pointer (it checks only that form, and ends with this code); no Windows event names it.
- 2026-12-16 — behaviour: `MiniDumpWriteDump` is found once in `install_filter` by the imported `GetProcAddress` (ADR-T213-1, which also settles `EXCEPTION_EXECUTE_HANDLER`). Breadcrumbs removed, except one line when the dump fails: it tells in a user's report why there is no dump. Next: read the CI run of the fix; AC-2 to AC-4 need it, and it runs the `draw-sys` dump tests and `docs` for the first time.
- 2026-12-16 — CI run 5 of 8, https://github.com/UmBender/draw/actions/runs/49709247136 (`a8a9b9e`, the fix): **result not read yet**. `gates`, `coverage`, `site` and `msrv` are green; `windows (stable)` was still running after 10 minutes, longer than the red runs, which may be progress or a test that hangs. Next session: read this run first. Green: AC-2 to AC-4 hold, go on with the quality step. Red or hung: fix that before the quality step.
- 2026-12-16 — CI run 5, read: the three process tests pass, `native_fault_writes_a_minidump` with its checks unchanged (AC-2). The job then **hung** and was cut at its 60 min limit: of the 11 unit tests of `draw-sys`, only the two dump tests never ended. Proven: those two tests hang. Inferred: they run in parallel, and `MiniDumpWriteDump` suspends the other threads, so two calls at once suspend each other; not even the 60 s warning of the test runner was printed, so its thread was suspended too.
- 2026-12-16 — behaviour, second fix: one dump at a time (a lock in `crash.rs`). `write_minidump` waits for it; the filter does not, because after a fault inside the dump its own thread holds the lock: it then ends the process without a dump and says so on stderr. UNATTENDED CHOICE: no new test, the two dump tests of `draw-sys` are the regression tests (they hung in run 5), and no ADR, as ADR-T213-1 does not change. Next: read the CI run of this commit (run 6 of 8) for AC-3 and AC-4.
- 2026-12-16 — CI run 6 of 8, https://github.com/UmBender/draw/actions/runs/49718134956 (`a91d412`): **every job is green**, `windows (stable)` in 4m24s. The three process tests and both dump tests of `draw-sys` pass (AC-2, AC-3), and `docs` ran on Windows for the first time and passes (AC-4). `scripts/check.sh` was green on Linux before the push. Next: the quality step, only if a review of the diff finds something to tidy (a code change needs run 7); otherwise say here that it is skipped, then the docs step.
- 2026-12-16 — quality: skipped. A review of the whole diff found nothing to tidy, and clippy and rustfmt are green on `a91d412` on both systems, so no code changes and no run 7.
- 2026-12-16 — docs: the Windows feature note says how the filter finds `MiniDumpWriteDump`, why one dump is written at a time and what `minidump failed:` means. `scripts/check.sh` is green on Linux. Still inferred, not proven: that Control Flow Guard is what rejected the pointer (run 4). Left for the owner: the manual check from T203 (log off Windows with unsaved work; the autosave is there), and the two `UNATTENDED CHOICE:` lines of the tests step and the second fix.
- 2026-12-16 — integrated into `main`.
