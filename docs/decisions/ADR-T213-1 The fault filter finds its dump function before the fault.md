---
id: ADR-T213-1
title: The fault filter finds its dump function before the fault
status: accepted
kind: decision
date: 2026-12-16
task: T213
builds_on: [ADR-T203-1]
amends: [ADR-T203-1]
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr, windows]
---

# ADR-T213-1 The fault filter finds its dump function before the fault

## Context

On a native fault `draw.exe` wrote the diagnostics line but no minidump, and
ended with `0xC0000409` instead of the exception code. CI showed where: the
filter looked up `GetProcAddress` at run time and called it through that
pointer to find `MiniDumpWriteDump`, and the process ended on that call. The
same lookup by the imported `GetProcAddress`, one line before, worked.

The build has Control Flow Guard on (T193). It checks calls through a pointer
and not calls of an imported function, and it ends the process with
`0xC0000409`. So the guard rejecting that pointer is the explanation that fits;
Windows logged no event on the CI runner that names it.

The code also differed from [[ADR-T203-1 A native fault filter and a minidump on Windows]]:
point 1 says the filter returns `EXCEPTION_CONTINUE_SEARCH`, the code returns
`EXCEPTION_EXECUTE_HANDLER`; point 2 says `MiniDumpWriteDump` is resolved at
install time, the code resolved it inside the filter.

## Decision

1. `install_filter` loads `dbghelp.dll` and finds `MiniDumpWriteDump`, once,
   with the imported `GetProcAddress`. `GetProcAddress` is never called
   through a pointer. This makes the code do what point 2 of ADR-T203-1 says.
2. The filter returns `EXCEPTION_EXECUTE_HANDLER` (amends point 1 of
   ADR-T203-1): the process ends with the exception code, without the Windows
   Error Reporting dialog.
3. When the dump fails, the filter says so in one line on stderr.

## Alternatives

- Turn Control Flow Guard off, or write the dump from another process: ruled
  out by the owner.
- Return `EXCEPTION_CONTINUE_SEARCH`: Windows Error Reporting would see the
  fault, but may show a dialog and hold the process. draw writes its own line
  and dump.

## Consequences

- The filter does less after a fault: it loads nothing from `dbghelp`.
- Windows Error Reporting does not see faults of `draw.exe`.
- Functions of kernel32 are still called through pointers; the fault test
  covers those the filter uses.
