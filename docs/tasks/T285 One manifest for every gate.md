---
id: T285
title: One manifest for every gate
status: todo
wave: 149
branch: task/T285-gate-manifest
depends_on: []
adrs: []
feature: ""
tutorial: ""
tags: [task, process]
---

# T285 One manifest for every gate

## Goal

The quality steps live in six scripts and four workflows, and each place runs a different
subset. Coverage is checked only after a push, so `main` goes red in CI after the merge. One
file says what runs at each stage, and a test proves that each stage runs all of it.

## Spec

- **AC-1** — `quality/gates.toml` lists every gate with its id, command, stages (`task`, `integration`, `ci`, `nightly`, `release`), platform and the failure that justified it. `scripts/gates.sh <stage>` runs them, goes on after a failure and ends with a table of results and seconds. *Test:* `tests/gates.rs` with stand-in commands.
- **AC-2** — `task` is `check.sh`. `integration` adds coverage, e2e on Wayland and X11, and `android.sh check`. `nightly` adds fuzz, soak, sanitizers and perf. *Test:* `tests/gates.rs`.
- **AC-3** — Every `scripts/*.sh` that checks something, and every job of `ci.yml` and `nightly.yml`, is in the manifest, and every gate is used by a stage that runs somewhere. A script left out fails the test. *Test:* `tests/gates.rs`.
- **AC-4** — Each run writes `.evidence/<sha>-<stage>.json` (git-ignored) with the commit, whether the tree was clean, and each gate with its result and seconds. `scripts/gates.sh verify <stage>` fails without clean green evidence for `HEAD`. *Test:* `tests/gates.rs`.
- **AC-5** — Coverage only fails on a fall. A rise prints the new value and passes; the integration stage records it with `--update`. *Test:* the coverage cases of `tests/ci.rs`.
- **AC-6** — `docs/process/Quality Gates.md` and `Parallel Execution.md` point to the manifest instead of repeating it, and the integrator runs `integration` before marking anything `done`.

No new crate: read the TOML subset in the script and the test by hand, as `tests/deps.rs` does.

## Out of scope

- Any change of behaviour the criteria do not name.

## Files owned

- `quality/gates.toml`, `scripts/gates.sh`, `tests/gates.rs`, `tests/ci.rs`, `scripts/coverage.sh`, `.gitignore`
- `.github/workflows/ci.yml`, `.github/workflows/nightly.yml`
- `docs/process/Quality Gates.md`, `docs/process/Parallel Execution.md`

## Subtasks (one commit each)

- [ ] spec — `docs(T285): …`
- [ ] tests — `test(T285): …`
- [ ] models — `feat(T285): …`
- [ ] behaviour — `feat(T285): …`
- [ ] quality — `chore(T285): …`
- [ ] docs — `docs(T285): …`

## Log
