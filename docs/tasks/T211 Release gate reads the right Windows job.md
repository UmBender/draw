---
id: T211
title: Release gate reads the right Windows job
status: done
wave: 92
branch: task/T211-release-gate-windows-job
depends_on: []
adrs: []
feature: "[[Windows]]"
tutorial: ""
tags: [task, windows]
---

# T211 Release gate reads the right Windows job

## Goal

`scripts/release.sh --check-windows-ci` finds the Windows job of `ci.yml` and passes when that job succeeded.

## Known facts (2026-12-15)

- `release.sh` selects the job with `.name == "windows"`, but the GitHub API returns the display name, `windows (stable)`. The gate therefore reports `missing` even for a green run, and no release can pass it.
- `release_requires_the_windows_job` (`tests/ci.rs`) did not catch it: its fake `gh` ignores `--jq` and prints the conclusion whatever name is asked for.

## Spec

- **AC-1** — The gate reads the job named as in `ci.yml` (`windows (stable)`). *Test:* `release_requires_the_windows_job` with a fake `gh` that answers `gh api` with realistic jobs JSON (`{"jobs":[{"name":"check (stable)",…},{"name":"windows (stable)",…}]}`) and applies the `--jq` filter it is given with the system `jq`, so a wrong name fails. Today the success case fails (red), because the filter asks for `windows`.
- **AC-2** — The name cannot drift again. *Test:* `release_gate_names_the_ci_job` compares the name in `release.sh` (the `select(.name == "…")` string) with `jobs.windows.name` in `ci.yml`.
- **AC-3** — Missing, failed and pending jobs are still refused, and so is a run where only another job succeeded (the `windows (stable)` job absent, another job `success`). *Test:* the cases of `release_requires_the_windows_job` (`missing` run, `failed`, `pending`, `only-other-job`, plus `success`).

Choice: the fake `gh` uses the system `jq` (present on ubuntu runners and dev machines); no `release.sh` change of shape, only the name.

## Out of scope

- Making the Windows job green ([[T213 Native fault exit code on Windows]]).

## Files owned

- `scripts/release.sh`
- `tests/ci.rs` (the release gate tests)
- `docs/features/Windows.md`, `docs/features/End-to-end tests.md` (only if they name the gate)
- the ADRs this task writes
- this note

## Subtasks (one commit each)

- [x] spec — `docs(T211): …`
- [x] tests — `test(T211): make the release gate test see the job name`
- [x] behaviour — `fix(T211): select the Windows job by its display name`
- [x] quality — `chore(T211): pass clippy and rustfmt`
- [x] docs — `docs(T211): record the release gate fix`

No models step: no new types are expected (say so in the *Log* if that changes).

## Log

- 2026-12-15 — written from the review of the push to `main`; fixes T204 AC-2.
- 2026-12-15 — done; no models step (no new types). Status `review`.
- 2026-12-16 — integrated into `main`.
