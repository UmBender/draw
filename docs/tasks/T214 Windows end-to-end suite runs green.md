---
id: T214
title: Windows end-to-end suite runs green
status: ready
wave: 94
branch: task/T214-windows-e2e-green
depends_on: [T218]
adrs: []
feature: "[[Windows]]"
tutorial: ""
tags: [task, windows]
---

# T214 Windows end-to-end suite runs green

## Goal

The `e2e-windows` job of the nightly workflow runs the suite against `draw.exe` and passes.

## Known facts (2026-12-15)

- The job was merged with T204 but has never run: the last nightly was before the merge.
- Its checkout lacks what the `windows` job of `ci.yml` has (`core.protectNTFS false` and a sparse checkout without the T152 note, whose name has a `*`), so it is expected to fail before any test.
- `run_all` runs every folder of `tests/e2e/`, including cases that need Unix: `launch-sigint`, `regression-T79-no-keymap`.
- `export-view` writes to the Windows documents folder, not under a test `HOME`.
- An unmerged earlier T204 is on `origin/task/T204-windows-e2e-suite-and-release-gate` (11 commits, ADR-T204-1 and ADR-T204-2). It may be read for ideas; the harness on `main` is the one to fix.

## Spec

- **AC-1** — The job checks the repository out on Windows. *Test:* `nightly_windows_job_checks_out_like_ci` in `tests/ci.rs`.
- **AC-2** — Cases that cannot run on Windows are skipped by an explicit list with a reason each, printed by the run. *Test:* `windows_skips_are_listed_with_a_reason` (*all*): every name is an existing case, and the reason is not empty.
- **AC-3** — Every other case passes against the shared `expected.snap`. *Test:* `e2e_windows_every_case` (Windows).
- **AC-4** — A pixel golden `*.d3d11.*` is added only where D3D11 differs from the shared golden in anti-aliasing; each is listed in the *Log* for the owner to look at. *Test:* `e2e_windows_every_case`.
- **AC-5** — The `end-to-end (Windows)` job is green on the branch head, with the run URL in the *Log*.

## Out of scope

- New cases or app features.
- The other nightly jobs: `end-to-end` stays red here until [[T212 End-to-end export case follows the files folder]] is merged.
- The `windows (stable)` job, red until [[T213 Native fault exit code on Windows]] is merged.

## Files owned

- `.github/workflows/nightly.yml` (the `e2e-windows` job)
- `scripts/e2e.ps1`
- `tests/e2e_windows.rs`, `tests/common/e2e.rs`
- `tests/e2e/**` (only new `*.d3d11.*` goldens)
- `tests/ci.rs` (the nightly tests)
- `src/shell/diag/e2e.rs` (the frame read-back)
- `docs/features/End-to-end tests.md`
- the ADRs this task writes
- this note

## Subtasks (one commit each)

- [ ] spec — `docs(T214): …`
- [ ] tests — `test(T214): pin the Windows checkout and the skip list`
- [ ] behaviour — `fix(T214): …`
- [ ] quality — `chore(T214): pass clippy and rustfmt`
- [ ] docs — `docs(T214): …`

No models step: no new types are expected (say so in the *Log* if that changes).

## Log

- 2026-12-15 — written from the review of the push to `main`; validates T204 AC-1.
