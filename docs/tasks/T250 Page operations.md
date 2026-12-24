---
id: T250
title: Page operations
status: review
wave: 120
branch: task/T250-page-operations
depends_on: [T249]
adrs: [ADR-T250-1]
feature: "[[Infinite canvas, pan and zoom]]"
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

The rules of undo, memory and the page shown are in
[[ADR-T250-1 Page operations sit above the histories of the pages]].
Tests are in `core::editor::tests` unless another place is named.

- **AC-1** — **Add and duplicate.** After any page; the new page becomes the current one. At the limit the command is refused with a notice.
  - `add_page_after_shows_it`: after the first, a middle and the last page; the new page is blank with the default view and the others keep their order. `None` adds after the current page.
  - `duplicate_page_copies_shapes_and_view`: same document and view, empty history and selection; drawing on the copy leaves the original alone. Works for the current page, a stored one and a blank one.
  - `add_page_at_the_limit_leaves_a_notice`: with 500 pages, `Add` and `Duplicate` return `false`, change nothing, and the notice contains `500`.
- **AC-2** — **Move.** Earlier or later, with its history, view and selection.
  - `moved_page_keeps_its_state`: the moved page is shown with its shapes, selection, view and working undo, whether or not it was the current one.
  - `move_page_past_the_ends_does_nothing`: returns `false`, and undo then reverts nothing of the log.
- **AC-3** — **Delete.** The neighbour becomes current. Deleting the only page leaves one blank page.
  - `delete_page_shows_the_neighbour`: first, middle, last, and a page that is not current: the page shown is `min(deleted, page_count() - 1)`.
  - `delete_only_page_leaves_a_blank_one`: one blank page; undo brings the shapes back. Deleting a single page that is already blank returns `false`.
- **AC-4** — **Undo.** Undo right after a page operation reverts it, even though each page has its own history; redo repeats it. An edit after it goes back to the history of the page.
  - `undo_reverts_the_page_operation`: for each action, undo gives back the documents, `page()` and `page_count()`; redo gives the result again.
  - `undo_of_a_deleted_page_brings_its_history_back`: the restored page can undo its own edits.
  - `page_operations_are_undone_one_by_one`: add, move, delete, then three undos and three redos.
  - `edit_after_a_page_operation_ends_its_undo`: after a deletion and a new shape, undo takes the shape away and the next undo does not bring the page back.
  - `going_to_a_page_keeps_the_page_undo_until_pages_are_added`: going to an existing page keeps it, going past the end ends it.
  - `page_undo_is_not_saved`: an editor from the snapshot has nothing to undo, and equals the original.
  - `can_undo_and_can_redo_see_the_page_log`.
  - `core::page_log::tests::page_log_drops_the_oldest_over_its_limits` and `deleted_page_counts_in_history_bytes`: the memory limit.
  - `page_log_budget_covers_both_stacks` and `page_log_record_empties_redo_and_clear_empties_both` (`core::page_log::tests`).
  - `opening_a_file_ends_the_page_undo`, and `page_operation_ends_the_gesture_and_the_open_text`.
  - `page_operations_advance_both_revisions`: operation, undo and redo.
- **AC-5** — **Clear any page.** Clearing a page that is not shown works, keeps locked shapes and the background, and can be undone.
  - `clear_other_page_keeps_locked_shapes`: the page shown does not change; the background stays; undo gives the shapes back.
  - `clear_other_page_stays_in_its_history`: after an edit on the current page, the cleared page can still undo it.
  - `clear_current_page_is_clear_all`: `Page(Clear, None)` and `Page(Clear, Some(page()))` do what `ClearAll` does.
  - `clear_page_without_unlocked_shapes_does_nothing`: blank page, and only locked shapes.
- **AC-6** — **Always valid.** Random sequences of page operations, edits and undo keep the invariants of the model.
  - `page_operations_keep_the_model_valid` (tests/fuzz.rs): `1 <= page_count() <= PAGE_LIMIT`, `page() < page_count()`, the selection exists in the document, the file and the snapshot round trip, and undo right after an operation that returned `true` gives back the documents, `page()` and `page_count()`.
  - `page_operation_on_a_missing_page_does_nothing`: `page_count()` and `usize::MAX`, every action, no notice.
- **AC-7** — **In the palette of the tablet.** The six actions on the current page are rows of the touch command palette. The desktop palette, the keymap and the shortcut sheet stay as they are.
  - `shell::command_palette::tests::touch_palette_lists_the_page_commands`: under *All* and *View*, after the rows of the keymap, without a chord; the query filters them; not in the settings view.
  - `commands_view_has_no_quick_actions`: the total becomes `palette.rows().count() + PAGE_COMMANDS.len()`.
  - `core::command_palette::tests::rows_are_exactly_the_keymap_bindings` passes unchanged.

### Types and signatures

- `core::command`:
  - `pub enum PageAction { Add, Duplicate, MoveEarlier, MoveLater, Clear, Delete }`, `Debug, Clone, Copy, PartialEq, Eq, Hash`, with `pub const ALL: [Self; 6]` in this order.
  - `Command::Page(PageAction, Option<usize>)`: on that page (`0` is page 1), or on the current one for `None`. `topic_of` gives `Topic::View`; `edits_document` and `apply_helper` give `false`.
- `core::page_log` (new, `pub(crate)`, declared in `core/mod.rs`):
  - `pub(crate) enum PageEdit`, the edit an entry applies; `show` is the page shown afterwards:
    - `Insert { at: usize, page: Option<Box<Page>>, show: usize }` (`None` is a blank page)
    - `Remove { at: usize, show: usize }`
    - `Replace { at: usize, page: Option<Box<Page>>, show: usize }` (deleting the only page)
    - `Swap { first: usize, show: usize }` (`first` and `first + 1`)
    - `UndoIn { page: usize }` and `RedoIn { page: usize }` (one step in the history of that page; the page shown stays)
  - `PageEdit::heap_bytes(&self) -> usize`: the page it holds, else 0.
  - `pub(crate) struct PageLog`, `Debug, Clone, Default`, with `with_limits(limit: usize, budget: usize)`, `record(&mut self, inverse: PageEdit)` (empties redo), `take_undo` and `take_redo(&mut self) -> Option<PageEdit>`, `push_undo` and `push_redo(&mut self, PageEdit)`, `can_undo`, `can_redo`, `undo_len`, `bytes` and `clear`. The default limits are `HISTORY_LIMIT` and `HISTORY_BYTES`; the budget covers both stacks.
- `core::document`: `Document::heap_bytes(&self) -> usize`, the shapes and the background.
- `core::editor`:
  - `Page::heap_bytes(&self) -> usize`: document, `History::bytes` and selection. `Page` is already `pub(crate)`.
  - field `page_log: PageLog`, left out of `PartialEq` and of the snapshot, and empty in `from_snapshot`.
  - `fn page_action(&mut self, action: PageAction, page: Option<usize>) -> bool`; `fn apply_page_edit(&mut self, edit: PageEdit) -> Option<PageEdit>` gives the inverse, `None` if nothing changed.
  - `fn park_page(&mut self)` and `fn show_page(&mut self, page: usize)`: the two halves of the swap in `go_to_page`. An operation parks, changes `pages.slots`, then shows.
  - `apply` steps the log for `Undo` and `Redo` before `track_document`; `track_document` empties the log when `History::changes` moved.
  - `can_undo`, `can_redo` and `history_bytes` add the log.
- `core::command_palette`: `pub fn CommandPalette::finds(&self, text: &str) -> bool`, whether the query finds `text` by the same `rank` as the descriptions; an empty query finds all. `CommandPalette::rows` stays as it is; `touch_layout` puts the page commands that `finds` accepts after it.
- `PageLog::undo_len` is used only by tests: mark it `#[cfg(test)]`, or it is dead code.
- `shell::command_palette`:
  - `pub const PAGE_COMMANDS: [(Command, &str); 6]`, all with `None`: `Add a page after this one`, `Duplicate this page`, `Move this page earlier`, `Move this page later`, `Clear this page`, `Delete this page`.
  - `TouchPaletteRow::chord` becomes `Option<KeyChord>`; no label is drawn for `None`.
  - `command_is_destructive` is also true for `Page(Clear, _)` and `Page(Delete, _)`.

### Edge cases

- The gesture is cancelled and an open text is committed first, as in `go_to_page`.
- The text of the notice is `page refused: a drawing has at most 500 pages`, made from `PAGE_LIMIT`.
- A page equal to `Page::fresh` takes no slot (`None`), as today.
- A missing page is checked before the limit, so it leaves no notice.
- A duplicated page keeps the number counter of the original.
- Deleting the only page returns `false` when it has no shape and no background, the default view and a number counter of at most `FIRST_NUMBER`, and keeps its history. Do not use `Page::is_blank` for this: it also compares the id counter of the document, so a shape drawn and undone makes it `false`.
- `UndoIn` and `RedoIn` also work when that page is the current one by then, without emptying the log, and drop missing or locked ids from its selection. Clearing empties the selection of the page.
- `Page::heap_bytes` is `pub(crate)`. The test helper `Page::with_document` is already there.
- `PageLog` after each push: over the byte budget it drops the oldest undo entries, then the oldest redo entries, never the entry just pushed. The entry limit is for the undo stack.

## Out of scope

- Interface. Desktop shortcuts; the commands appear in the command palette.

## Files owned

- `crates/draw-core/src/core/` (`editor.rs`, `command.rs`, `history.rs`, `keymap.rs`, `command_palette.rs`)
- `crates/draw-core/src/machine/`
- `src/shell/command_palette.rs` (list)
- `tests/fuzz.rs`, `tests/model.rs`
- Added in the spec step: `crates/draw-core/src/core/page_log.rs` (new), `core/mod.rs` (its declaration), `core/document.rs` (`heap_bytes`)

## Subtasks (one commit each)

- [x] spec — `docs(T250): …`
- [x] tests — `test(T250): …`
- [x] models — `feat(T250): …`
- [x] behaviour — `feat(T250): …`
- [x] quality — `chore(T250): …`
- [x] docs — `docs(T250): …`

## Learning path

No tutorial: the task teaches no new Rust idea. The docs step updates
[[Infinite canvas, pan and zoom]].

## Log

- 2026-12-23 — Spec refined, [[ADR-T250-1 Page operations sit above the histories of the pages]] added. Branch starts from `task/T249-any-number-of-pages-in-a-drawing` (batch). AC-7 added for the palette rows named in *Out of scope*.
- 2026-12-23 — UNATTENDED CHOICE: any change in a page's history, its undo and redo included, ends the undo of the page operations before it. A deleted page is gone after the next edit.
- 2026-12-23 — UNATTENDED CHOICE: moving a page shows it, as in the prototype, even when another page was shown.
- 2026-12-23 — UNATTENDED CHOICE: a duplicated page starts with an empty history and no selection.
- 2026-12-23 — UNATTENDED CHOICE: the page commands are only in the palette of the tablet, because the plan keeps new interface off the desktop.
- 2026-12-23 — UNATTENDED CHOICE: the log of page operations is not in the snapshot, so it does not survive a restart.
- 2026-12-23 — Tests written, and checked with throwaway code: the `draw-core` unit tests, the palette tests and the page tests of `tests/fuzz.rs` passed. The code is in the stash `batch-T250-2026-12-23 scratch implementation used to check the tests`; it is not a base for the implementation. The branch does not compile until the types exist.
- 2026-12-23 — Spec corrected by that check: when the only page counts as blank, and `CommandPalette::finds`.
- 2026-12-23 — Models added. A second stash, `batch-T250-2026-12-23 stray copy of page_log.rs, safe to drop`, only holds a file written by mistake.
- 2026-12-23 — Docs done, `scripts/check.sh` green, task in review. To check by hand on the tablet: the six page rows of the command palette.
