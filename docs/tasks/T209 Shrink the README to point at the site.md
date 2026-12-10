---
id: T209
title: Shrink the README to point at the site
status: in-progress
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

Approved by the owner (batch plan, 2026-12-09): keep the CI badge and the licence in the
README and its badge test as is; the three install / Rust-version tests read the site and
are renamed.

### README content, in order

1. `# draw`, the CI badge, the one-line pitch and a short paragraph.
2. An HTML comment `<!-- screenshot: added by the owner -->` where the image will go.
3. `## Install`: `tar xzf draw-*.tar.gz && draw-*/install.sh` (tarball from GitHub
   Releases), with a link to `https://umbender.github.io/draw/install.html` for the other
   packages and the libraries.
4. Links to `https://umbender.github.io/draw/` and
   `https://umbender.github.io/draw/contributing.html`.
5. What the tests in `src/` (not owned, unchanged) still read from the README, kept
   to a few lines:
   - the text `draw --recover` (`readme_and_home_do_not_claim_nothing_is_saved`),
   - a table row starting `| `--backend` |` that names `` `wayland` (default `` and
     `` `x11` ``, without "removed" or "experimental"
     (`readme_documents_wayland_default_and_x11_supported`),
   - a `### Debugging` heading (`readme_names_no_draw_variable`), one or two lines
     linking to `https://umbender.github.io/draw/configuration.html#debugging`,
   - no word starting "deprecat" (`x11_is_not_marked_deprecated`).
6. `## License`, as it is now.

### Acceptance criteria

- **AC-1** the README has at most 70 lines ("about 60") and links to the site's front
  page and Contributing page: `readme_is_short_and_links_to_the_site` (`tests/ci.rs`, new).
- **AC-2** the README gives the tarball install command and links to the Install page:
  `readme_gives_the_tarball_install_command` (`tests/packaging.rs`, new).
- **AC-3** the CI badge stays: `readme_has_ci_badge` (unchanged).
- **AC-4** the NixOS, AUR, COPR and Flatpak instructions are checked on
  `site/src/install.md` (its headings are level 2, so the needles are `## Install …`):
  `install_page_has_nixos_install_section` (was `readme_has_nixos_install_section`) and
  `install_page_has_aur_copr_and_flatpak_sections` (was
  `readme_has_aur_copr_and_flatpak_sections`), both in `tests/packaging.rs`.
- **AC-5** the required Rust version is checked on `site/src/install.md`:
  `install_page_build_requirement_names_rust_version` (was
  `readme_build_requirement_names_rust_version`, `tests/ci.rs`).
- **AC-6** the `src/` README tests listed above stay green and unchanged.

In the tests step AC-1 and AC-2's size and link checks must fail on the current README;
the redirected tests (AC-4, AC-5) pass at once, because T208 already wrote the page.

## Out of scope

- Changing site content beyond what the moved tests need.

## Files owned

- `README.md`
- `tests/ci.rs`, `tests/packaging.rs` (the README tests only)
- this note

## Subtasks (one commit each)

- [x] spec — `docs(T209): specify the short README`
- [ ] tests — `test(T209): point the README tests at the site`
- [ ] behaviour — `docs(T209): shrink the README to point at the site`
- [ ] quality — `chore(T209): pass clippy and rustfmt`
- [ ] docs — `docs(T209): update the documentation site note`

## Log

- 2026-12-09 — written from the owner's grill session.
- 2026-12-09 — owner (batch plan): the *Spec* proposal is approved (badge and licence stay; the three install / Rust-version tests read the site and are renamed).
- 2026-12-09 — UNATTENDED CHOICE: "the most common install command" is the tarball's
  (`tar xzf … && …/install.sh`): it works on any glibc distribution without root.
- 2026-12-09 — UNATTENDED CHOICE: four tests in `src/main.rs`, `src/shell/autosave.rs` and
  `src/shell/backend.rs` also read the README; those files are not owned, so the short
  README keeps the little they need (`draw --recover`, the `--backend` row, a
  `### Debugging` heading). To drop them, a later task must point those tests at the site.
- 2026-12-09 — the screenshot is the owner's: the README keeps a comment where it goes.
