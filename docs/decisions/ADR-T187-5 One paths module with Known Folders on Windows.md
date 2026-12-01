---
id: ADR-T187-5
title: One paths module with Known Folders on Windows
status: accepted
kind: decision
date: 2026-12-01
task: T187
builds_on: [ADR-T47-1, ADR-T94-1, ADR-T187-2]
amends: [ADR-T47-1, ADR-T94-1]
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr, windows]
---

# ADR-T187-5 One paths module with Known Folders on Windows

## Context

Seven sites read `HOME` or `XDG_STATE_HOME`: the save, the PNG and SVG
exports, the snapshot and the autosave in `app.rs`, the crash log in
`crash.rs` and the diagnostics log in `diag`. Windows has neither
variable, and its folders come from the shell, not from the environment
([[Windows port proposal]] §3.8). The owner chose `Documents\draw` for
saves and exports (§8a).

## Decision

1. `shell::paths` answers two questions, once per OS:
   - `state_dir()` — autosave, snapshots, diagnostics log and dumps, crash
     log. Linux: `$XDG_STATE_HOME/draw` when that is absolute, else
     `$HOME/.local/state/draw` (today's rule of
     [[ADR-T47-1 Flight recorder and capped session log]]). Windows:
     `%LOCALAPPDATA%\draw` from `FOLDERID_LocalAppData`.
   - `files_dir()` — saves (`draw-<date>-<time>.draw`) and PNG and SVG
     exports. Linux: `$HOME` when set and not empty (today's rule).
     Windows: `Documents\draw` from `FOLDERID_Documents`, created when
     missing.
2. No other source file reads `HOME` or `XDG_STATE_HOME`; a source guard
   test checks it.
3. The Known Folders call (`SHGetKnownFolderPath`) lives in
   `draw-sys/src/win32/folders.rs` behind a safe function, because the root
   crate forbids `unsafe`. Environment variables are never used on
   Windows.
4. The `0600` mode of the autosave
   ([[ADR-T94-1 Autosave captured on input and written off the frame]]) is
   Linux-only: `%LOCALAPPDATA%` is private to the user already.
5. On Linux the change is a cleanup: one place instead of seven, the same
   paths and messages.

## Alternatives considered

- **`%USERPROFILE%` and `%APPDATA%` from the environment** — can be unset
  or redirected wrongly; Known Folders is the documented source.
- **The profile folder for saves**, as `$HOME` on Linux — refused by the
  owner (§8a).

## Consequences

- One function to change when a new OS comes.
- Retrying a write on a sharing violation (antivirus, indexer) is left to
  [[T192 Windows platform in main and the e2e suite]].

## Rollback plan

The sites call `paths` only; a rollback inlines the Linux rule again and
reverts the T187 commits that added `paths.rs`.
