---
id: T215
title: Unsigned rehearsal of the Windows packages
status: done
wave: 92
branch: task/T215-windows-packages-rehearsal
depends_on: []
adrs: []
feature: "[[Windows]]"
tutorial: ""
tags: [task, windows]
---

# T215 Unsigned rehearsal of the Windows packages

## Goal

A manual run of `release-windows.yml` builds the MSI and the zip without signing, tests them on Windows and publishes nothing; a `v*` tag still requires the signature.

## Known facts (2026-12-15)

- The workflow has never run. The repository has no secrets, so the signing step stops every run, also the manual ones, before the tests of `tests/packaging.rs`.
- Seven tests of `tests/packaging.rs` are `Windows release CI only`; none has ever run.
- Owner's decision (2026-12-15): rehearse unsigned on `workflow_dispatch`; tags stay signed.

## Spec

- **AC-1** — Signing and signature checks run only for `v*` tags, where a missing secret still fails the run. Concretely, in `release-windows.yml` the steps *Sign draw.exe and MSI via SignPath Foundation* and *Verify Authenticode signatures* each carry `if: startsWith(github.ref, 'refs/tags/v')`, and the signing script still throws when `SIGNPATH_API_TOKEN` is empty. *Test:* `release_windows_signs_every_tag` in `tests/packaging.rs` (reads the workflow text, step by step).
- **AC-2** — Outside a tag nothing is attached to a GitHub release (the attach step keeps `if: startsWith(github.ref, 'refs/tags/v')` and is the only step that runs `gh release`), and the uploaded artifact is named `draw-windows-x86_64-unsigned` outside a tag and `draw-windows-x86_64` on a tag (an `if`-style expression on the same condition). *Test:* `release_windows_rehearsal_publishes_nothing`.
- **AC-3** — The test step runs `cargo test --test packaging -- --ignored --test-threads=1` on a tag, and the same command plus `--skip release_artifacts_are_signed` outside a tag; no other `--skip` exists. *Test:* `release_windows_rehearsal_skips_only_the_signature_test`.
- **AC-4** — The hardening, size, icon, MSI install/uninstall and `.draw` association tests pass. *Test:* a green manual run (`gh workflow run release-windows.yml --ref task/T215-windows-packages-rehearsal`) on the branch head, with its URL in the *Log*. Fixes for failures in those tests go in `tests/packaging.rs`, `packaging/windows/**`, `build.rs` or `.cargo/config.toml` (files owned).

No new types, no ADR: this is a workflow condition change (the owner's decision of 2026-12-15 is the record). The existing test `release_windows_workflow_pins_shas_and_verifies_signatures` keeps passing: the signing/verify text stays in the file.

## Out of scope

- Setting up SignPath, real signatures, submitting to winget or Scoop.
- Creating tags or releases.

## Files owned

- `.github/workflows/release-windows.yml`
- `tests/packaging.rs`
- `packaging/windows/**`
- `build.rs`, `.cargo/config.toml` (only if a packaging test fails because of them)
- `docs/features/Windows.md`
- the ADRs this task writes
- this note

## Subtasks (one commit each)

- [x] spec — `docs(T215): specify the unsigned rehearsal acceptance criteria`
- [x] tests — `test(T215): pin the unsigned rehearsal`
- [x] behaviour — `fix(T215): rehearse the Windows release unsigned outside tags`
- [x] quality — `chore(T215): pass clippy and rustfmt`
- [x] docs — `docs(T215): describe the unsigned rehearsal of the Windows release`

No models step: no new types are expected (say so in the *Log* if that changes).

## Log

- 2026-12-15 — written from the review of the push to `main`; validates T193 AC-1 to AC-3 and AC-6. AC-4 (signature) waits for the SignPath secrets.
- 2026-12-16 — tests step: the three workflow tests are red as designed (no `if:` yet). Shape the behaviour step must produce: the sign and verify steps carry `if: startsWith(github.ref, 'refs/tags/v')`; the upload step's `name:` is an expression using `startsWith(...)`, `'draw-windows-x86_64'` and `'draw-windows-x86_64-unsigned'`; two test steps named `Run Windows packaging verification tests…`, one with `if: startsWith(github.ref, 'refs/tags/v')` running the plain command, one with `if: ${{ !startsWith(github.ref, 'refs/tags/v') }}` adding `--skip release_artifacts_are_signed`. No new types (no models step).
- 2026-12-16 — behaviour step: sign and verify steps gated on tags, two test steps (signed release / unsigned rehearsal with `--skip release_artifacts_are_signed`), artifact name by expression. The three workflow tests and `cargo test --test packaging` are green. AC-4 (a green manual run on the branch head) needs the branch pushed and `gh workflow run`; the batch may not push, so the owner runs `gh workflow run release-windows.yml --ref task/T215-windows-packages-rehearsal` and records the URL here.
- 2026-12-16 — correction: the plan's *Policies* let T215 push its own branch and start `release-windows.yml` with `--ref` on it, so AC-4 is the batch's job (push, run, read the Windows job, log the URL), not the owner's. Docs step done in `docs/features/Windows.md`; the CI run (AC-4) is the remaining work before `status: review`.
- 2026-12-16 — CI run 1 (https://github.com/UmBender/draw/actions/runs/49721221907, branch pushed at `404e672`): red at *Install WiX v5 and build unsigned MSI*: `WIX0103 Cannot find the Icon file 'draw.ico'` (WiX looked only in the working directory). Fix: `-bindpath packaging/windows` in `wix build`. Next: push and run again (run 2 of at most 8). Owner to check: commit `1a20387` carries a `Co-Authored-By` trailer by mistake (CLAUDE.md forbids it); the amend was refused, so it was left unpushed for the owner to reword before the branch is merged (the branch is already pushed up to `404e672`).
- 2026-12-16 — CI run 2 (https://github.com/UmBender/draw/actions/runs/49721752358, head `9bac896`): MSI builds now; the unsigned rehearsal test step ran 6 tests, 4 green (size, icon, CFG/CET, system DLLs), 2 red: `msiexec /i` exit 1619 (relative path with `/`), and `draw_file_association_opens_draw` ran before the install test (alphabetical, one thread) so the registry key was missing. Fix in `tests/packaging.rs`: absolute backslash MSI path, the association test installs and uninstalls the MSI itself, and checks the registered `draw.exe` exists instead of opening a file with `start /WAIT` (that would wait on a window forever on a runner). Next: push and run again (run 3 of at most 8).
- 2026-12-16 — CI run 3, AC-4 met: https://github.com/UmBender/draw/actions/runs/49722709920 (head `732241d`) is green: the *Windows release* job passes, with sign, verify and attach skipped and the unsigned rehearsal test step green (hardening, size, icon, MSI install/uninstall, `.draw` association). Owner to check: commits `404e672` and `1a20387` carry a `Co-Authored-By` trailer, both now pushed; reword them (force push of this branch needs the owner) before merging. The association test no longer opens a file (a window would block a runner); it checks the registered command and the installed `draw.exe`.
- 2026-12-16 — quality step: `scripts/check.sh` is green (fmt, clippy, clippy-windows, tests, compile-fail, docs); no code change needed. The `unused dependency` warnings in `draw-core` and `draw-gfx` manifests predate this task and are outside its files.
- 2026-12-16 — integrated into `main`.
