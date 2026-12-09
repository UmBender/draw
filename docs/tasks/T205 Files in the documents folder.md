---
id: T205
title: Files in the documents folder
status: ready
wave: 87
branch: task/T205-files-in-the-documents-folder
depends_on: []
adrs: []
feature: "[[PNG export]]"
tutorial: ""
tags: [task]
---

# T205 Files in the documents folder

## Goal

On Linux, new saves and the PNG and SVG exports go to `<documents>/draw`
instead of straight into `~`, as on Windows (`Documents\draw`).

## Known facts (2026-12-09)

- `src/shell/paths.rs` answers `files_dir` once per OS (ADR-T187-5): `$HOME`
  on Linux, `Documents\draw` (created when missing) on Windows.
- The documents folder is `XDG_DOCUMENTS_DIR` from
  `$XDG_CONFIG_HOME/user-dirs.dirs` (else `~/.config/user-dirs.dirs`); it is
  localized (`~/Documentos` on the owner's machine). The file's values are
  `"$HOME/…"` or absolute paths.
- The Flatpak keeps `--filesystem=home` (owner, 2026-12-09) so `.draw`
  files anywhere in the home still open.

## Spec

Owner decisions are marked (owner); the spec step settles the rest in an ADR.

- **AC-1** (owner) — On Linux `files_dir` is `<XDG_DOCUMENTS_DIR>/draw`,
  created when missing. Without a usable `XDG_DOCUMENTS_DIR` (missing file,
  missing key, relative path, `$HOME` itself) it is `$HOME/Documents/draw`.
- **AC-2** — Parsing `user-dirs.dirs` is a pure, unit-tested function:
  `$HOME` expansion, quotes, comments, other keys ignored.
- **AC-3** — A file named on the command line is still saved in place; only
  new files move.
- **AC-4** — README and feature notes name the new folder.

## Out of scope

- Moving files already saved in `~`; a setting or flag to choose the folder.

## Files owned

- `src/shell/paths.rs`, `src/shell/export.rs`, `src/shell/app.rs`
- `README.md`, `docs/features/PNG export.md`, `docs/features/Editor snapshots.md`,
  `docs/features/Linux packages.md`
- this note, and new `ADR-T205-<n>` notes

## Subtasks (one commit each)

- [ ] spec
- [ ] tests
- [ ] models
- [ ] behaviour
- [ ] quality
- [ ] docs

## Log

- 2026-12-09 — note written with the owner after the Flatpak export bug
  (files written to the sandbox's ephemeral `$HOME`).
