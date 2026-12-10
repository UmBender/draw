---
id: T208
title: Documentation site
status: review
wave: 89
branch: task/T208-documentation-site
depends_on: []
adrs: ["[[ADR-T208-1 User documentation site with mdBook on GitHub Pages]]"]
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

All tests are in `tests/site.rs`. Decision: [[ADR-T208-1 User documentation site with mdBook on GitHub Pages]].

### Files

| File | Content |
|------|---------|
| `site/book.toml` | `[book]` title `draw`, `language = "en"`, `src = "src"` (no `multilingual`: gone in mdBook 0.5); `[output.html]` `default-theme = "coal"`, `preferred-dark-theme = "coal"`, `additional-css = ["theme/kanagawa.css"]` |
| `site/theme/kanagawa.css` | Kanagawa Dragon background, text, links, accent for `.coal` (`docs/architecture/Theme.md`) |
| `site/src/SUMMARY.md` | links every page below |
| `site/src/{index,install,quick-start,shortcuts,text-and-formulas,recipes,configuration,limitations,contributing}.md` | restructured from `README.md`, English, no new claims, no images |
| `site/src/generated/shortcuts.md` | generated tables, pulled into `shortcuts.md` with `{{#include generated/shortcuts.md}}` |
| `site/examples/*.md` | at least 3 image sources (home page and quick start) |
| `.github/workflows/site.yml` | build and deploy |
| `.github/workflows/ci.yml` | new `site` job only |

`site/book/` is build output: never committed. No types or models are needed.

### Generated shortcut file

`fn render_shortcuts() -> String` in `tests/site.rs`:

- first line `<!-- Generated from core::sheet; tests/site.rs checks it. -->`, then a
  blank line;
- for each topic of `Topic::ALL`, in order: `## <Topic::name()>`, blank line,
  `| Keys | Action |`, `| --- | --- |`, one `` | `<keys>` | <text> | `` per row, in the
  order of the rows of `sheet::pages()` for that topic (split pages are joined);
- sections separated by one blank line; the file ends with one `\n`;
- `|` is written `\|` in both cells; keys containing a backtick are wrapped as
  ``` `` <keys> `` ```; `<` and `>` in the action text are written `&lt;` and `&gt;`.

### Acceptance criteria

- **AC-1** — The book is complete: config and theme as above, `SUMMARY.md` lists
  every page of `site/src/` (except itself and `generated/`) and every entry exists;
  `index.md` and `contributing.md` say what the owner decided (contributing: build
  from source, `scripts/check.sh`, link to `docs/Home.md` on GitHub); no `CNAME`.
  Tests: `site_book_config_uses_coal_and_kanagawa_css`,
  `site_summary_lists_every_page_and_only_existing_ones`,
  `site_contributing_page_covers_build_gates_and_vault`.
- **AC-2** — The committed `site/src/generated/shortcuts.md` equals
  `render_shortcuts()` (the failure prints the expected content) and
  `shortcuts.md` includes it. Tests:
  `shortcuts_generated_file_matches_the_sheet`,
  `shortcuts_page_includes_the_generated_tables`.
- **AC-3** — Every `--flag` token in the output of `draw --help` appears on
  `configuration.md` (as a whole token). Test:
  `configuration_page_documents_every_help_flag`.
- **AC-4** — Every relative Markdown link and `{{#include}}` in `site/src/` points
  to an existing file (external URLs and pure `#anchor` links are skipped).
  `install.md` contains `Install on NixOS`, `nix run github:UmBender/draw`,
  `nix profile install`, `environment.systemPackages`, `Install on Arch Linux (AUR)`,
  `yay -S draw`, `Install on Fedora (COPR)`, `dnf copr enable`,
  `Install via Flatpak`, `flatpak remote-add`, `draw.flatpakrepo`, and the line
  `Windows support is coming`. Tests: `site_relative_links_resolve`,
  `install_page_has_the_install_commands`.
- **AC-5** — CI. The `site` job of `ci.yml` and `site.yml` both download
  `mdbook-v0.5.4-x86_64-unknown-linux-gnu.tar.gz` from the v0.5.4 release, check
  the sha256 of *Owner decisions* with `sha256sum --check`, and run
  `mdbook build site`. The `ci.yml` job does not deploy. `site.yml` triggers only on
  `push` tags `v*` and `workflow_dispatch`, uses the three Pages actions at the
  decided SHAs on `site/book`, pins every action to a 40-hex SHA, and has
  permissions `contents: read`, `pages: write`, `id-token: write` only. Tests:
  `ci_site_job_builds_the_book_without_deploying`,
  `workflows_check_the_pinned_mdbook_sha256`,
  `site_workflow_triggers_only_on_version_tags_and_dispatch`,
  `site_workflow_pins_actions_by_sha`,
  `site_workflow_permissions_are_only_what_pages_needs`.
- **AC-6** — `site/examples/` holds at least 3 `.md` files and each converts with
  `draw --from-md <file> <out.draw>` (exit 0, non-empty output under
  `CARGO_TARGET_TMPDIR`). Test: `site_example_sources_convert_with_from_md`.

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
- [x] models — skipped (see the log)
- [x] behaviour — `feat(T208): build the documentation site`
- [x] quality — `chore(T208): pass clippy and rustfmt`
- [x] docs — `docs(T208): add the documentation site feature note`

## Log

- 2026-12-09 — written from the owner's grill session.
- 2026-12-09 — spec done. Models step skipped: the generator is one function in
  `tests/site.rs`. UNATTENDED CHOICE: format of the generated shortcut file (see
  *Spec*); at least 3 image sources; the line "Windows support is coming".
- 2026-12-09 — for the owner: the `github-pages` environment may need `v*` tags in
  its deployment rules before a tag push can publish.
- 2026-12-09 — tests done: 14 tests in `tests/site.rs`, all red. The workflows must
  write the mdBook download URL as one literal string (not built from variables).
- 2026-12-09 — behaviour done: `tests/site.rs` and `tests/ci.rs` green. The
  configuration page also lists `--report`, `--trace-export` and `--renderer`
  from `draw --help`, which the README lacks.
- 2026-12-09 — for the owner: the install page repeats the README's Flatpak
  repository URL (`…/draw/flatpak/draw.flatpakrepo`), but `site.yml` publishes
  only `site/book` and no script in this task puts `flatpak/` there. Check it
  before the first publish.
- 2026-12-09 — quality done: `scripts/check.sh` green with no code changes. CI run
  48434278987 of the behaviour commit passed every job, `site (mdbook)` included.
- 2026-12-09 — docs done, status `review`. No tutorial note: the task adds no
  Rust concept to teach and *Files owned* lists none. Owner, after merging:
  enable Pages, add the SVGs from `site/examples/`, run `site.yml` once.
