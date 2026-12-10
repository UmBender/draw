---
title: Documentation site
task: "[[T208 Documentation site]]"
adrs: ["[[ADR-T208-1 User documentation site with mdBook on GitHub Pages]]"]
tutorial: ""
shortcuts: []
tags: [feature, docs, site]
---

# Documentation site

## What it does

The user documentation of draw as a website, at
`https://umbender.github.io/draw/` once published: install, quick start,
shortcuts, text and formulas, recipes, configuration, limitations and a short
contributing guide. It is in English and describes the released version.

## How to use

| Action | How |
|--------|-----|
| Edit a page | `site/src/<page>.md`; a new page also goes in `site/src/SUMMARY.md` |
| Preview locally (optional, needs mdBook) | `mdbook serve site` |
| Check the content | `cargo test --test site` |
| Publish | push a `v*` tag, or run the `Site` workflow by hand |

Once, before the first publish, set *Settings → Pages → Source: GitHub Actions*
in the repository. If the `github-pages` environment allows only the default
branch, add `v*` tags to its deployment rules.

## How it works

The book is built with mdBook from `site/`, with the `coal` theme recoloured by
`site/theme/kanagawa.css`. `.github/workflows/site.yml` builds and deploys it;
the `site` job of `ci.yml` builds it on every push without deploying. Both
download one fixed mdBook release and check its sha256. See
[[ADR-T208-1 User documentation site with mdBook on GitHub Pages]].

`tests/site.rs` keeps the pages from drifting, and needs no mdBook:

- the shortcut tables in `site/src/generated/shortcuts.md` must equal what the
  test renders from `draw_core::core::sheet`. After a binding change, replace
  the file with the content the failing test prints;
- every flag of `draw --help` must be named on the configuration page;
- relative links and includes must resolve, and the install page must keep its
  commands;
- the image sources in `site/examples/` must convert with `draw --from-md`.

## Limits

- No images yet: the SVGs are exported from the app out of `site/examples/` and
  added to the pages by hand.
- The install page covers Linux only.
- The README still holds the same content until
  [[T209 Shrink the README to point at the site]].
- No translations, custom domain or per-version copies.
