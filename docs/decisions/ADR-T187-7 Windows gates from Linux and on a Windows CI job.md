---
id: ADR-T187-7
title: Windows gates from Linux and on a Windows CI job
status: accepted
kind: decision
date: 2026-12-01
task: T187
builds_on: [ADR-T77-1, ADR-T187-6]
amends: []
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr, windows]
---

# ADR-T187-7 Windows gates from Linux and on a Windows CI job

## Context

Nobody on the project runs Windows; the owner's answer 7 of
[[Windows port proposal]] §8a is that Windows tests run only on a GitHub
Actions Windows job, on pushed task branches. Git for Windows checks text
out with CRLF by default, which changes the snapshot goldens and fixtures.

## Decision

1. **Windows clippy from Linux.** `scripts/check.sh` runs
   `cargo clippy --target x86_64-pc-windows-msvc --workspace --all-targets -- -D warnings`
   as the gate `clippy-windows`, after the Linux clippy. When the target's
   standard library is not in `rustc --print sysroot`, the gate is skipped
   with a line that says how to install it
   (`rustup target add x86_64-pc-windows-msvc`); the `gates` CI job
   installs the target, so CI never skips it.
2. **A `windows` job** in `ci.yml` runs `scripts/check.ps1` on
   `windows-latest` with stable Rust.
3. **`scripts/check.ps1`** runs the gates of `check.sh` with the same
   commands, minus the Linux-only ones: `clippy-windows` (clippy on
   Windows is already for Windows) and `compile-fail` (a bash script over
   Linux-only code). It has no `systemd-run` caps (ADR-T187-6).
   `tests/ci.rs` fails when the two lists differ.
4. **`.gitattributes`** keeps LF on every text file
   (`* text=auto eol=lf`) and marks the binary files (`png`, `ppm`, `ttf`,
   `otf`) `binary`, so a Windows checkout reads the same bytes.

## Alternatives considered

- **Fail `check.sh` when the target is missing** — would break the nightly
  `check.sh --fuzz` job, which installs no Windows target, and a fresh
  machine before `rustup target add`.
- **Windows tests only in a release workflow** — too late to find a
  compile error.

## Consequences

- Every local check catches Windows compile errors and lints.
- The red and green states of a Windows task are shown by the Windows job
  of its pushed branch.

## Rollback plan

Remove the gate, the job, `check.ps1` and `.gitattributes`; Linux is
unaffected.
