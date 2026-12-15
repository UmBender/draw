---
id: T215
title: Unsigned rehearsal of the Windows packages
status: ready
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

- **AC-1** — Signing and signature checks run only for `v*` tags, where a missing secret still fails the run. *Test:* `release_windows_signs_every_tag` in `tests/packaging.rs`.
- **AC-2** — Outside a tag nothing is attached to a GitHub release, and the artifact name says `unsigned`. *Test:* `release_windows_rehearsal_publishes_nothing`.
- **AC-3** — The rehearsal runs every Windows packaging test except `release_artifacts_are_signed`, which is skipped by name and only outside a tag. *Test:* `release_windows_rehearsal_skips_only_the_signature_test`.
- **AC-4** — The hardening, size, icon, MSI install/uninstall and `.draw` association tests pass. *Test:* a green manual run on the branch head, with its URL in the *Log*.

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

- [ ] spec — `docs(T215): …`
- [ ] tests — `test(T215): pin the unsigned rehearsal`
- [ ] behaviour — `fix(T215): …`
- [ ] quality — `chore(T215): pass clippy and rustfmt`
- [ ] docs — `docs(T215): …`

No models step: no new types are expected (say so in the *Log* if that changes).

## Log

- 2026-12-15 — written from the review of the push to `main`; validates T193 AC-1 to AC-3 and AC-6. AC-4 (signature) waits for the SignPath secrets.
