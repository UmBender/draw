---
id: T220
title: Publish the Flatpak repository with the site
status: ready
wave: 95
branch: task/T220-publish-the-flatpak-repository
depends_on: []
adrs: []
feature: "[[Documentation site]]"
tutorial: ""
tags: [task, packaging, ci, docs]
---

# T220 Publish the Flatpak repository with the site

## Goal

The `flatpak remote-add` command of the installation page works: the self-hosted Flatpak repository is on GitHub Pages beside the documentation. It closes the open *publish* step of [[T183 Self-hosted Flatpak repository]].

## Known facts (2026-12-16)

- GitHub Pages is enabled since 2026-12-16 with GitHub Actions as its source; `main` and `v*` tags may deploy.
- `site/src/install.md` and `packaging/flatpak/draw.flatpakrepo` point to `https://umbender.github.io/draw/flatpak/`, and `draw.flatpakrepo` there answers 404.
- `.github/workflows/site.yml` uploads only `site/book`. Each deploy replaces the whole site, so the repository must be in the same artifact every time, also in a manual run.
- `scripts/flatpak-repo.sh` writes the repository, the descriptor and the icon to `dist/flatpak-repo/`. No workflow runs it.
- The descriptor has no `GPGKey`.

## Spec

- **AC-1** — `site.yml` builds the Flatpak repository and puts it in the artifact under `flatpak/`, so each deploy has both. *Test:* `tests/site.rs` `site_workflow_publishes_the_flatpak_repository`.
- **AC-2** — After a deploy, `https://umbender.github.io/draw/flatpak/draw.flatpakrepo` answers 200 and the pages of the site still open. Run URL in the *Log*.
- **AC-3** — The two commands of the installation page install draw from the public address, and `flatpak run io.github.UmBender.draw --version` prints the version. Output in the *Log*.
- **AC-4** — An ADR says whether the repository is signed with GPG, and what a user without a signature trusts.
- **AC-5** — A manual run from `main` does not give users an unreleased build as if it were a release; the ADR says which version it publishes.

## Out of scope

- Flathub.
- The AUR, COPR, winget and Scoop packages.

## Files owned

- `.github/workflows/site.yml`
- `scripts/flatpak-repo.sh`, `packaging/flatpak/draw.flatpakrepo`
- `site/src/install.md` (the Flatpak section)
- `tests/site.rs`
- `docs/features/Documentation site.md`
- the ADR this task writes
- this note

## Subtasks (one commit each)

- [ ] spec — `docs(T220): specify publishing the Flatpak repository`
- [ ] tests — `test(T220): pin the Flatpak repository in the site workflow`
- [ ] behaviour — `feat(T220): publish the Flatpak repository with the site`
- [ ] quality — `chore(T220): pass clippy and rustfmt`
- [ ] docs — `docs(T220): describe the published Flatpak repository`

No models step: no new types are expected.

## Log

- 2026-12-16 — written after enabling GitHub Pages: the site is up and the Flatpak address answers 404.
