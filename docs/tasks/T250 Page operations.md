---
id: T250
title: Page operations
status: todo
wave: 120
branch: task/T250-page-operations
depends_on: [T249]
adrs: []
feature: ""
tutorial: ""
tags: [task, android, ui]
---

# T250 Page operations

## Goal

Pages can be added, duplicated, moved, cleared and deleted, and each of these can be undone.

Idea `L2` and `P1` of [[Tablet flows proposal]]; the decisions of the owner are there.
The screens to follow are in `docs/proposals/tablet-flows-prototype.html`
([[T238 Tablet flow prototype]]).

## Known facts (2026-12-22)

- The undo memory limit (`Transaction::heap_bytes`) must count a deleted page.
- Rules that hold: no new crate ([[ADR-0014 Minimal dependencies and no unsafe]]), `unsafe` only in `draw-sys`, the redraw budgets ([[ADR-T24-5 Redraw budgets]]), and Linux and Windows keep behaving as they do.

## Spec

The spec step may rename or add tests; it may not drop a criterion.

- **AC-1** — **Add and duplicate.** After any page; the new page becomes the current one. At the limit the command is refused with a notice.
  *Test:* `core::editor::tests::add_page_after_shows_it`
- **AC-2** — **Move.** Earlier or later, with its history, view and selection.
  *Test:* `core::editor::tests::moved_page_keeps_its_state`
- **AC-3** — **Delete.** The neighbour becomes current. Deleting the only page leaves one blank page.
  *Test:* `core::editor::tests::delete_only_page_leaves_a_blank_one`
- **AC-4** — **Undo.** Undo right after a page operation reverts it, even though each page has its own history; redo repeats it. An edit after it goes back to the history of the page.
  *Test:* `core::editor::tests::undo_reverts_the_page_operation`
- **AC-5** — **Clear any page.** Clearing a page that is not shown works, keeps locked shapes and the background, and can be undone.
  *Test:* `core::editor::tests::clear_other_page_keeps_locked_shapes`
- **AC-6** — **Always valid.** Random sequences of page operations, edits and undo keep the invariants of the model.
  *Test:* `page_operations_keep_the_model_valid` (tests/fuzz.rs)

## Out of scope

- Interface. Desktop shortcuts; the commands appear in the command palette.

## Files owned

- `crates/draw-core/src/core/` (`editor.rs`, `command.rs`, `history.rs`, `keymap.rs`, `command_palette.rs`)
- `crates/draw-core/src/machine/`
- `src/shell/command_palette.rs` (list)
- `tests/fuzz.rs`, `tests/model.rs`

## Subtasks (one commit each)

- [ ] spec — `docs(T250): …`
- [ ] tests — `test(T250): …`
- [ ] models — `feat(T250): …`
- [ ] behaviour — `feat(T250): …`
- [ ] quality — `chore(T250): …`
- [ ] docs — `docs(T250): …`

## Learning path

Settled in the spec step.

## Log
