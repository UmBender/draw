---
title: Documentation site
task: "[[T208 Documentation site]]"
adrs: [ADR-T208-1]
tutorial: ""
shortcuts: []
tags: [feature, docs, site]
---

# Documentation site

## What it does

Publishes user documentation for `draw` as an mdBook site at `https://umbender.github.io/draw/`. It covers installation, quick start, keyboard shortcuts, text and formulas, recipes, configuration, limitations, and contributing, styled with mdBook's `coal` theme and Kanagawa Dragon accents (`site/theme/kanagawa.css`).

## How to use

| Action | Command / trigger |
|--------|-------------------|
| Build locally (requires `mdbook`) | `mdbook build site` |
| Verify site content and links | `cargo test --test site` |
| Publish a release | Push a `v*` tag (runs `.github/workflows/site.yml`) |
| Republish manually | Run `site.yml` via `workflow_dispatch` |

## How it works

- Book source lives in `site/src/` with `site/book.toml` and `site/src/SUMMARY.md`.
- Shortcut tables are rendered from `draw_core::core::sheet` (`sheet::pages()` per `Topic::ALL`) into `site/src/generated/shortcuts.md` and included in `site/src/shortcuts.md` via `{{#include generated/shortcuts.md}}`.
- `tests/site.rs` verifies the book structure, checks that `site/src/generated/shortcuts.md` matches the rendered tables, checks that every `--flag` printed by `draw --help` appears in `site/src/configuration.md`, verifies relative `.md` links, checks `site/examples/*.md` with `draw --from-md`, and validates the GitHub Actions workflows.
- `.github/workflows/ci.yml` runs `mdbook build site` in its `site` job on every push without deploying; `.github/workflows/site.yml` downloads `mdbook` `v0.5.4` (verified by sha256) and deploys to GitHub Pages. See [[ADR-T208-1 A user documentation site with mdBook on GitHub Pages]].
- `README.md` is a short landing page (pitch, install command, links to the site and contributing guide, and a screenshot placeholder for the owner); detailed documentation lives on the site ([[T209 Shrink the README to point at the site]]).

## Limits

- English only; no custom domain.
- Linux installation only for now (Windows installation is left for [[T193 Windows installer, signing and packages]]).
- `site/examples/*.md` sources are committed without exported SVGs; the owner exports and embeds the SVGs separately.
