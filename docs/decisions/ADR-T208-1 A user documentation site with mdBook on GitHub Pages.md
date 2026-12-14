---
id: ADR-T208-1
title: A user documentation site with mdBook on GitHub Pages
status: accepted
kind: decision
date: 2026-12-14
task: T208
builds_on: [ADR-0015, ADR-T154-1]
amends: []
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr, docs, site]
---

# ADR-T208-1 A user documentation site with mdBook on GitHub Pages

## Context

User documentation lives in a 625-line `README.md`; the vault in `docs/` is
for developers. The README is too long to read and cannot grow images or
navigation. The shortcut tables and the configuration flags are the parts
that drift from the app fastest.

## Decision

- The user documentation is an mdBook in `site/` (English only), published at
  `https://umbender.github.io/draw/` (no custom domain) by
  `.github/workflows/site.yml` on a pushed `v*` tag and on
  `workflow_dispatch`. The site documents the released version.
- mdBook is a CI-only tool, never a Cargo dependency. CI downloads the
  official release binary (`v0.5.4`, sha256 checked in the workflow); no
  third-party mdBook action. The Pages actions are pinned by commit SHA like
  every other action. `ci.yml` gets a `site` job that runs `mdbook build` on
  every push without deploying.
- The shortcut tables are generated from `draw_core::core::sheet` into the
  committed `site/src/generated/shortcuts.md`, pulled in with
  `{{#include}}`. A test in `tests/site.rs` renders the tables and fails,
  printing the expected content, when the committed file differs. No extra
  binary and no mdBook preprocessor.
- The content checks (generated tables, every `draw --help` flag on the
  configuration page, install commands, relative links) are ordinary cargo
  tests in `tests/site.rs`, so `scripts/check.sh` runs them without mdBook.
- Theme: mdBook's `coal` as the default plus `site/theme/kanagawa.css`
  (ADR-0015 colours). No template overrides.
- Images are SVGs exported from `.draw` sources in `site/examples/`; the
  owner adds them after this task.

## Alternatives considered

- **An mdBook preprocessor or extra binary for the tables** — one more thing
  to build and pin; a committed file plus a test does the same.
- **A third-party mdBook GitHub action** — an extra supply-chain link; a
  pinned release binary with a checksum is enough.
- **Publishing from `main`** — would document unreleased behaviour.
- **mdbook as a CI-wide gate in `check.sh`** — would force every
  contributor to install it.

## Consequences

Docs stay close to the app: a key or flag change fails a test until the site
is updated. A typo fix needs a manual `workflow_dispatch`, not a release. The
owner must enable Pages (Source: GitHub Actions) once.

## Rollback plan

Delete `site/`, `tests/site.rs`, `site.yml` and the `site` job in `ci.yml`;
record a rollback ADR.
