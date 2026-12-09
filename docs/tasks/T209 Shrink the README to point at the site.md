---
id: T209
title: Shrink the README to point at the site
status: todo
wave: 90
branch: task/T209-shrink-the-readme-to-point-at-the-site
depends_on: [T208]
adrs: []
feature: "[[Documentation site]]"
tutorial: ""
tags: [task, docs, site]
---

# T209 Shrink the README to point at the site

## Goal

`README.md` becomes about 60 lines: what draw is, a screenshot, the most common install
command, a link to `https://umbender.github.io/draw/` and one to the site's
Contributing page. The detailed content lives only on the site
([[T208 Documentation site]]).

## Owner decisions (2026-12-09)

- The README shrinks to about 60 lines (pitch, screenshot, the most common install
  command, links to the site and to Contributing); the detailed content lives only on
  the site. The screenshot is the owner's, with the site's SVGs.
- The README tests that check install commands move to the site's pages (T208 owns
  their site-side copies; this task points the old ones at the site).
- Before merging, the site is already published (run `site.yml` by hand once if no tag
  came since T208), so the README's link works.

## Spec

To refine in the spec step. Approved by the owner (batch plan, 2026-12-09): keep the CI badge
and the licence in the README and its badge test as is; `readme_has_nixos_install_section`,
`readme_has_aur_copr_and_flatpak_sections` (`tests/packaging.rs`) and
`readme_build_requirement_names_rust_version` (`tests/ci.rs`) read the site's install
or contributing page instead, renamed accordingly.

## Out of scope

- Changing site content beyond what the moved tests need.

## Files owned

- `README.md`
- `tests/ci.rs`, `tests/packaging.rs` (the README tests only)
- this note

## Subtasks (one commit each)

- [ ] spec — `docs(T209): specify the short README`
- [ ] tests — `test(T209): point the README tests at the site`
- [ ] behaviour — `docs(T209): shrink the README to point at the site`
- [ ] quality — `chore(T209): pass clippy and rustfmt`
- [ ] docs — `docs(T209): update the documentation site note`

## Log

- 2026-12-09 — written from the owner's grill session.
- 2026-12-09 — owner (batch plan): the *Spec* proposal is approved (badge and licence stay; the three install / Rust-version tests read the site and are renamed).
