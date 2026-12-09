---
id: T205
title: Files in the documents folder
status: done
wave: 87
branch: task/T205-files-in-the-documents-folder
depends_on: []
adrs: ["ADR-T205-1"]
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

Settled in [[ADR-T205-1 Saves and exports in the documents folder]].

Tests named per criterion: AC-1 `linux_files_dir_is_documents_draw`,
`linux_files_dir_falls_back_to_home_documents`, `linux_dirs_read_the_environment`,
`files_dir_is_created_when_missing`; AC-2 `user_dirs_documents_parses_the_key`,
`user_dirs_documents_ignores_unusable_values`, `user_dirs_documents_fuzz`;
AC-3 unchanged (`file::save_target` tests). AC-4 by review.

## Out of scope

- Moving files already saved in `~`; a setting or flag to choose the folder.

## Files owned

- `src/shell/paths.rs`, `src/shell/export.rs`, `src/shell/app.rs`
- `README.md`, `docs/features/PNG export.md`, `docs/features/Editor snapshots.md`,
  `docs/features/Linux packages.md`
- this note, and new `ADR-T205-<n>` notes

## Subtasks (one commit each)

- [x] spec — `docs(T205): specify the documents folder acceptance criteria`
- [x] tests — `test(T205): add failing tests for the documents folder`
- [x] models — `feat(T205): add the documents folder functions`
- [x] behaviour — `feat(T205): save and export into the documents folder`
- [x] quality — skipped: fmt and clippy were clean after the behaviour commit
- [x] docs — `docs(T205): update the notes for the documents folder`

## Log

- 2026-12-09 — note written with the owner after the Flatpak export bug
  (files written to the sandbox's ephemeral `$HOME`).
- 2026-12-09 — implemented. `files_dir` reads `XDG_DOCUMENTS_DIR` from
  `user-dirs.dirs` (`$XDG_CONFIG_HOME`, else `~/.config`) and answers
  `<documents>/draw`, else `$HOME/Documents/draw`, creating it. fmt, clippy
  (Linux and Windows) and docs green; `cargo test --workspace` green except
  two failures already on `main` (`shader_table_names_every_hlsl_file`,
  `generated_code_matches_the_checked_in_files`, both draw-gfx/D3D11).
  `gl_renders_the_parity_goldens` failed once under load and passed on 3
  reruns. `docs/features/Linux packages.md` needed no change.
- 2026-12-09 — checked by the owner on the desktop: `Ctrl+S`, `Ctrl+E` and `Ctrl+Shift+E` write to `~/Documentos/draw`. Merged into `main`.
