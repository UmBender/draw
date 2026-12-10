---
id: ADR-T204-1
title: Windows e2e through a PowerShell input server and a frame read-back
status: accepted
kind: decision
date: 2026-12-10
task: T204
builds_on: [ADR-T75-1]
amends: []
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr, windows, e2e]
---

# ADR-T204-1 Windows e2e through a PowerShell input server and a frame read-back

## Context

The e2e suite ([[ADR-T75-1 Headless sway session for end-to-end tests]])
drives `draw` in a headless sway with `wtype`/virtual pointer and takes
screenshots with `grim`. None of that exists on Windows. The Windows port
proposal (§3.9) asks for `SendInput` and for snapshots and pixels read
through the app's own e2e hooks. The crate has no Windows API dependency,
and test code must not add `unsafe` or a dependency.

## Decision

- **Input**: `scripts/e2e.ps1 -Serve` is a line server on stdin/stdout.
  It loads `SendInput`, `SetWindowPos`, `PostMessage` and
  `ClientToScreen` with `Add-Type` (P/Invoke) and answers every line
  with `ok` or `error <why>`. Commands: `attach <pid>`, `move x y`
  (client coordinates), `down|up left|right|middle`, `wheel <notches>`
  (positive is up), `key down|up <vk>`, `text <text>` (Unicode
  `SendInput`), `resize w h` (client size), `close` (`WM_CLOSE`). The
  harness `tests/e2e_windows.rs` keeps one server for the whole run, so
  Rust stays free of `unsafe` and of new dependencies.
- **Frame**: on Windows the e2e hooks also read the drawn frame back
  before the swap and write it as a binary PPM next to the idle file
  (`frame_file(idle)` = the idle path with the `ppm` extension), before
  the idle count. The harness compares that file instead of a `grim`
  screenshot. Off Windows the read-back is off, so the Linux suite is
  unchanged.
- **Cases**: the same `tests/e2e/<case>/` folders and `input` format.
  A case whose `input` uses `sigint` or `end-keyboard` (no Windows
  meaning) is skipped and listed. A golden that differs on Windows is
  `<stem>.d3d11.<ext>` beside the shared one, which Linux ignores.
- **Time limit**: every `draw.exe` a case starts is killed after
  `CASE_LIMIT` and the case fails (owner decision of the batch plan).
- **Release gate**: `scripts/release.sh` runs a first step `windows`
  that asks `gh` for the CI run of `HEAD` and refuses unless its
  `windows (stable)` job concluded `success`.

## Alternatives considered

- **`windows-sys` in dev-dependencies and `SendInput` from Rust** — a new
  dependency and `unsafe` in tests; both need the owner.
- **Screen capture with PowerShell (`CopyFromScreen`)** — reads the
  desktop, not the frame, so it races the swap and the cursor.
- **A new `--e2e-frame` option** — needs `options.rs` and `app.rs`, which
  this task does not own; the path is derived from `--e2e-idle` instead.

## Consequences

- One PowerShell process per run; a step costs a pipe round trip.
- Windows pixel goldens are made in CI (`DRAW_UPDATE_SNAPSHOTS=1` and the
  uploaded `target/e2e`), not on the owner's Linux machine.
- The release needs `gh` logged in and a finished CI run for the tagged
  commit.

## Rollback plan

Revert the T204 commits: the read-back is behind `cfg(windows)`, the
harness is its own test file, and the release step is one line.
