---
id: T204
title: Windows e2e suite and release gate
status: todo
wave: 83
branch: task/T204-windows-e2e-suite-and-release-gate
depends_on: [T203]
adrs: []
feature: "[[Windows]]"
tutorial: ""
tags: [task, windows]
---

# T204 Windows e2e suite and release gate

## Goal

The end-to-end suite passes on the Windows CI job against `draw.exe`, and
`scripts/release.sh` refuses a tag whose Windows job did not pass.

## Known facts (2026-11-24)

- Decisions: [[Windows port proposal]] §3.9 and §4.
- The e2e suite of [[T75 End-to-end test suite]] drives the app in a
  headless sway and takes screenshots with `grim`. On Windows the
  harness drives `draw.exe` with `SendInput` and reads snapshots and
  pixels through the app's own e2e hooks (`--e2e-dump`, `--e2e-idle`
  and a new frame read-back hook). Same case folders, per-backend pixel
  goldens where D3D11 and GL differ.
- The release gate of [[T129 Release gate with end-to-end on X11 and Wayland]]
  adds the Windows job's result for the tagged commit.
- Windows tests run only on the Windows CI job (proposal, question 7).

## Spec

Draft; the spec step names the final tests.

- **AC-1** — The e2e cases pass on Windows. Test: `e2e_windows_every_case`
  (ignored outside its script, like `e2e_every_case`).
- **AC-2** — `scripts/release.sh` refuses a tag whose Windows job did
  not pass. Test: `release_requires_the_windows_job` (`tests/ci.rs`).


## Out of scope

- `main`, console, manifest, preflight ([[T192 Windows platform in main and the e2e suite]]).
- Clean exit and crash dump ([[T203 Windows clean exit and crash dump]]).
- Installer and signing ([[T193 Windows installer, signing and packages]]).

## Files owned

- `src/shell/diag/e2e.rs`, `src/shell/options.rs`, `src/shell/app.rs`, `src/main.rs` (the frame read-back hook `--e2e-frame` only)
- `tests/e2e_windows.rs` (new), `tests/common/**`, `tests/e2e/**`
  (per-backend goldens), `tests/ci.rs`
- `scripts/e2e.ps1` (new), `scripts/release.sh`,
  `.github/workflows/ci.yml`, `.github/workflows/nightly.yml`
- `docs/features/End-to-end tests.md` (the Windows harness)
- the ADRs this task writes
- this note

## Subtasks (one commit each)

- [ ] spec — `docs(T204): specify the Windows e2e suite and release gate`
- [ ] tests — `test(T204): add failing tests for the Windows e2e suite`
- [ ] models — `feat(T204): add the Windows e2e harness types`
- [ ] behaviour — `feat(T204): run the e2e suite on Windows and gate the release`
- [ ] quality — `chore(T204): pass clippy and rustfmt`
- [ ] docs — `docs(T204): document the Windows harness`

## Log

- 2026-12-02 — split out of T192 (batch size gate): its e2e suite and release gate.
- 2026-12-14 — BLOCKED (batch): implementing the frame read-back hook requires editing files outside *Files owned*: `src/shell/options.rs` (add `frame` to `E2eFiles` and parse `--e2e-frame`), `src/shell/app.rs` (read back the rendered frame and pass it to `e2e::Hooks` in `answer_sync`), and `src/main.rs` (add `--e2e-frame` to `help_hides_the_test_flags`). Recommended fix: add `src/shell/options.rs`, `src/shell/app.rs`, and `src/main.rs` to *Files owned* in `docs/tasks/T204 Windows e2e suite and release gate.md` (or widen *Policies* in `.batch/plan.md`).
- 2026-12-14 — owner: widened *Files owned* to include `src/shell/options.rs`, `src/shell/app.rs`, and `src/main.rs` (for the `--e2e-frame` read-back hook only).
