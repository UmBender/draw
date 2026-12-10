---
id: ADR-T208-1
title: User documentation site with mdBook on GitHub Pages
status: accepted
kind: decision
date: 2026-12-09
task: T208
builds_on: ["[[ADR-0015 Kanagawa Dragon theme]]", "[[ADR-T113-1 Shortcut sheet as a second modal overlay]]"]
amends: []
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr]
---

# ADR-T208-1 User documentation site with mdBook on GitHub Pages

## Context

The README holds all user documentation (625 lines): features, install methods,
keyboard reference, recipes and configuration. `docs/` is the developer vault and
is not written for users. Hand-copied shortcut tables and flag lists drift from the
app.

## Decision

- A user site lives in `site/` and is built with **mdBook**. mdBook is a CI-only
  tool, not a Cargo dependency: the workflows download the official release binary
  of a fixed version and check its sha256. `scripts/check.sh` does not need it.
- GitHub Pages serves it at `https://umbender.github.io/draw/`. It is published
  when a `v*` tag is pushed, or by hand (`workflow_dispatch`), so it describes the
  released version. Every push builds it without publishing (`site` job in
  `ci.yml`).
- The shortcut tables are generated from `draw_core::core::sheet` into the
  committed `site/src/generated/shortcuts.md`. The generator is a function in
  `tests/site.rs`; the test fails when the committed file differs and prints the
  expected content.
- The content checks (flags of `draw --help`, install commands, links between
  pages, image sources) are cargo tests in `tests/site.rs`.
- The theme is mdBook's `coal` plus a small stylesheet with the Kanagawa Dragon
  colours; no template overrides.

## Alternatives considered

- **Publish the vault** — written for developers; users do not need tasks and ADRs.
- **Zola, Docusaurus or another generator** — more configuration or a JavaScript
  toolchain for a handful of Markdown pages.
- **An mdBook preprocessor or a generator binary for the tables** — more code than
  one test that compares a committed file.
- **A third-party mdBook action** — one more party to trust; a checked download is
  a few lines.
- **Publish on every push to `main`** — would document unreleased work.

## Consequences

- A binding change fails `tests/site.rs` until the generated file is updated.
- A new flag in `--help` fails the tests until the configuration page names it.
- mdBook upgrades change the version and the sha256 in both workflows together.
- Once, the owner enables *Settings → Pages → Source: GitHub Actions*. If the
  `github-pages` environment only allows the default branch, `v*` tags must be
  added to its deployment rules.
- `site.yml` needs `pages: write` and `id-token: write`; `ci.yml` stays read-only.

## Rollback plan

Revert the task's commits (`site/`, `tests/site.rs`, `site.yml`, the `site` job),
disable Pages, and record a rollback ADR. The README keeps its content until T209.
