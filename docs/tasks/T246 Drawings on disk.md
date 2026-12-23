---
id: T246
title: Drawings on disk
status: todo
wave: 116
branch: task/T246-drawings-on-disk
depends_on: [T245]
adrs: []
feature: ""
tutorial: ""
tags: [task, android, ui]
---

# T246 Drawings on disk

## Goal

The files of the drawings as a list with names, and the operations on them: new, rename, duplicate, delete and undo of the delete. No interface yet.

Idea `D2` of [[Tablet flows proposal]]; the decisions of the owner are there.
The screens to follow are in `docs/proposals/tablet-flows-prototype.html`
([[T238 Tablet flow prototype]]).

## Known facts (2026-12-22)

- Pure functions over a folder, tested in a temporary directory.
- Rules that hold: no new crate ([[ADR-0014 Minimal dependencies and no unsafe]]), `unsafe` only in `draw-sys`, the redraw budgets ([[ADR-T24-5 Redraw budgets]]), and Linux and Windows keep behaving as they do.

## Spec

The spec step may rename or add tests; it may not drop a criterion.

- **AC-1** — **List.** Every `.draw` file of the files folder, newest first, with name, date and size. Files that are not drawings are skipped; a damaged one is listed as damaged.
  *Test:* `shell::drawings::tests::list_is_newest_first`
- **AC-2** — **Names.** The name is the file name. New drawings are called `Drawing 22 Dec`, then `(2)`. Characters that a file cannot have are replaced, and the length is limited.
  *Test:* `shell::drawings::tests::names_are_safe_and_unique`
- **AC-3** — **Rename and duplicate.** Neither overwrites another drawing. Renaming the open drawing keeps saving to the new file.
  *Test:* `shell::drawings::tests::rename_never_overwrites`
- **AC-4** — **Delete.** Moves the file to a trash folder, from which it can be restored; the trash is emptied of files older than 30 days at start.
  *Test:* `shell::drawings::tests::delete_can_be_undone`
- **AC-5** — **Switch.** Opening another drawing saves the current one first; if that fails, the switch is refused with the reason.
  *Test:* `shell::drawings::tests::switch_saves_first`
- **AC-6** — **Number of pages.** The list gives the number of pages without loading images.
  *Test:* `shell::drawings::tests::page_count_is_read_from_the_head`

## Out of scope

- The screen: [[T247 Drawings screen]]. Folders, tags and sync.

## Files owned

- `src/shell/drawings.rs` (new)
- `src/shell/mod.rs` (module line)
- `src/shell/drawing_store.rs`
- `src/shell/file.rs`
- `crates/draw-core/src/core/file.rs` (reading the head)

## Subtasks (one commit each)

- [ ] spec — `docs(T246): …`
- [ ] tests — `test(T246): …`
- [ ] models — `feat(T246): …`
- [ ] behaviour — `feat(T246): …`
- [ ] quality — `chore(T246): …`
- [ ] docs — `docs(T246): …`

## Learning path

Settled in the spec step.

## Log
