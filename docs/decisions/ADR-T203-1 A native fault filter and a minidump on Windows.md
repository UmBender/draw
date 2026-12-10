---
id: ADR-T203-1
title: A native fault filter and a minidump on Windows
status: accepted
kind: decision
date: 2026-12-09
task: T203
builds_on: [ADR-T27-3, ADR-T188-1]
amends: []
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr, windows]
---

# ADR-T203-1 A native fault filter and a minidump on Windows

## Context

On Linux a fatal signal writes an `ERROR` line and a diagnostics dump
(ADR-T48-1). On Windows a native fault (access violation, stack overflow,
illegal instruction) ends `draw.exe` silently: the panic hook
([[ADR-T27-3 Crash report from a panic hook and split debug symbols]]) only
sees Rust panics. [[Windows port proposal]] §3.9 asks for a diagnostics line
and a minidump in `%LOCALAPPDATA%\draw\crash.dmp`, with `dbghelp` loaded
from System32 only. The tests must make `draw.exe` fault on purpose, but the
binary reads no `DRAW_` environment variable (ADR-T154-1) and `main.rs` and
the options are not this task's files.

## Decision

1. `draw_sys::win32::crash` owns the unsafe code: `install_filter` sets a
   process-wide `SetUnhandledExceptionFilter`. The filter calls the shell's
   `fn(&FaultInfo)` once (the diagnostics line), writes the minidump with
   `MiniDumpWriteDump` (`MiniDumpNormal`) to the path given at install time,
   and returns `EXCEPTION_CONTINUE_SEARCH`, so the process still ends with
   the exception code and Windows Error Reporting still sees it.
2. `dbghelp.dll` is loaded at install time with
   `LoadLibraryExW(.., LOAD_LIBRARY_SEARCH_SYSTEM32)` and `MiniDumpWriteDump`
   is resolved with `GetProcAddress`; nothing is loaded inside the filter.
   When it cannot be loaded, the filter still writes the line.
3. `shell::crash::install_hook` installs the filter on Windows next to the
   panic hook, so `main` does not change. The line is
   `fatal exception: <name> (0x<code>) at 0x<address>`; it goes to stderr,
   the session log (`ERROR`, then a diagnostics dump) and `crash.log`.
4. The tests fault `draw.exe` from outside: `crash::fault_process(pid)`
   starts a remote thread at an address of the never-mapped first page.
   The binary has no fault switch, flag or variable.

## Alternatives considered

- **A hidden `--crash` flag** — a fault switch shipped to every user and an
  options change outside this task.
- **`MiniDumpWithFullMemory`** — dumps of hundreds of MiB in the user's
  folder; the normal dump holds the stacks, which is what a report needs.
- **Linking `dbghelp` at build time** — the loader would search the app
  folder first (DLL planting); loading it from System32 by hand avoids it.
- **`AddVectoredExceptionHandler`** — sees every first-chance exception,
  including the ones the code handles; the unhandled filter sees only the
  fatal ones.

## Consequences

- A native fault leaves `crash.dmp` (overwritten by the next one) and a
  line the user can paste into a report.
- A stack overflow runs the filter on a small stack: the filter allocates
  nothing large and formats into a fixed buffer.

## Rollback plan

A rollback ADR and a revert of `win32/crash.rs` and the `install_hook`
change; native faults end the process silently again.
