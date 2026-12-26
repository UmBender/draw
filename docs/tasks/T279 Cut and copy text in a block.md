---
id: T279
title: Cut and copy text in a block
status: todo
wave: 144
branch: task/T279-cut-and-copy-text-in-a-block
depends_on: [T278]
adrs: []
feature: "[[Text blocks]]"
tutorial: ""
tags: [task, text, core]
---

# T279 Cut and copy text in a block

## Goal

The selected text goes to other apps and comes back, on Linux, Windows and Android.

## Known facts (2026-12-26)

- `TextEdit` (`crates/draw-core/src/core/tools/text.rs`) holds the text and one caret, a byte index on a `char` boundary. `Editor::text_key` routes the keys; `Editor::handle` routes `Char` and `Paste`; `src/shell/app.rs` draws the caret.
- The edited block shows its source, one monospaced cell per `char` (`text_layout::{line_col, caret_index, caret_from_point, caret_point}`).
- The core has no clock and no clipboard: the shell gives it both ([[ADR-0003 Headless core and thin shell]]).
- Editor snapshots write an open edit. A snapshot of an earlier build must still load, so a new field is optional ([[ADR-T74-1 Line-based editor snapshot format]]).
- An edit stays one undo step of the document once it is finished ([[ADR-T29-2 Text edit mode]]).
- An open edit can be a block, a shape or a grid cell; all of them behave the same.

## Spec

The spec step names the tests of each criterion and may split one; it may not drop one.

- **AC-1** — **Copy and cut.** With a text open, `Ctrl+C` puts the selected text on the system clipboard as written, and `Ctrl+X` also removes it. With nothing selected they do nothing, and never touch the shapes.
- **AC-2** — **Paste.** `Ctrl+V` replaces the selection, on every platform, with the rules of [[ADR-T83-1 Paste text through an input event]].
- **AC-3** — **Shapes as before.** With no text open, `Ctrl+C`, `Ctrl+X` and `Ctrl+V` work on shapes as today; on Android the newest copy still wins ([[ADR-T261-1 The clipboard is described first and read on paste]]).

## Out of scope

- Rich text: only plain text is copied.

## Files owned

- `crates/draw-core/src/core/tools/text.rs`, `crates/draw-core/src/core/editor.rs`
- `crates/draw-core/src/machine/effect.rs`
- `src/shell/app.rs`, `src/shell/input_map.rs`

## Subtasks (one commit each)

- [ ] spec
- [ ] tests
- [ ] models
- [ ] behaviour
- [ ] quality
- [ ] docs

## Log

- 2026-12-26 — Planned. The owner asked for full text editing in text blocks.
