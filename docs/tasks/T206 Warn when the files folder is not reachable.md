---
id: T206
title: Warn when the files folder is not reachable
status: done
wave: 88
branch: task/T206-warn-when-the-files-folder-is-not-reachable
depends_on: [T205]
adrs: ["ADR-T206-1"]
feature: "[[Linux packages]]"
tutorial: ""
tags: [task]
---

# T206 Warn when the files folder is not reachable

## Goal

At startup, draw warns when its saves and exports would be lost: inside a
Flatpak sandbox that does not grant the files folder, writes succeed in an
ephemeral directory and vanish when the app closes, with no error.

## Known facts (2026-12-09)

- The bug: the Flatpak manifest had no `--filesystem=` grant; `Ctrl+E`,
  `Ctrl+Shift+E` and `Ctrl+S` logged success and left nothing in `~`.
  Fixed by `--filesystem=home` (commit `5f1ef5d`).
- A Flatpak sandbox has `/.flatpak-info`, an INI file whose `[Context]`
  `filesystems=` lists the grants (`home`, `host`, `xdg-documents`,
  `xdg-documents/draw`, `~/x`, `/abs`, with `:ro`/`:rw`/`:create`
  suffixes and `!` negations).
- The checks at startup live in `src/shell/preflight.rs`.

## Spec

- **AC-1** — Given the `filesystems=` value, the home and the files folder,
  a pure function says whether the folder is granted writable (`host`,
  `home`, `xdg-documents[/…]`, `~/…` or an absolute path that covers it;
  `:ro` and `!x` do not count). Unit-tested and fuzzed.
- **AC-2** — Inside a Flatpak without that grant, startup prints and logs
  one warning naming the folder and the fix
  (`flatpak override --user --filesystem=home io.github.UmBender.draw`).
  Outside a Flatpak, or with the grant, nothing is said.
- **AC-3** — The warning never stops draw from starting.

Settled in [[ADR-T206-1 Warn at startup when the Flatpak cannot keep files]].

Tests named per criterion: AC-1 `flatpak_filesystems_reads_the_context_key`,
`flatpak_grants_cover_the_files_folder`, `flatpak_grants_ignore_read_only_and_negations`,
`flatpak_grants_fuzz`; AC-2 `files_warning_names_the_folder_and_the_fix`,
`files_dir_warning_outside_a_flatpak_is_none`; AC-3 by construction
(`files_dir_warning` returns an `Option`, `main` only logs it).

## Out of scope

- Other sandboxes (Snap, MSIX); the document portal.

## Files owned

- `src/shell/preflight.rs`, `src/main.rs`, `tests/fuzz.rs`
- `src/shell/paths.rs` (owner, 2026-12-09: the home comes from there, the only
  reader of `HOME`, ADR-T187-5)
- `docs/features/Linux packages.md`
- this note, and new `ADR-T206-<n>` notes

## Subtasks (one commit each)

- [x] spec — `docs(T206): specify the files folder warning acceptance criteria`
- [x] tests — `test(T206): add failing tests for the files folder warning`
- [x] models — merged into the behaviour commit (small pure functions, written whole)
- [x] behaviour — `feat(T206): warn at startup when the Flatpak cannot keep files`
- [x] quality — skipped: fmt, clippy (Linux and Windows) and docs were clean after the behaviour commit
- [x] docs — `docs(T206): update the Linux packages note`

## Log

- 2026-12-09 — note written with the owner after the Flatpak export bug.
- 2026-12-09 — implemented on top of the T205 branch. `src/shell/paths.rs`
  added to *Files owned* (owner) for `paths::home_dir`. Models and behaviour
  in one commit. Checked inside the installed Flatpak: `/.flatpak-info`
  lists the user override (`filesystems=home;`) and `user-dirs.dirs` is
  bound into `$XDG_CONFIG_HOME`, so the files folder resolves to
  `~/Documentos/draw` there too. fmt, clippy (Linux and Windows), docs
  green; `cargo test --workspace` green except
  `generated_code_matches_the_checked_in_files`, already failing on `main`.
  The proptest lives in the unit tests, not `tests/fuzz.rs`.
- 2026-12-09 — checked by the owner: the build run in the installed Flatpak warns with `--nofilesystem=home` and is silent with the grant. Merged into `main`.
