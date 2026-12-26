---
id: T279
title: Cut and copy text in a block
status: review
wave: 144
branch: task/T279-cut-and-copy-text-in-a-block
depends_on: [T278]
adrs: ["[[ADR-T279-1 Text copied from an open text leaves as a clipboard effect]]"]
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

Tests live in the `mod tests` of the file named in brackets: [text] is `tools/text.rs`, [editor]
`editor.rs` (in `mod tests::text_selection`), [app] `src/shell/app.rs` (beside the tests of
"system clipboard (T261)", on `ImeRig`). A test marked *exists* is there today and must stay green.

- **AC-1** — **Copy and cut.** With a text open, `Ctrl+C` puts the selected text on the system clipboard as written, and `Ctrl+X` also removes it. With nothing selected they do nothing, and never touch the shapes.
  - [text] `selected_text_is_the_source_between_the_ends` (accents, a line break, a formula; both directions; `None` for no selection)
  - [editor] `text_ctrl_c_and_x_write_the_selection_to_the_clipboard` (in a block, a shape and a cell), `text_ctrl_c_and_x_without_a_selection_do_nothing`, `text_ctrl_c_and_x_leave_the_shapes_and_their_copy`, `text_copy_needs_exactly_ctrl`
  - [app] `text_keys_write_the_clipboard_with_and_without_the_tablet_ui`, `text_cut_restarts_the_soft_keyboard`
- **AC-2** — **Paste.** `Ctrl+V` replaces the selection, on every platform, with the rules of [[ADR-T83-1 Paste text through an input event]].
  - [app] `text_paste_replaces_the_selection_with_and_without_the_tablet_ui`, `text_cut_and_paste_in_one_frame_use_the_new_text`, `text_paste_of_nothing_keeps_the_selection`
- **AC-3** — **Shapes as before.** With no text open, `Ctrl+C`, `Ctrl+X` and `Ctrl+V` work on shapes as today; on Android the newest copy still wins ([[ADR-T261-1 The clipboard is described first and read on paste]]).
  - [editor] `copy_and_cut_report_copied_only_when_something_was_taken` (*exists*)
  - [app] `copied_shapes_put_their_text_on_the_clipboard` (*exists*), `paste_puts_text_from_another_app_on_the_page` (*exists*), `clipboard_is_read_only_on_paste` (*exists*), `newest_of_copied_text_and_copied_shapes_is_pasted`, `copied_text_leaves_the_copied_shapes_without_a_described_clipboard`

### Types and signatures

No new type. `ClipboardOp::Write` and `Effect::Clipboard` exist; `machine/effect.rs` and
`input_map.rs` do not change.

`crates/draw-core/src/core/tools/text.rs`

```rust
// TextEdit
/// The selected part of the text, as typed; `None` when nothing is selected.
pub fn selected_text(&self) -> Option<&str>;
```

`crates/draw-core/src/core/editor.rs`

```rust
/// Asks for the selected text on the clipboard, and with `cut` removes it.
/// Returns whether the view changed.
fn copy_open_text(&mut self, cut: bool) -> bool;
```

- `text_key`: `Key::C` and `Key::X` with exactly `Ctrl` call it. With a selection it queues one
  `Effect::Clipboard(ClipboardOp::Write(text))` in `self.effects`; `cut` then removes the
  selection with `TextEdit::delete`. It returns `true` only for a cut that removed something: a
  copy changes nothing on screen and keeps the selection. With no selection it queues nothing.
- `Effect::Copied` is never queued with a text open, and the copied shapes are not touched.

`src/shell/tablet_ui.rs`

```rust
// TabletUiState, new field after `copied_stamp`; `None` by default:
/// The stamp of the last clip that draw wrote from an open text (T279).
pub text_stamp: Option<i64>,

/// What *Paste* gives when the clipboard holds `clip`.
pub fn paste_kind_of(&self, clip: Option<ClipInfo>, editor: &Editor) -> PasteKind;
```

- `paste_kind_of` sets `own` to `false` in a clip whose stamp is `text_stamp`, then calls
  `insert_menu::paste_kind` with `copied_stamp`. `TabletUiState::paste_kind` calls it with
  `self.clip`; `paste_newest` in `app.rs` calls it in place of `insert_menu::paste_kind`.
  `insert_menu::paste_kind` does not change.

`src/shell/app.rs`

```rust
/// Puts the text copied from an open text on the clipboard and remembers its
/// stamp (ADR-T279-1).
fn write_copied_text<P: Platform>(platform: &mut P, state: &mut InputState);
```

- `gather_input` calls it after each event of `collector.drain()`, with and without the tablet
  interface. It takes every `Effect::Clipboard(ClipboardOp::Write(_))` out of `state.effects` and
  leaves the other effects in their order. For each one it calls `platform.set_clipboard_text`,
  then sets `ui.text_stamp` to the stamp of `platform.clip_info()` (`None` when it gives none).
  When it wrote something it sets `tablet_shell.ime_restart`, as a paste does, so that the soft
  keyboard forgets the word it was composing. With nothing to write it does not call the platform.

## Out of scope

- Rich text: only plain text is copied.

## Files owned

- `crates/draw-core/src/core/tools/text.rs`, `crates/draw-core/src/core/editor.rs`
- `crates/draw-core/src/machine/effect.rs`
- `src/shell/app.rs`, `src/shell/input_map.rs`
- `src/shell/tablet_ui.rs` (which copy is the newest, see *Log*)

## Subtasks (one commit each)

- [x] spec
- [x] tests
- [x] models
- [x] behaviour
- [x] quality
- [x] docs

## Log

- 2026-12-26 — Planned. The owner asked for full text editing in text blocks.
- 2026-12-26 — Spec written. A paste already replaces the selection since T278, so the tests of AC-2 that do not cut first pass before the code; they pin the rule in the shell.
- 2026-12-26 — UNATTENDED CHOICE: the default of the plan is used: the core returns the text in an effect and the shell writes it. It is the existing `Effect::Clipboard`, not a new one (ADR-T279-1).
- 2026-12-26 — UNATTENDED CHOICE: *Files owned* is widened by `src/shell/tablet_ui.rs`. Android labels every text of draw as its own, so without a remembered stamp older copied shapes would win over a newer copied text (AC-3).
- 2026-12-26 — UNATTENDED CHOICE: that stamp is not kept over a restart of the Android app; the case is described in ADR-T279-1.
- 2026-12-26 — Tests written. Those of `draw-core` do not compile until the models step adds `TextEdit::selected_text`. In `app.rs` the five tests that need a written clipboard fail; `text_paste_replaces_the_selection_with_and_without_the_tablet_ui` and `text_paste_of_nothing_keeps_the_selection` pass already, as planned.
- 2026-12-26 — Manual check for the owner: copy, cut and paste between a block and another app on Windows and on the tablet.
- 2026-12-26 — Behaviour done; `cargo test --workspace --no-fail-fast` passed. One earlier run failed once in `sheet_sessions_never_panic_and_change_nothing` (`tests/fuzz.rs`), on a random session with no `Ctrl+C` or `Ctrl+X`, so not through this task's code: after the session, `?` and `Esc` changed the snapshot (probably a text is still open after `Command::Cancel` and takes the `?`). For the owner to fix apart: the seed proptest recorded (`cc 74c0df9e…`) is not committed, it is in the stash `batch-T279-2026-12-26`.
- 2026-12-26 — Quality done: `scripts/check.sh` passed with no change to the code.
- 2026-12-26 — Docs: the feature note, the cheat sheet, the keymap, the architecture note and the site page. No tutorial. Outside *Files owned*, as for the docs of T278.
