---
id: T217
title: Test gates report every failure and stop hung runs
status: done
wave: 93
branch: task/T217-gates-report-every-failure
depends_on: [T213]
adrs: []
feature: ""
tutorial: ""
tags: [task, ci, windows]
---

# T217 Test gates report every failure and stop hung runs

## Goal

One red run shows every failing test program, not only the first, and a hung test on Windows ends the CI job after 20 minutes instead of 60.

## Known facts (2026-12-16)

- `cargo test` stops after the first test program that fails. On Windows, `tests/windows_process.rs` failed first, so the dump tests of `draw-sys` did not run until T213 fixed it; then they hung (CI run 49709247136, cancelled at the 60-minute limit of the job).
- All 9 CI runs of `main` from 2026-12-11 to 2026-12-15 are red on Windows, with several causes one after the other.
- Windows jobs that were not cancelled took about 3 to 5 minutes in the runs that were timed.
- `ci_has_a_windows_job_with_the_gates` in `tests/ci.rs` pins the command of the `tests` gate; `check_ps1_and_check_sh_run_the_same_gates` keeps the two scripts equal.

## Spec

- **AC-1** — The `tests` gate of `scripts/check.sh` and `scripts/check.ps1` runs `cargo test --workspace --all-targets --no-fail-fast`. *Tests:* `tests/ci.rs` `ci_has_a_windows_job_with_the_gates` (updated), `check_ps1_and_check_sh_run_the_same_gates` (unchanged).
- **AC-2** — A failing `tests` gate still fails the script, and the later gates do not run. *Test:* `tests/ci.rs` `gates_stop_when_the_tests_fail`.
- **AC-3** — The `./scripts/check.ps1` step of the `windows` job has `timeout-minutes: 20`; the job keeps 60. *Test:* `tests/ci.rs` `ci_windows_gates_have_a_time_limit`.
- **AC-4** — A CI run on the branch head is green on Windows, with its URL and the time of the step in the *Log*. Raise the limit if the step takes more than 10 minutes, and say so there.

## Out of scope

- Running the other gates after one fails: a format or clippy error still hides the tests.
- A time limit per test.
- Branch protection on `main`: a repository setting, for the owner.
- `nightly.yml` and `release-windows.yml`.

## Files owned

- `scripts/check.sh`
- `scripts/check.ps1`
- `.github/workflows/ci.yml` (the `windows` job)
- `tests/ci.rs` (the gate tests)
- `docs/process/Quality Gates.md`
- this note

## Subtasks (one commit each)

- [x] spec — `docs(T217): specify full test reports and the Windows time limit`
- [x] tests — `test(T217): pin --no-fail-fast and the time limit`
- [x] behaviour — `fix(T217): report every failing test program and stop hung runs`
- [x] quality — `chore(T217): pass clippy and rustfmt`
- [x] docs — `docs(T217): describe the test gate`

No models step: no new types are expected.

## Log

- 2026-12-16 — docs step done (`Quality Gates.md`); `scripts/check.sh` green. AC-4 (green Windows CI run, step time) is open: the batch must not push, so the owner pushes the branch and records the run URL and step time here.
- 2026-12-16 — written from the review of the Windows CI failures. T213 (the hang and the fault test) is in `main`. T214 also edits `tests/ci.rs`, in other tests, so the two do not wait for each other.
- 2026-12-16 — merged into `main`; stays in `review` until the CI run of `main` settles AC-4.
- 2026-12-16 — AC-4: the CI run of `main` on `6be11b4` is green: https://github.com/UmBender/draw/actions/runs/49894346566. The `check.ps1` step of `windows (stable)` took 2m39s, so the limit stays at 20 minutes.
