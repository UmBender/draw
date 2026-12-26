---
id: T280
title: Undo and redo while typing
status: todo
wave: 145
branch: task/T280-undo-and-redo-while-typing
depends_on: [T279]
adrs: []
feature: "[[Text blocks]]"
tutorial: ""
tags: [task, text, core]
---

# T280 Undo and redo while typing

## Goal

`Ctrl+Z` in an open text takes back the last change, not the whole text.

## Known facts (2026-12-26)

- `TextEdit` (`crates/draw-core/src/core/tools/text.rs`) holds the text and one caret, a byte index on a `char` boundary. `Editor::text_key` routes the keys; `Editor::handle` routes `Char` and `Paste`; `src/shell/app.rs` draws the caret.
- The edited block shows its source, one monospaced cell per `char` (`text_layout::{line_col, caret_index, caret_from_point, caret_point}`).
- The core has no clock and no clipboard: the shell gives it both ([[ADR-0003 Headless core and thin shell]]).
- Editor snapshots write an open edit. A snapshot of an earlier build must still load, so a new field is optional ([[ADR-T74-1 Line-based editor snapshot format]]).
- An edit stays one undo step of the document once it is finished ([[ADR-T29-2 Text edit mode]]).
- An open edit can be a block, a shape or a grid cell; all of them behave the same.

## Spec

The spec step names the tests of each criterion and may split one; it may not drop one.

- **AC-1** — **Undo and redo.** With a text open, `Ctrl+Z` takes back the last change and `Ctrl+Shift+Z` or `Ctrl+Y` brings it back, with the caret and the selection of that moment. It replaces the rule that `Ctrl+Z` throws the edit away; an ADR amends [[ADR-T29-2 Text edit mode]].
- **AC-2** — **Steps.** Characters typed in a row are one step, which ends at a space, a line break, a move of the caret or another kind of change. A paste, a cut, a removed selection and a size change are one step each.
- **AC-3** — **The ends.** With nothing left to take back, `Ctrl+Z` does nothing: the text stays open and the document does not change. A new change drops the steps that could be brought back.
- **AC-4** — **Outside.** Finishing the text is still one undo step of the document, and `Ctrl+Z` after it works as today.
- **AC-5** — **Bounded.** The steps of one edit use at most 4 MiB; the oldest go first.
- **AC-6** — **Tablet.** Undo and Redo of the dock, and the two and three finger taps, do the same while a text is open.

## Out of scope

- Keeping the steps after the text is finished.

## Files owned

- `crates/draw-core/src/core/tools/text.rs`, `crates/draw-core/src/core/editor.rs`
- `src/shell/app.rs`, `src/shell/tablet_ui.rs`
- `site/src/text-and-formulas.md`, `docs/features/Contest cheat sheet.md`

## Subtasks (one commit each)

- [ ] spec
- [ ] tests
- [ ] models
- [ ] behaviour
- [ ] quality
- [ ] docs

## Log

- 2026-12-26 — Planned. The owner asked for full text editing in text blocks.
