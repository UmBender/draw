---
id: T211
title: Release gate reads the right Windows job
status: ready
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

- **AC-1** — The gate reads the job named as in `ci.yml` (`windows (stable)`). *Test:* `release_requires_the_windows_job` with a fake `gh` that answers with realistic jobs JSON and applies the `--jq` filter it is given (or `release.sh` filters the JSON itself), so a wrong name fails.
- **AC-2** — The name cannot drift again. *Test:* `release_gate_names_the_ci_job` compares the name in `release.sh` with `jobs.windows.name` in `ci.yml`.
- **AC-3** — Missing, failed and pending jobs are still refused, and so is a run where only another job succeeded. *Test:* the cases of `release_requires_the_windows_job`.

## Out of scope

- Making the Windows job green ([[T213 Native fault exit code on Windows]]).

## Files owned

- `scripts/release.sh`
- `tests/ci.rs` (the release gate tests)
- `docs/features/Windows.md`, `docs/features/End-to-end tests.md` (only if they name the gate)
- the ADRs this task writes
- this note

## Subtasks (one commit each)

- [ ] spec — `docs(T211): …`
- [ ] tests — `test(T211): make the release gate test see the job name`
- [ ] behaviour — `fix(T211): …`
- [ ] quality — `chore(T211): pass clippy and rustfmt`
- [ ] docs — `docs(T211): …`

No models step: no new types are expected (say so in the *Log* if that changes).

## Log

- 2026-12-15 — written from the review of the push to `main`; fixes T204 AC-2.
