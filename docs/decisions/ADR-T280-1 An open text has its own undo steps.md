---
id: ADR-T280-1
title: An open text has its own undo steps
status: accepted
kind: decision
date: 2026-12-26
task: T280
builds_on: [ADR-T37-1, ADR-T74-1, ADR-T278-1, ADR-T279-1]
amends: [ADR-T29-2]
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr]
---

# ADR-T280-1 An open text has its own undo steps

## Context

[[ADR-T29-2 Text edit mode]] made `Ctrl+Z` throw an open text away and refused an undo inside it,
because notes were short. Texts now have a selection, cut and paste, so one wrong key can remove a
lot, and `Ctrl+Z` then removed the rest.

## Decision

- **Undo and redo act on the open text.** While a text is open, `Ctrl+Z` and `Command::Undo` take
  back its last change; `Ctrl+Shift+Z`, `Ctrl+Y` and `Command::Redo` bring it back. They never close
  the text and never reach the history of the document. With no step left they do nothing.
  `Command::Redo` no longer finishes the text first.
- **A step is a copy of the state before the change:** text, caret, fixed end, font size and the
  `resized` flag. Undo swaps it with the state on screen, which redo then gives back. So undo
  followed by redo is always the identity, the caret included.
- **What joins.** Typed characters in a row are one step; a space, a line break or a `Tab` is the
  last character of its step. `Backspace` in a row is one step, and so is `Delete` in a row. A move
  that changes the caret or the selection ends the step. Everything else is a step of its own:
  a paste, a cut, a removed selection, a removed word, a size change. Typing over a selection starts
  a step, which the next characters join.
- **Bound.** The steps to take back and to bring back hold together at most `STEPS_MAX_BYTES`
  (4 MiB), counting each text and the size of the struct. The oldest step goes first.
- **Life.** The steps belong to the `TextEdit`. They end with it, are not written in snapshots, and
  a grid cell reached with `Tab` or `Enter` starts with none.
- `Editor::can_undo` and `Editor::can_redo` answer for the open text while there is one.
- The editor counts the steps it walked (`Editor::text_walks`). The shell restarts the soft keyboard
  when the count changed, whatever asked for the step, so the keyboard forgets its composing word.

## Alternatives considered

- **Store only the difference of each change** — less memory, more code to get wrong. Texts are
  small and the bound covers the large ones.
- **Put each step in the history of the document** — a finished text would no longer be one step.
- **Redo puts the caret after the change** — needs a second state in each step, for a caret that
  differs only when it was moved before the undo.
- **Keep a key to throw the edit away** — taking back every step and `Esc` does it.

## Consequences

- To throw an edit away the owner takes back all its steps and presses `Esc`; the document is then
  unchanged.
- In a 64 KiB text only about 64 steps fit.
- The *Undo* button of a message, tapped with a text open, also acts on the text.

## Rollback plan

Revert the T280 commits; `Ctrl+Z` throws the open text away again. Snapshots do not change.
