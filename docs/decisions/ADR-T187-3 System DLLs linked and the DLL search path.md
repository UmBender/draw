---
id: ADR-T187-3
title: System DLLs linked and the DLL search path
status: accepted
kind: decision
date: 2026-12-01
task: T187
builds_on: [ADR-T142-1, ADR-T187-2]
amends: []
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr, windows]
---

# ADR-T187-3 System DLLs linked and the DLL search path

## Context

On Linux draw-sys loads Wayland, X11, EGL and GL with `dlopen`
([[ADR-T142-1 dlopen through libc symbols and TEST markers]]) because any of
them may be missing. On Windows every library draw needs ships with every
supported Windows (10 version 1809 or later, owner's decision of
2026-11-24), and loading a DLL by name from the default search path is a
DLL-planting hole ([[Windows port proposal]] §3.3).

## Decision

1. `kernel32`, `user32`, `shell32`, `ole32`, `dwmapi`, `d3d11` and `dxgi`
   are imported at link time (through the `windows` crate's import
   libraries). Nothing falls back.
2. The first call in `main` on Windows is
   `SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32)`.
3. The only DLL loaded at run time is `dbghelp` for a crash minidump, from
   System32 only.
4. On Windows the preflight checks the Windows version and that a D3D11
   device (or WARP) can be made, not library files
   ([[T192 Windows platform in main and the e2e suite]]).

## Alternatives considered

- **`LoadLibrary` for everything**, as on Linux — a fallback for libraries
  that cannot be missing, and a planting hole to close by hand.

## Consequences

- No DLL is searched in the app's folder or the current directory.
- `dlopen` and `packaging/runtime-libs` stay Linux-only (ADR-T187-6).

## Rollback plan

A rollback ADR and revert of the Windows `main` start-up; the import
tables come from the `windows` crate and need no change.
