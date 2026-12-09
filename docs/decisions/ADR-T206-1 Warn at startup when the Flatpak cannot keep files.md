---
id: ADR-T206-1
title: Warn at startup when the Flatpak cannot keep files
status: accepted
kind: decision
date: 2026-12-09
task: T206
builds_on: [ADR-T27-2, ADR-T187-5, ADR-T205-1]
amends: []
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr]
---

# ADR-T206-1 Warn at startup when the Flatpak cannot keep files

## Context

The Flatpak bundle shipped without a `--filesystem=` grant. Inside the
sandbox the home is a fresh directory, so `Ctrl+S`, `Ctrl+E` and
`Ctrl+Shift+E` wrote their files, logged success, and the files vanished
when draw closed. Nothing in draw could tell.

## Decision

1. At startup, after the preflight, draw reads `/.flatpak-info`. Absent: not
   a Flatpak, nothing is said.
2. Its `[Context]` `filesystems=` value is checked against the files folder
   ([[ADR-T205-1 Saves and exports in the documents folder]]) by a pure
   function. A grant counts when it is writable (no `:ro`) and covers the
   folder: `host`, `home`, `~/<rel>`, an absolute path, or
   `xdg-documents[/<rel>]`. `!x` entries are removals, not grants, and are
   skipped; other `xdg-*` names are not resolved and do not count.
3. Without such a grant, one warning goes to stderr and the diagnostics log,
   naming the folder and the fix
   `flatpak override --user --filesystem=home io.github.UmBender.draw`.
4. The warning never stops startup; any read error means no warning.
5. The home comes from a new `paths::home_dir`, keeping `shell::paths` the
   only reader of `HOME` ([[ADR-T187-5 One paths module with Known Folders on Windows]]).

## Alternatives considered

- **Probe by writing a file** — inside the sandbox the write succeeds; that
  is the bug.
- **Refuse to start** — the canvas still works without files; a warning is
  enough.
- **The document portal** — needs a file chooser and D-Bus; out of scope.

## Consequences

- A manifest or override that loses the grant is visible on the first
  launch, not after lost work.
- Other `xdg-*` grants that happen to cover the folder give a false warning;
  harmless and fixable by extending the resolver.

## Rollback plan

Remove the call in `main.rs` and the functions in `preflight.rs`; a
rollback ADR reverts this one.
