---
id: T209
title: Shrink the README to point at the site
status: done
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

Approved by the owner (batch plan, 2026-12-09): keep the CI badge and the licence in
the README and its badge test as is; `readme_has_nixos_install_section`,
`readme_has_aur_copr_and_flatpak_sections` (`tests/packaging.rs`) and
`readme_build_requirement_names_rust_version` (`tests/ci.rs`) read `site/src/install.md`
instead, renamed accordingly.

- **AC-1** (`readme_has_ci_badge` in `tests/ci.rs`, existing; `readme_is_short_and_links_to_site` in `tests/ci.rs`):
  `README.md` retains the CI badge
  (`https://github.com/UmBender/draw/actions/workflows/ci.yml/badge.svg`) and the MIT
  licence (`[MIT](LICENSE)`).
- **AC-2** (`readme_is_short_and_links_to_site` in `tests/ci.rs`): `README.md` is at
  most 70 lines (target ~60 lines), includes the short pitch, a screenshot section/link
  (owner-supplied screenshot), the most common install command, a link to
  `https://umbender.github.io/draw/`, and a link to
  `https://umbender.github.io/draw/contributing.html`.
- **AC-3** (`site_install_build_requirement_names_rust_version` in `tests/ci.rs`,
  renamed from `readme_build_requirement_names_rust_version`): reads
  `site/src/install.md` and asserts it contains `Rust **<rust_version>** or newer`.
- **AC-4** (`site_install_has_nixos_section` in `tests/packaging.rs`, renamed from
  `readme_has_nixos_install_section`): reads `site/src/install.md` and asserts it
  contains `### Install on NixOS`, `nix run github:UmBender/draw`,
  `nix profile install`, and `environment.systemPackages`.
- **AC-5** (`site_install_has_aur_copr_and_flatpak_sections` in `tests/packaging.rs`,
  renamed from `readme_has_aur_copr_and_flatpak_sections`): reads `site/src/install.md`
  and asserts it contains the AUR, COPR, and Flatpak headings and commands.

## Out of scope

- Changing site content beyond what the moved tests need.

## Files owned

- `README.md`
- `tests/ci.rs`, `tests/packaging.rs` (the README tests only)
- `src/shell/autosave.rs`, `src/shell/backend.rs`, `src/main.rs` (the README tests only)
- this note

## Subtasks (one commit each)

- [x] spec — `docs(T209): specify the short README`
- [x] tests — `test(T209): point the README tests at the site`
- [x] behaviour — `docs(T209): shrink the README to point at the site`
- [x] quality — `chore(T209): pass clippy and rustfmt`
- [x] docs — `docs(T209): update the documentation site note`

## Log

- 2026-12-09 — written from the owner's grill session.
- 2026-12-09 — owner (batch plan): the *Spec* proposal is approved (badge and licence stay; the three install / Rust-version tests read the site and are renamed).
- 2026-12-14 — spec: branched from `task/T208-documentation-site`, set `status: review`, and specified AC-1..AC-5.
- 2026-12-14 — BLOCKED (batch): `scripts/check.sh` fails on three unit tests outside *Files owned* that still assert detailed sections in `README.md`: `shell::autosave::tests::readme_and_home_do_not_claim_nothing_is_saved` (`src/shell/autosave.rs:1040`, expects `draw --recover`), `shell::backend::tests::readme_documents_wayland_default_and_x11_supported` (`src/shell/backend.rs:177-193`, expects `| \`--backend\` |` table), and `readme_names_no_draw_variable` (`src/main.rs:474`, expects `### Debugging`). Tried running `scripts/check.sh`; cannot edit `src/main.rs`, `src/shell/autosave.rs`, or `src/shell/backend.rs` because they are outside T209's *Files owned*. Recommended fix: widen T209's *Files owned* to include those three tests (pointing them at `site/src/` pages) or update them on `main`/beforehand.
- 2026-12-14 — owner: widened *Files owned* to include `src/shell/autosave.rs`, `src/shell/backend.rs`, and `src/main.rs` (README tests only); update those three unit tests to point at the corresponding `site/src/` pages.
- 2026-12-14 — quality: pointed the three remaining README unit tests in `src/main.rs`, `src/shell/autosave.rs`, and `src/shell/backend.rs` at `site/src/` pages; `scripts/check.sh` passed.
- 2026-12-14 — docs: updated `docs/features/Documentation site.md`, ticked subtasks, and set `status: review`.
- 2026-12-14 — integrated into `main`.
