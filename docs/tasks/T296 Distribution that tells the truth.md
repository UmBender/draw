---
id: T296
title: Distribution that tells the truth
status: todo
wave: 149
branch: task/T296-honest-distribution
depends_on: [T295]
adrs: []
feature: ""
tutorial: ""
tags: [task, process]
---

# T296 Distribution that tells the truth

## Goal

The README says to download packages from the releases page, and the repository has no release.
The install page lists channels that were never published. Meanwhile 791 commits wait since 2.0.2
(2026-11-27). Say what exists, and make a release something a workflow can do.

## Spec

- **AC-1** — `packaging/channels.toml` lists each channel (GitHub release per package kind, Flatpak repository, AUR, COPR, nix, winget, Scoop, Android) with `status = "published" \| "recipe"` and its address. The README and `site/src/install.md` say "published" only for those; the others are "build it yourself". *Test:* `tests/packaging.rs`.
- **AC-2** — `scripts/channels-check.sh` asks each published address for an answer. It is in `nightly`, and it is the only gate that needs the network. *Test:* `tests/gates.rs` with a stand-in `curl`.
- **AC-3** — `.github/workflows/release.yml` runs on a `v*` tag: the `release` stage, then the Linux packages and the Android APK, with checksums and a **draft** release whose notes are the section of `CHANGELOG.md`. The Windows files go to the same draft, and without signing secrets they are attached and named unsigned instead of failing. *Test:* `tests/ci.rs`.
- **AC-4** — `scripts/release.sh --dry-run` also fails when the changelog section is empty, the version did not change, or a fixture of the current file version is missing. *Test:* `tests/ci.rs`.
- **AC-5** — `docs/process/Release.md` is the checklist of the owner: what is automatic, what needs an account, and how to take a release back.

Nothing here can run on GitHub from the batch. The *Log* lists what the owner must see pass once.

## Out of scope

- Publishing anything, creating a tag, or the Flatpak repository, which is [[T220 Publish the Flatpak repository with the site]].

## Files owned

- `packaging/channels.toml`, `README.md`, `site/src/install.md`, `scripts/{release,channels-check}.sh`, `.github/workflows/`
- `tests/packaging.rs`, `tests/ci.rs`, `tests/gates.rs`, `quality/gates.toml`, `docs/process/Release.md`

## Subtasks (one commit each)

- [ ] spec — `docs(T296): …`
- [ ] tests — `test(T296): …`
- [ ] models — `feat(T296): …`
- [ ] behaviour — `feat(T296): …`
- [ ] quality — `chore(T296): …`
- [ ] docs — `docs(T296): …`

## Log
