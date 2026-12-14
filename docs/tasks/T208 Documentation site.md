---
id: T208
title: Documentation site
status: done
wave: 89
branch: task/T208-documentation-site
depends_on: []
adrs: [ADR-T208-1]
feature: "[[Documentation site]]"
tutorial: ""
tags: [task, docs, site]
---

# T208 Documentation site

## Goal

A user documentation site for draw, built with mdBook from `site/` and published on
GitHub Pages at `https://umbender.github.io/draw/` when a `v*` tag is pushed (or by
hand). Its shortcut tables come from `draw_core::core::sheet` and its configuration
page is checked against `draw --help`, so neither drifts from the app. The README is
not changed here: [[T209 Shrink the README to point at the site]].

## Known facts (2026-12-09)

- The repo is public (`UmBender/draw`): GitHub Pages is free; the default URL is
  `https://umbender.github.io/draw/`.
- `README.md` is 625 lines: features, 7 install methods, quick start, keyboard
  reference, text/formulas, recipes, configuration, limitations, development.
- The bindings live in `src/core/keymap.rs` (documented in
  `docs/architecture/Keymap.md`); the in-app shortcut sheet is `src/shell/sheet.rs`.
- `docs/` is the developer vault (tasks, ADRs, process); it is not user documentation.
- Tests read `README.md` today: `tests/ci.rs`
  (`readme_build_requirement_names_rust_version`, the CI badge test) and
  `tests/packaging.rs` (`readme_has_nixos_install_section`,
  `readme_has_aur_copr_and_flatpak_sections`). Shrinking the README moves the install
  needles to the site's install page, so the task owns those two test files.
- `draw_core::core::sheet` already yields the shortcut sheet's rows (key, description)
  per `keymap::Topic`; the 8 topics match the README's keyboard sections.
- Workflows today: `.github/workflows/ci.yml`, `nightly.yml`; every action is pinned
  by commit SHA (official ones plus `dtolnay/rust-toolchain`, `Swatinem/rust-cache`).
  CI runs `scripts/check.sh`, the same command as on the laptop.

## Owner decisions (2026-12-09)

- Audience: users, plus a short contributing guide written for the site (build from
  source, `scripts/check.sh`, the task workflow in brief). The vault (`docs/`) is
  not published; the guide links to `docs/Home.md` on GitHub for the rest.
- Language: English only, like the README and the vault.
- Publishing: on a pushed `v*` tag, plus `workflow_dispatch` to republish from a chosen
  ref (typo fixes without a release). The site documents the released version, not
  unreleased work on `main`.
- README: shrinks to about 60 lines (pitch, screenshot, the most common install
  command, links to the site and to Contributing); the detailed content lives only on
  the site. Since the site publishes on tags, run the `workflow_dispatch` once when the
  task merges so the README's link works before the next release.
- Shortcuts: the page is hand-written prose; its tables are generated from
  `draw_core::core::sheet` (rows per `Topic`) into a committed file
  `site/src/generated/shortcuts.md`, pulled in with `{{#include}}`. A test renders the
  tables and fails when the committed file differs, printing the expected content. No
  extra binary or mdBook preprocessor.
- mdBook in CI: the prebuilt binary from the official mdBook release, version and
  sha256 fixed in the workflow; no third-party mdBook action. `actions/configure-pages`,
  `upload-pages-artifact` and `deploy-pages` are pinned by SHA like the other actions.
  Resolved in the batch plan (2026-12-09), use these values:
  - mdBook `v0.5.4`, asset `mdbook-v0.5.4-x86_64-unknown-linux-gnu.tar.gz` from
    `https://github.com/rust-lang/mdBook/releases/download/v0.5.4/`, sha256
    `3f28de05dafca9d0f2eab99c662116b0e37b89b1d96a08f8f430b9eeae958cd7` (matches the
    digest GitHub publishes);
  - `actions/configure-pages@45bfe0192ca1faeb007ade9deae92b16b8254a0d # v6.0.0`;
  - `actions/upload-pages-artifact@fc324d3547104276b827a68afc52ff2a11cc49c9 # v5.0.0`;
  - `actions/deploy-pages@368f82528645a54fb793d4d04e342629a3f51346 # v5.0.1`.
- Gates: the content checks (generated shortcut tables, install commands, relative links
  between site pages resolve) are ordinary cargo tests in `tests/site.rs`, so
  `scripts/check.sh` runs them; a separate `site` job in `ci.yml` runs `mdbook build`
  on every push without deploying. `scripts/check.sh` does not require mdBook locally.
- Images: few at first (home page plus 2–3 in the quick start), SVGs exported by draw
  itself from `.draw` sources committed in `site/examples/`, so they can be redone. No
  GIF in this task.
- Theme: mdBook's dark `coal` theme as the default, plus a small
  `site/theme/kanagawa.css` with the Kanagawa Dragon colours (ADR-0015,
  `docs/architecture/Theme.md`): background, text, links, accent. No mdBook template
  overrides; the light themes stay in mdBook's picker.
- Address: `https://umbender.github.io/draw/`, no custom domain (no `CNAME`).
- Image export: the task writes the sources (`site/examples/*.md`, turned into `.draw`
  with `draw --from-md`) and ships the pages without images; the owner exports the SVGs
  from the app and adds them (and the `<img>` tags, also the README's screenshot) in an
  own commit before the first publish. The task does not wait for them.
- Configuration: an integration test runs `draw --help` and requires every `--flag` it
  lists to appear in `site/src/configuration.md` (hidden flags such as `--gpu` are not
  listed, so they are not required).
- Split: this task builds the site; [[T209 Shrink the README to point at the site]]
  shrinks the README and moves the README tests, after this one is published.
- Windows: the install page covers Linux only, with one line saying Windows is coming;
  [[T193 Windows installer, signing and packages]] adds the Windows section (its
  *Files owned* must gain `site/src/install.md` — integrator).
- Becomes an ADR in the spec step: "A user documentation site with mdBook on GitHub
  Pages" (mdBook as a CI-only tool, not a Cargo dependency; publish on tags; generated
  shortcut tables).

## Spec

Decision: [[ADR-T208-1 A user documentation site with mdBook on GitHub Pages]].
All tests are in `tests/site.rs` (no mdBook needed). Pages live in `site/src/`:
`index.md`, `install.md`, `quick-start.md`, `shortcuts.md`, `text-and-formulas.md`,
`recipes.md`, `configuration.md`, `limitations.md`, `contributing.md`, plus
`generated/shortcuts.md`; content is taken from `README.md` (not edited here).

- **AC-1** — The book is well formed: `site/book.toml` (title, `src`, `coal` default
  theme, `additional-css = ["theme/kanagawa.css"]`, `git-repository-url`,
  `site-url = "/draw/"`), `site/src/SUMMARY.md` lists the nine pages above, every
  listed file exists and every page under `site/src` (except `generated/`) is listed;
  `site/theme/kanagawa.css` exists. Tests: `book_toml_has_title_theme_and_css`,
  `summary_lists_every_page_and_each_exists`.
- **AC-2** — The shortcut tables are generated from `draw_core::core::sheet`: one
  `### <topic name>` heading per `Topic` in `Topic::ALL` order, then a
  `| Keys | Action |` table with all rows of the topic's pages (`sheet::pages()`),
  `|` escaped as `\|`. The committed `site/src/generated/shortcuts.md` equals the
  rendering and `site/src/shortcuts.md` includes it with
  `{{#include generated/shortcuts.md}}`. Tests: `render_shortcuts_has_every_topic`,
  `generated_shortcuts_match_committed_file` (prints the expected content on failure),
  `shortcuts_page_includes_generated_file`.
- **AC-3** — Every `--flag` that `draw --help` lists appears in
  `site/src/configuration.md`. Test: `configuration_page_documents_every_help_flag`
  (runs the built binary via `env!("CARGO_BIN_EXE_draw")`); `help_flags_are_found`
  guards the flag extraction.
- **AC-4** — Relative `.md` links between site pages resolve to existing files
  (anchors ignored, external links skipped), and the install page holds the install
  needles the README tests check today (the Rust version in the build
  requirement, a NixOS section, AUR, COPR and Flatpak sections). Tests:
  `relative_links_resolve`, `install_page_names_rust_version`,
  `install_page_has_nixos_section`, `install_page_has_aur_copr_and_flatpak_sections`,
  `link_check_flags_a_broken_link` (unit test of the checker on a fixture string).
- **AC-5** — CI: `ci.yml` has a `site` job that runs `mdbook build site` and does not
  deploy; `site.yml` triggers on `push: tags: ["v*"]` and `workflow_dispatch`, grants
  `pages: write` and `id-token: write`, downloads mdBook `v0.5.4` and checks the
  sha256 with `sha256sum -c`, and uses `configure-pages`, `upload-pages-artifact`
  and `deploy-pages` at the pinned SHAs; every `uses:` in both files is pinned by a
  40-hex SHA. Tests: `site_workflow_triggers_on_tags_and_dispatch`,
  `site_workflow_pins_mdbook_with_sha256`, `site_workflow_pins_pages_actions`,
  `workflows_pin_every_action_by_sha`, `ci_has_site_job_without_deploy`.
- **AC-6** — `site/examples/*.md` (at least one) convert with `draw --from-md` to a
  non-empty `.draw` file. Test: `examples_convert_with_from_md`.

## Out of scope

- Shrinking `README.md` and moving its tests ([[T209 Shrink the README to point at the site]]).
- The SVG images themselves (owner, after this task) and a GIF.
- A Windows install section ([[T193 Windows installer, signing and packages]]).
- Translations, a custom domain, a `--export-svg` CLI.
- Enabling Pages in *Settings → Pages → Source: GitHub Actions* (owner, once).

## Files owned

- `site/**` (new)
- `tests/site.rs` (new)
- `.github/workflows/site.yml` (new), `.github/workflows/ci.yml` (the `site` job)
- `docs/features/Documentation site.md` (new)
- the ADRs this task writes
- this note

## Subtasks (one commit each)

- [x] spec — `docs(T208): specify the documentation site`
- [x] tests — `test(T208): add failing tests for the documentation site`
- [x] models — skipped (no new types needed; rendering lives in `tests/site.rs`)
- [x] behaviour — `feat(T208): build the documentation site`
- [x] quality — `chore(T208): pass clippy and rustfmt`
- [x] docs — `docs(T208): add the documentation site feature note`

## Log

- 2026-12-09 — written from the owner's grill session.
- 2026-12-14 — batch: branch created, spec refined (ACs name their tests), status
  `in-progress`, ADR-T208-1 written.
- 2026-12-14 — batch: skipped `models` (no new types needed; shortcut rendering is
  self-contained in `tests/site.rs`); built `site/`, `site/examples/`,
  `.github/workflows/site.yml`, and the `site` job in `.github/workflows/ci.yml`.
- 2026-12-14 — batch: quality step (`tests/site.rs` clippy + rustfmt); `cargo fmt`,
  `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --test site`
  (18/18) pass (`scripts/check.sh` stops at `draw-gfx` `glx_gpu_draws_triangle` due to
  missing `Xvfb` on this host).
- 2026-12-14 — batch: added `docs/features/Documentation site.md`, ticked docs subtask,
  set status to `review`.
- 2026-12-14 — integrated into `main`.
