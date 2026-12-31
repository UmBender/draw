---
id: T265
title: Command list for touch
status: review
wave: 135
branch: task/T265-command-list-for-touch
depends_on: [T259]
adrs: []
feature: "[[Touch interface]]"
tutorial: ""
tags: [task, android, ui]
---

# T265 Command list for touch

## Goal

*All commands* is a list by group that works with the finger.

Idea `O2` of [[Tablet flows proposal]]; the decisions of the owner are there.
The screens to follow are in `docs/proposals/tablet-flows-prototype.html`
([[T238 Tablet flow prototype]]).

## Known facts (2026-12-22)

- Rules that hold: no new crate ([[ADR-0014 Minimal dependencies and no unsafe]]), `unsafe` only in `draw-sys`, the redraw budgets ([[ADR-T24-5 Redraw budgets]]), and Linux and Windows keep behaving as they do.

## Known facts (2026-12-30)

- The list opens without the soft keyboard today, but no tap can open it: `sync_ime` only looks at an open text and at the two rename fields.
- An open text is never under the list: opening the list commits it (`Editor::open_palette` calls `finish_text`), so its keyboard closes and does not come back. Corrected on 2026-12-31.
- `CommandPalette::rows()` has only the commands with a key. The six `PAGE_COMMANDS` are added by `touch_layout`.
- `topic_of` gives a command one of five topics: Tools, Style, Edit, View, Helpers. The other topics have no command.
- The manifest already has `keyboard|keyboardHidden` in `configChanges`, so attaching a keyboard does not restart the activity.

## Spec

The spec step may rename or add tests; it may not drop a criterion.
Test places: [list] `src/shell/command_palette.rs`, [app] `src/shell/app.rs`,
[back] `src/shell/back.rs`, [ime] `crates/draw-sys/src/android/ime.rs`,
[android] `tests/android.rs`; the first four in their `mod tests`.

- **AC-1** — **Keyboard.** Tapping the search field opens the keyboard; the list opens without it.
  - [list] `search_opens_the_keyboard_on_tap`: a press on `layout.search` gives `Search`; a press on a heading, a row or the gap gives `Swallow`; the field is at least 48 dp high.
  - [list] `search_label_shows_the_hint_until_it_is_used`
  - [list] `list_ends_above_the_keyboard`: with `above_keyboard`, panel and list end above it in every window size tested; a closed keyboard or one lower than the safe inset changes nothing.
  - [app] `list_opens_without_the_keyboard_and_a_tap_on_search_opens_it`: no `set_ime_visible(true)` on opening; one after the tap; a second tap asks again (the keyboard may have been dismissed); text from the keyboard filters the list.
  - [app] `closing_the_list_closes_its_keyboard`: by a tap on a row and by a tap outside; the list opened again has no keyboard.
  - [app] `list_over_an_open_text_hides_the_keyboard_until_it_closes`
  - [app] `search_key_of_the_soft_keyboard_runs_nothing`: `Enter` while searching with no keyboard attached closes the soft keyboard, and the list stays with its query; with a keyboard attached `Enter` runs the highlighted row as today.
  - [back] `back_closes_the_keyboard_then_the_list`: the query stays after the first Back; with the soft keyboard already dismissed (inset 0) one Back closes the list.
- **AC-2** — **Shortcuts.** Shown only when a keyboard is attached.
  - [list] `shortcuts_need_a_keyboard`: with none attached every row has `chord: None` and `highlighted` is `None`; with one attached every keymap row has its chord; the commands and their order are the same in both.
  - [ime] `hardware_keyboard_is_known_while_the_soft_one_is_hidden`: false at first, follows each event, emits no `RawEvent`, and does not end a composition.
  - [app] `attaching_a_keyboard_redraws_the_list`: the frame that sees the change is dirty and the next is not; `TabletShell` follows the platform both ways.
  - [app] `desktop_platforms_count_as_having_a_keyboard`: the default of `Platform::has_hardware_keyboard` is `true`.
  - [android] `android_activity_reports_the_hardware_keyboard`: `onCreate` (after `super.onCreate`) and `onConfigurationChanged` (which calls `super`) both report it, from `keyboard` and `hardKeyboardHidden`.
- **AC-3** — **Groups.** Commands are grouped and the list scrolls with the finger, with 48 dp rows.
  - [list] `touch_list_is_grouped`: scrolled from start to end, headings come in the order Tools, Style, Edit, View, Helpers, each row is under the heading of its topic, rows are 48 dp high and nothing overlaps.
  - [list] `touch_list_loses_no_command`: every row of `palette.rows()` and of `PAGE_COMMANDS` is met once, in its old order inside its group, and the page commands are the last of View.
  - [list] `search_filters_inside_the_groups`: a query leaves only the groups with a match; no match gives no heading and no row.
  - [list] `touch_palette_finger_drag_scrolls_clamped_without_firing_row_tap` (exists): the end of the scroll shows the last row whole.
  - [app] `a_new_query_starts_at_the_top_of_the_list`
- **AC-4** — **Desktop.** The desktop palette does not change: `draw`, `panel` and their tests are not edited.

## Design

Everything phase 2 has to create. Names and signatures are fixed.

**`src/shell/command_palette.rs`**

- Remove `CategoryChip`, `touch_chip_radius`, `draw_touch_chips`, `TOUCH_CHIP_TEXT_PX`, `layout_touch_grid`, `draw_centered_label` (if unused), `TouchPaletteState::category` and `TouchPaletteLayout::chips`.
- `PaletteCategory` keeps its name and loses `All` and `Default`: `ALL: [Self; 5]` in the order Tools, Style, Edit, View, Helpers. `label` and `matches` stay.
- `TouchPaletteState` gets `pub searching: bool` (the soft keyboard belongs to the search field) and `pub keyboard_attached: bool`. `Default` is written by hand: `keyboard_attached: true`, the rest zero, false or `None`. `reset` also clears `searching` and leaves `keyboard_attached`.
- `pub const TOUCH_HEADING_DP: f32 = 32.0;` and `TOUCH_HEADER_DP` goes from 36 to 48.
- `pub struct TouchPaletteHeading { pub category: PaletteCategory, pub rect: Aabb }` (`Debug, Clone, Copy, PartialEq`).
- `TouchPaletteLayout`: `panel`, `pub search: Aabb`, `list_clip`, `pub headings: Vec<TouchPaletteHeading>` (those that overlap `list_clip`), `rows`, `total_rows` (commands, without headings), `max_scroll` (headings included), `pub highlighted: Option<Command>` (the selected row of the editor, `None` with no keyboard attached).
- `TouchPaletteRow::chord` is `None` when no keyboard is attached. Rects of rows and headings are not clipped, as today.
- `TouchPaletteRoute::Search`: the search field was pressed. `route_touch_palette` returns it on the press, sets `searching` and forgets any pressed row; its signature stays.
- `pub fn above_keyboard(insets: SafeInsets, ime_bottom_dp: u16) -> SafeInsets`: `bottom` is the larger of the two, the rest is kept. `touch_layout`, `route_touch_palette` and `draw_touch` keep their signatures and get these insets from the caller.
- `fn search_label(query: &str, searching: bool) -> String`: `Search commands` for an empty query that is not being typed, else the query and `_`.
- Headings are drawn in `theme::MENU_DIM_TEXT`, 14 px, over the list, and not when their centre is outside `list_clip`. The ring of the search field uses `theme::TOOLBAR_ACTIVE` while `searching`.

**`src/shell/app.rs`**

- `sync_insets`, inside `if shell.enabled`: `shell.palette.keyboard_attached = platform.has_hardware_keyboard()`; a change makes the frame dirty.
- `dispatch_touch_palette` and the call of `draw_touch` pass `above_keyboard(shell.insets, shell.ui.ime_bottom_dp)`.
- `dispatch_touch_palette`: `Search` sets `shell.canvas_pressed` (this makes `ImeSync` ask again) and is dirty. In `Ignored`, `Enter` with `searching && !keyboard_attached` only clears `searching`. An event that changes the query sets `scroll_px` to zero.
- `sync_ime`: with no palette open, `searching` is cleared. With one open, `editing` is `shell.palette.searching`; opening the list has already committed an open text, so closing it does not open the keyboard again. With none open, `editing` is what it is today.

**`src/shell/back.rs`**

- `BackLayer::Search`, "The soft keyboard of the search field (T265)": the palette is open, `searching`, and `ui.ime_bottom_dp > 0`; checked just before the palette's `Menu`. Back clears `searching` and gives `Closed`.

**`crates/draw-sys`**

- `platform.rs`: `fn has_hardware_keyboard(&self) -> bool { true }` in `Platform`. Linux and Windows do not override it.
- `android/ime.rs`: `ImeEvent::HardwareKeyboard { attached: bool }`; `ImeState` keeps it and gives it with `pub fn hardware_keyboard(&self) -> bool`, false at first. `apply` takes it before the check of `visible`, like `Inset`.
- `android/mod.rs`: `extern "C" fn` for the row `c"nativeHardwareKeyboard"`, `c"(Z)V"` (a `u8`, attached when not 0), which pushes the event; `has_hardware_keyboard` returns the state.

**`DrawActivity.java`**

- `private static native void nativeHardwareKeyboard(boolean attached);`
- `private void reportKeyboard(Configuration config)`: attached is `config.keyboard == Configuration.KEYBOARD_QWERTY && config.hardKeyboardHidden == Configuration.HARDKEYBOARDHIDDEN_NO`.
- Called at the end of `onCreate` with `getResources().getConfiguration()`, and in `public void onConfigurationChanged(Configuration newConfig)` after `super`.

## Out of scope

- Anything the criteria do not name.

## Files owned

- `src/shell/command_palette.rs`
- `src/shell/tablet_ui.rs`
- `crates/draw-sys/src/platform.rs` (keyboard attached)
- `crates/draw-sys/src/android/`
- `src/shell/app.rs` (wiring)
- `src/shell/back.rs` (Back closes the keyboard first)
- `packaging/android/app/src/main/java/io/github/umbender/draw/DrawActivity.java`
- `tests/android.rs`
- `docs/features/Touch interface.md`

## Subtasks (one commit each)

- [x] spec — `docs(T265): …`
- [x] tests — `test(T265): …`
- [x] models — `feat(T265): …`
- [x] behaviour — `feat(T265): …`
- [x] quality — `chore(T265): …`
- [x] docs — `docs(T265): …`

## Learning path

No tutorial: the task teaches no new Rust idea.

## Log

- 2026-12-30 — Files owned widened, as the plan foresees: `back.rs`, `DrawActivity.java` and `tests/android.rs`, for AC-1 and AC-2.
- 2026-12-30 — UNATTENDED CHOICE: the defaults of the plan are used: one list with headings in place of the category chips of [[ADR-T231-1 Adaptive tablet touch interface and overlay routing]], empty groups hidden, the list above the keyboard, Back closes the keyboard first, shortcuts by the Android configuration, Linux and Windows always count as having a keyboard.
- 2026-12-30 — UNATTENDED CHOICE: with no keyboard attached no row is highlighted, and `Enter` of the soft keyboard closes that keyboard. Today it runs the highlighted row, which can be out of view.
- 2026-12-30 — UNATTENDED CHOICE: a new query scrolls the list to its top, or the first matches could be out of view.
- 2026-12-30 — UNATTENDED CHOICE: with a keyboard attached the arrows keep the order of the keymap, so the highlight can jump between groups. The order inside `CommandPalette` is shared with the desktop.
- 2026-12-30 — Tests written, not compiled: they need the types of *Design*. Changed from chips to headings, on purpose: `touch_palette_layout_fits_safe_insets_with_48dp_rows` and `touch_palette_routes_row_tap_and_outside_dismiss` and `touch_palette_visual_style_uses_clean_rows` (renamed), `touch_palette_lists_the_page_commands`, `commands_view_has_no_quick_actions`; the helper `last_rows` became `walk`. Added for AC-2: [list] `touch_state_reset_keeps_the_keyboard`. No test of `app.rs` pressed `Enter` in the list, so none changed.
- 2026-12-30 — For the tests step: existing tests of `command_palette.rs` that use chips or `PaletteCategory::All` (`touch_palette_layout_fits_safe_insets_with_48dp_rows_and_chips`, `touch_palette_routes_category_filter_row_tap_and_outside_dismiss`, `touch_palette_visual_style_uses_pill_chips_and_clean_rows`, `touch_palette_lists_the_page_commands`, `commands_view_has_no_quick_actions`, helper `last_rows`) change to headings, each with a *Log* line. `ImePlatform` in `app.rs` needs `has_hardware_keyboard`, from its `ImeState`; its tests that press `Enter` in the list need a keyboard attached.
- 2026-12-30 — Test fixed, it did not compile: `desktop_platforms_count_as_having_a_keyboard` in `app.rs` got the missing `use` of `RecordingPlatform`. Its assertion is unchanged.
- 2026-12-30 — Models done. Left for behaviour: `above_keyboard`, `search_label`, grouped `touch_layout` (headings, highlighted, chords only with a keyboard) and its drawing, the `Search` route, `ImeState` hardware keyboard, the `todo!()` arms in `app.rs` and `back.rs`, `android/mod.rs` and `DrawActivity.java`.
- 2026-12-30 — BLOCKED (batch): three defects in the committed contract, which the implementation phase may not edit. (1) [app] `list_over_an_open_text_hides_the_keyboard_until_it_closes` cannot pass: opening the list commits the open text (`Editor::open_palette` calls `finish_text`, `crates/draw-core/src/core/editor.rs`), so `rig.text()` after closing panics with `open text`. The known fact "An open text can be under the list" is wrong for this path. (2) clippy `manual_midpoint` in the test at `src/shell/command_palette.rs` (`search_opens_the_keyboard_on_tap`). (3) clippy `redundant_closure_for_method_calls` in the Back test of the search keyboard, `src/shell/back.rs`. Recommended fix: keep the editor as it is (the desktop does the same); change the end of test (1) to assert that no text is open, the document holds it and `ime_calls` stays `[true, false]`, and correct the known fact and the last sentence of the Design bullet on `sync_ime`; in (2) use `f32::midpoint`, in (3) `CommandPalette::query`. The behaviour step is written and in the stash `batch-T265-2026-12-30` (`git stash pop`): with it `cargo test --workspace` fails only test (1) and clippy fails only on (2) and (3) in what it reached. `scripts/check.sh` not run.
- 2026-12-31 — RESOLVED, the block of 2026-12-30: the owner authorised fixing the three defects of the committed tests, and nothing wider. (1) [app] `list_over_an_open_text_hides_the_keyboard_until_it_closes` now ends by checking that no text is open, that the document holds the text and that `ime_calls` stays `[true, false]`: opening the list commits the open text, and the editor stays as it is. The known fact and the last sentence of the *Design* bullet on `sync_ime` are corrected. (2) [list] `search_opens_the_keyboard_on_tap` uses `f32::midpoint`. (3) [back] `back_closes_the_keyboard_then_the_list` uses `CommandPalette::query` in place of the closure. (2) and (3) change only the form.
- 2026-12-31 — Behaviour done, restored unchanged from the stash `batch-T265-2026-12-30`, which stays as a backup: do not apply it again. `cargo test --workspace` and clippy (Linux and Windows) are green. Left for quality: `cargo fmt` (one expression in `dispatch_touch_palette`), the rest of `scripts/check.sh` and `scripts/android.sh check`; the comment in `sync_ime` still says that an open text can be under the list.
- 2026-12-31 — Quality done: `cargo fmt`, the comment in `sync_ime` corrected, `scripts/check.sh` and `scripts/android.sh check` green. The latter checks the Rust code only: `DrawActivity.java` is not compiled by it. Left: docs.
- 2026-12-31 — Docs done: [[Touch interface]] describes the grouped list, its keyboard and the shortcuts. To check by hand on the tablet: build the app (the Java of `DrawActivity` is not compiled by the gates), search with the soft keyboard and Back twice, and attach and remove a Bluetooth keyboard with the list open.
