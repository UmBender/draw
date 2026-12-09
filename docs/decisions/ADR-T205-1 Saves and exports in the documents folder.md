---
id: ADR-T205-1
title: Saves and exports in the documents folder
status: accepted
kind: decision
date: 2026-12-09
task: T205
builds_on: [ADR-T187-5]
amends: [ADR-T187-5]
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr]
---

# ADR-T205-1 Saves and exports in the documents folder

## Context

[[ADR-T187-5 One paths module with Known Folders on Windows]] keeps new
saves and the PNG and SVG exports straight in `$HOME` on Linux, while
Windows uses `Documents\draw`. Files piling up in `~` is odd (owner,
2026-12-09), and the Flatpak bug (exports written to the sandbox's
ephemeral `$HOME`) showed the folder deserves one explicit answer.

## Decision

1. On Linux `files_dir()` is `<documents>/draw`, created when missing, like
   Windows. `<documents>` is `XDG_DOCUMENTS_DIR` from
   `$XDG_CONFIG_HOME/user-dirs.dirs` (else `$HOME/.config/user-dirs.dirs`),
   as `xdg-user-dir DOCUMENTS` reads it; it may be localized
   (`~/Documentos`).
2. A value is usable when it is `"$HOME/<rel>"` or an absolute path, and is
   not `$HOME` itself (xdg-user-dirs' way of disabling a folder). Otherwise,
   or without the file or key, `<documents>` is `$HOME/Documents`.
3. The parser is a pure function in `shell::paths`; `shell::paths` stays
   the only reader of `HOME` and `XDG_*`.
4. If the folder cannot be created, `files_dir()` still answers it, so the
   write fails with the real I/O error in the log instead of "HOME is not
   set".
5. A file named on the command line is saved in place, as before; files
   already in `~` are not moved.
6. The Flatpak keeps `--filesystem=home` (owner), so `.draw` files anywhere
   in the home still open.

## Alternatives considered

- **`~/draw`** — simple, but ignores the XDG folders and the locale.
- **`.draw` in documents, PNG and SVG in pictures** — two folders and two
  grants for one small tool; refused by the owner.
- **Running `xdg-user-dir`** — a process per save and a dependency on a
  binary that may be absent; the file format is trivial.

## Consequences

- Linux and Windows agree; `~` stays clean.
- A narrower Flatpak grant (`xdg-documents/draw:create`) becomes possible
  later.

## Rollback plan

Make `linux_files_dir` return `$HOME` again and drop the parser; a rollback
ADR reverts this one.
