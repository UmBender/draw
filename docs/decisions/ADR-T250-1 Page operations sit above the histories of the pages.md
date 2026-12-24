---
id: ADR-T250-1
title: Page operations sit above the histories of the pages
status: accepted
kind: decision        # decision | rollback
date: 2026-12-23
task: T250
builds_on: [ADR-0005, ADR-T49-1, ADR-T74-1, ADR-T107-1, ADR-T116-1, ADR-T249-1]
amends: [ADR-T116-1]
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr, pages, undo]
---

# ADR-T250-1 Page operations sit above the histories of the pages

## Context

Each page has its own undo history ([[ADR-T116-1 Nine pages swapped into the editor]]).
Adding, moving or deleting a page belongs to none of them: the page that holds
the history may be the one that goes away. The owner decided that a page
operation is an entry above the histories, and that undo reverts it only while
it is the latest action.

## Decision

1. **A page log.** The editor keeps one log of page operations, with an undo
   and a redo stack. Undo and redo look at the log first and at the history of
   the current page when the log has nothing.
2. **The log lives until the next edit.** Any change through the history of
   the current page (an edit, its undo or its redo) empties both stacks. So do
   opening a file and going to a page that does not exist yet, which adds
   pages. Going to an existing page keeps the log.
3. **Several operations in a row** are undone one by one, latest first. A new
   operation empties the redo stack.
4. **An entry is the edit that reverts it.** Applying an entry gives its
   inverse, which goes to the other stack. A deleted page moves into the entry
   whole, with its history, view and selection, and moves back.
5. **Undo and redo show the page that was shown** before the step they revert.
6. **Clearing a page that is not shown** is one step in the history of that
   page plus an entry in the log. When the log is emptied, the step is still in
   that page's history. Clearing the current page is `ClearAll` and has no
   entry in the log.
7. **Memory.** The log keeps at most `HISTORY_LIMIT` entries and
   `HISTORY_BYTES` estimated bytes, the oldest dropped first and the newest
   always kept ([[ADR-T49-1 Undo history capped by bytes]]). An entry that holds a page
   counts its shapes, background and history.
8. **Not saved.** The log is not part of the snapshot, the file or the
   equality of editors.

Which page is shown after an operation follows the prototype: the new page, the
copy, the moved page, or after a deletion the page that took the place (the
last one when there is none). Clearing does not change the page.

## Alternatives

- **One history for the whole drawing.** Undo would jump between pages, which
  ADR-T116-1 rejected.
- **Keep the entries under later edits.** Undo would need an order between the
  histories of all pages, and the owner chose the simple rule.
- **Save the log in the snapshot.** It needs a new version for a step that
  lives only until the next edit.

## Consequences

- A deleted page can no longer be brought back after the next edit on any page.
  The interface has to offer *Undo* right away (T251).
- Undoing past a page operation into the page's history also ends its redo. No
  content is lost: the operation is already reverted.
- Every page operation, its undo and its redo advance both document revisions,
  so the drawing is saved and the canvas is redrawn.
