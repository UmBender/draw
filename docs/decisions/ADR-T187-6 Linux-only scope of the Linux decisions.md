---
id: ADR-T187-6
title: Linux-only scope of the Linux decisions
status: accepted
kind: decision
date: 2026-12-01
task: T187
builds_on: [ADR-T187-2, ADR-T187-3]
amends: [ADR-T142-1, ADR-T145-1, ADR-T48-1, ADR-T27-1, ADR-T27-2, ADR-T77-1]
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr, windows]
---

# ADR-T187-6 Linux-only scope of the Linux decisions

## Context

Several decisions were taken when only Linux was planned. Their text says
"draw" and means "draw on Linux". The Windows port keeps them for Linux and
needs to know where they stop ([[Windows port proposal]] §6).

## Decision

1. These decisions hold **on Linux only**:
   - [[ADR-T142-1 dlopen through libc symbols and TEST markers]] — `dlopen`
     is Linux-only; the `// TEST:` markers and the safe-wrapper rules hold
     on every OS.
   - [[ADR-T145-1 GL context, function table and Gpu over OpenGL ES 3.0]] —
     Direct3D 11 on Windows (ADR-T187-1).
   - [[ADR-T48-1 Signal handling in the vendored miniquad]] — signals are
     Linux-only; Windows gets console and session-end handlers in
     [[T192 Windows platform in main and the e2e suite]].
   - [[ADR-T27-1 Build in an AlmaLinux 8 container for a glibc 2.28 floor]]
     and [[ADR-T27-2 Package formats from one staging tree and one library list]]
     — Windows builds on the MSVC runner and packages in
     [[T193 Windows installer, signing and packages]].
   - [[ADR-T77-1 Test gates run in capped low-priority scopes]] — the
     `systemd-run` caps are Linux-only; `scripts/check.ps1` runs without
     them.
2. **In code**, Linux-only means `#[cfg(target_os = "linux")]`: the
   `draw-sys` modules `egl`, `glx`, `loader`, `signal`, `wayland`, `x11`;
   `draw-gfx`'s `gpu::gl`; the shell's `gpu_native` and `preflight`; the
   native runs and signals of `main.rs`; the tests that need them
   (`#![cfg(target_os = "linux")]` at the top of a test file). Windows
   code is `#[cfg(windows)]`.
3. **Until [[T192 Windows platform in main and the e2e suite]]**, `draw`
   built for any OS but Linux runs `--help`, `--version`, `--from-md`,
   `--report` and `--trace-export`, and starting the app prints that the
   Windows window is not ready yet and exits with status 1.

## Alternatives considered

- **`cfg(unix)`** — would claim the Wayland and X11 code builds on macOS
  and the BSDs, which nobody tests.
- **`cfg(not(windows))`** — the same claim, worded the other way.

## Consequences

- Linux builds and behaves as before.
- A new Linux-only file must carry the `cfg`, or the Windows clippy of
  `check.sh` fails (ADR-T187-7).

## Rollback plan

Remove the `cfg` lines; the Linux build does not change.
