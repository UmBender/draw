---
id: T280
title: Undo and redo while typing
status: review
wave: 145
branch: task/T280-undo-and-redo-while-typing
depends_on: [T279]
adrs: ["[[ADR-T280-1 An open text has its own undo steps]]"]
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

The rules are in [[ADR-T280-1 An open text has its own undo steps]]. Tests live in the `mod tests` of
the file named in brackets: [text] is `tools/text.rs`, [editor] `editor.rs` (in a new
`mod tests::text_undo`), [app] `src/shell/app.rs` (on `ImeRig`), [tablet_ui] `src/shell/tablet_ui.rs`.
A test marked *exists* is there today and must stay green; one marked *update* pins the old rule and
changes in the `test` step.

- **AC-1** — **Undo and redo.** With a text open, `Ctrl+Z` takes back the last change and `Ctrl+Shift+Z` or `Ctrl+Y` brings it back, with the caret and the selection of that moment. It replaces the rule that `Ctrl+Z` throws the edit away; an ADR amends [[ADR-T29-2 Text edit mode]].
  - [text] `undo_restores_text_caret_and_selection`, `undo_then_redo_gives_back_the_state_before_undo` (the caret moved before the undo included), `steps_are_not_part_of_equality`, `edit_random_changes_undo_and_redo_as_a_list_of_states` (proptest: undo to the start and redo to the end visit the same states)
  - [editor] `text_ctrl_z_takes_back_and_ctrl_shift_z_or_y_brings_back` (in a block, a shape and a cell), `text_undo_needs_the_exact_chord` (`Ctrl+Alt+Z`, `Ctrl+Shift+Y` and `Z` alone change nothing), `text_undo_ends_a_drag_that_selects`, `text_steps_are_not_written_in_a_snapshot`
  - [editor] *update*: `text_edit_mode_every_binding_types_instead_of_acting` (its `Command::Undo` arm), the test of toolbar commands whose last part says "Undo from the toolbar while editing cancels the edit instead", `text_size_memory_cancelled_edit_is_not_remembered` (see AC-4)
- **AC-2** — **Steps.** Characters typed in a row are one step, which ends at a space, a line break, a move of the caret or another kind of change. A paste, a cut, a removed selection and a size change are one step each.
  - [text] `typed_characters_are_one_step_up_to_a_space` (`one two` → `one ` → empty; a second space is a step), `line_break_and_tab_end_the_step`, `caret_move_ends_the_step` (every move function), `caret_move_that_goes_nowhere_keeps_the_step`, `typing_over_a_selection_is_one_step_with_the_next_characters`, `backspaces_in_a_row_are_one_step` (and `Delete`; one after the other are two), `paste_removed_selection_removed_word_and_size_are_one_step_each`
  - [editor] `text_cut_is_one_step`
- **AC-3** — **The ends.** With nothing left to take back, `Ctrl+Z` does nothing: the text stays open and the document does not change. A new change drops the steps that could be brought back.
  - [text] `undo_and_redo_without_a_step_change_nothing`, `new_change_drops_the_steps_to_bring_back` (a move of the caret does not), `change_that_does_nothing_is_no_step` (`Backspace` at the start, `Delete` at the end, an empty paste, a size past the ladder; the steps to bring back stay)
  - [editor] `text_undo_without_a_step_keeps_the_text_open` (key and command, undo and redo, with a history in the document that must not move), `can_undo_and_can_redo_answer_for_the_open_text`, `text_steps_start_empty_in_the_next_cell`
- **AC-4** — **Outside.** Finishing the text is still one undo step of the document, and `Ctrl+Z` after it works as today.
  - [editor] `text_edit_is_one_history_entry` (*exists*), `shape_text_edit_is_one_history_entry` (*exists*), `text_finished_after_undo_is_one_document_step`, `text_taken_back_to_its_start_leaves_no_document_step` (a new and a re-opened block), `text_size_memory_cancelled_edit_is_not_remembered` (*update*: the size is taken back, then `Esc`)
- **AC-5** — **Bounded.** The steps of one edit use at most 4 MiB; the oldest go first.
  - [text] `steps_stay_under_the_limit_and_the_oldest_go_first` (also while steps are taken back and brought back), `text_over_the_limit_keeps_no_step`
- **AC-6** — **Tablet.** Undo and Redo of the dock, and the two and three finger taps, do the same while a text is open.
  - [app] `dock_undo_and_redo_step_the_open_text`, `finger_taps_undo_and_redo_the_open_text_without_a_message`, `text_undo_restarts_the_soft_keyboard` (key, dock and finger taps; not when there was no step)
  - [app] `gesture_undo_speaks_only_when_it_changed_something` (*exists*)
  - [tablet_ui] `dock_undo_and_redo_are_enabled_by_the_open_text`

### Types and signatures

`crates/draw-core/src/core/tools/text.rs`

```rust
/// Most bytes the undo steps of one open text hold (ADR-T280-1).
pub const STEPS_MAX_BYTES: usize = 4 * 1024 * 1024;

/// What undo and redo give back.
#[derive(Debug, Clone, PartialEq)]
struct Moment { text: String, caret: usize, fixed: usize, size: f32, resized: bool }

/// A run of changes that joins in one step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Run { Typing, Backspace, Delete }

/// The steps of an open text.
#[derive(Debug, Clone, Default, PartialEq)]
struct Steps { undo: VecDeque<Moment>, redo: VecDeque<Moment>, bytes: usize, run: Option<Run> }

// TextEdit: new private field `steps: Steps`, empty in every constructor and
// in `read_snapshot`; `write_snapshot` does not change. `PartialEq` is written
// by hand instead of derived: it compares every field but `steps`.
/// Takes back the last change. Returns whether there was one.
pub fn undo(&mut self) -> bool;
/// Brings back the last change taken back. Returns whether there was one.
pub fn redo(&mut self) -> bool;
/// Whether there is a change to take back.
pub fn can_undo(&self) -> bool;
/// Whether there is a change to bring back.
pub fn can_redo(&self) -> bool;
/// Bytes the steps hold: each text and `size_of::<Moment>()`.
pub fn steps_bytes(&self) -> usize;
/// Keeps the state before a change, unless the change joins the open run.
fn record(&mut self, run: Option<Run>);
```

- `record` runs just before a change that will happen, never before one that does nothing. It joins
  (keeps no state) only when `run` is `Some`, equals `steps.run` and nothing is selected. Otherwise
  it pushes the current `Moment` to the back of `undo`, empties `redo` and trims. Both ways it then
  sets `steps.run = run`.
- `insert`: `Run::Typing`, and `steps.run = None` after a whitespace `char`. `tab`: the same as one
  whitespace `char`. `backspace` and `delete` with nothing selected: `Run::Backspace` and
  `Run::Delete`. With a selection, and in `paste`, `delete_word` and `step_size`: `None`.
  `backspace` may no longer go through `left`, which ends the run.
- `go`, `select_all`, `set_caret`, `set_caret_at` and `extend_to` set `steps.run = None` when the
  caret or the fixed end changed, and only then. They leave `redo` alone.
- `undo` pops the back of `undo`, pushes the current `Moment` to the back of `redo`, restores and
  sets `steps.run = None`; `redo` is the mirror. Both trim after it.
- Trim: while `bytes > STEPS_MAX_BYTES`, drop the front of `undo`, or of `redo` when `undo` is empty.

`crates/draw-core/src/core/editor.rs`

```rust
// Editor: new private field `text_walks: u32`, 0 in both constructors, not in
// snapshots and not compared by `PartialEq for Editor`.
/// How many steps of open texts were taken back or brought back (ADR-T280-1).
pub fn text_walks(&self) -> u32;
/// Takes back (`redo` false) or brings back the last change of the open text.
/// Returns whether the view changed.
fn step_text(&mut self, redo: bool) -> bool;
```

- `step_text`: when the edit has a step, it takes it, calls `end_text_selection_drag` and adds one to
  `text_walks` (`wrapping_add`). With no step it changes nothing, a drag included.
- `text_key`: `Key::Z` with exactly `Ctrl` is `step_text(false)`; `Key::Z` with exactly
  `Ctrl+Shift` and `Key::Y` with exactly `Ctrl` are `step_text(true)`.
- `apply` with a text open: `Command::Undo` and `Command::Redo` return `step_text(..)`. The guards
  of the palette and the sheet stay before it. `cancel_text` stays for `apply_file`.
- `can_undo` and `can_redo` ask the open edit when there is one, else they work as today.

`src/shell/app.rs`

- `InputState` gets `text_walks: u32` (0 by default). Where `gather_input` computes `restart`, it is
  also true when `editor.text_walks()` differs from the stored count, which is then updated.
- No change to the dock, to `apply_touch_action` or to `dock_control_is_disabled`: they already go
  through `Editor::apply`, `can_undo` and `can_redo`. A finger tap on an open text shows no
  "Undone", because the document did not change. `src/shell/tablet_ui.rs` only gets its test.

## Out of scope

- Keeping the steps after the text is finished.

## Files owned

- `crates/draw-core/src/core/tools/text.rs`, `crates/draw-core/src/core/editor.rs`
- `src/shell/app.rs`, `src/shell/tablet_ui.rs`
- `site/src/text-and-formulas.md`, `docs/features/Contest cheat sheet.md`

## Subtasks (one commit each)

- [x] spec
- [x] tests
- [x] models
- [x] behaviour
- [x] quality
- [x] docs

## Log

- 2026-12-26 — Planned. The owner asked for full text editing in text blocks.
- 2026-12-26 — Spec written, with ADR-T280-1.
- 2026-12-26 — UNATTENDED CHOICE: the defaults of the plan are used: each step keeps the text, caret and selection before it; throwing everything away means taking back all the steps and `Esc`; steps are not in snapshots; `Ctrl+Y` also brings back, as for shapes.
- 2026-12-26 — UNATTENDED CHOICE: `Backspace` in a row is one step, and `Delete` in a row too. AC-2 does not say it; one step for each character would make `Ctrl+Z` slow after a held key.
- 2026-12-26 — UNATTENDED CHOICE: redo gives back the state seen when `Ctrl+Z` was pressed, so its caret is where it was then, not always after the change.
- 2026-12-26 — Spec correction: `TextEdit` equality ignores `steps` (manual `PartialEq` over the saved fields, as `Editor` does), because the snapshot round-trip tests compare editors with an open text. Test: [text] `steps_are_not_part_of_equality`.
- 2026-12-26 — Tests that pinned the old rule and were updated, beyond the spec's list: `text_ctrl_z_while_editing_cancels_edit` and `shape_text_ctrl_z_cancels_edit` (now `..._takes_back_the_typing`), `paste_event_then_ctrl_z_discards_the_new_block` (now `..._takes_back_the_paste`), the test after it, `text_closed_during_a_drag_ends_the_drag` (its `Ctrl+Z` case is `text_undo_ends_a_drag_that_selects`).
- 2026-12-26 — Tests written. `draw-core` tests do not compile yet, only because `undo`, `redo`, `can_undo`, `can_redo`, `steps_bytes`, `STEPS_MAX_BYTES`, `Moment` and `text_walks` are missing; the four shell tests compile and fail. `tests/fuzz.rs` needs no change: it closes an open text before it undoes.
- 2026-12-26 — UNATTENDED CHOICE: a finger tap that undoes a change of an open text shows no "Undone" message; the text itself shows it.
- 2026-12-26 — Behaviour done; `cargo test` is green.
- 2026-12-26 — Files owned widened to `tests/fuzz.rs` (and its `.proptest-regressions`): the three snapshot round-trip tests asked a loaded editor to stay equal to the original after `Ctrl+Z` in the open text, which contradicts AC-1 (`text_steps_are_not_written_in_a_snapshot`). The earlier line saying the file needs no change was wrong. `check_snapshot_continues_equal` now also asserts that a loaded text has no steps, and gives neither editor an undo or redo key while the text open at the snapshot stays open; every other event is compared as before. Owner: please review this test change.
- 2026-12-26 — Quality done; `scripts/check.sh` and `scripts/android.sh check` are green. Clippy rejected the committed tests in `tools/text.rs`, so three lint-only edits were made there (a local renamed to `after_go`, a `Before` type alias, `const UNIT` moved to the top of its test); no input or assertion changed.
- 2026-12-26 — Docs done. No tutorial. Files owned widened, because they named the old rule: `crates/draw-core/src/core/sheet.rs` (the sheet row is now "Ctrl+Z, Ctrl+Y: Undo / redo typing") with `site/src/generated/shortcuts.md`, `docs/features/Text blocks.md`, `docs/features/Text in shapes.md`, `docs/architecture/Keymap.md`.
- 2026-12-26 — Manual check for the owner, on the tablet: with a text open, the dock's Undo and Redo and the two and three finger taps step the text, and the soft keyboard does not bring back the word it was composing.
