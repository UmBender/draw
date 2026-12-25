---
id: T260
title: Settings that are remembered
status: review
wave: 130
branch: task/T260-settings-that-are-remembered
depends_on: [T259]
adrs: [ADR-T260-1]
feature: "[[Touch interface]]"
tutorial: ""
tags: [task, android, ui]
---

# T260 Settings that are remembered

## Goal

What a finger does, the place of the dock, the writing hand, smoothing and dots are chosen in one panel, in full sentences, and kept when draw closes.

Idea `O1` of [[Tablet flows proposal]]; the decisions of the owner are there.
The screens to follow are in `docs/proposals/tablet-flows-prototype.html`
([[T238 Tablet flow prototype]]).

## Known facts (2026-12-22)

- Rules that hold: no new crate ([[ADR-0014 Minimal dependencies and no unsafe]]), `unsafe` only in `draw-sys`, the redraw budgets ([[ADR-T24-5 Redraw budgets]]), and Linux and Windows keep behaving as they do.
- (2026-12-25) `Editor` has no setter for smoothing or dots: `Command::CycleSmoothing` (`Off → Low → Medium → High → Off`, default `Low`) and `Command::ToggleGridSnap` change them; `editor.smoothing()` and `editor.helpers().grid_snap` read them. draw-core stays untouched.
- (2026-12-25) `shell::file::write_atomic(path, text)` writes a temporary file and renames it. It does not create the folder.

## Spec

The spec step may rename or add tests; it may not drop a criterion.
Tests are in `shell::settings::tests` unless another module is named.

- **AC-1** — **Panel.** *Settings* in the drawing menu shows the five settings with their present values. A tap applies at once.
  *Tests:*
  - `panel_shows_every_setting`: groups, labels and order as in *Panel* below; for each group exactly one choice is chosen, and it follows the value when that is changed outside the panel.
  - `panel_fits_every_window`: every target is at least 48 dp, inside the frame, the frame inside the safe area, targets 8 dp apart; windows 1280×800, 800×1280, 540×900 and 640×400, with and without insets.
  - `tap_applies_the_choice_at_once`: each choice, the panel stays open, the document does not change.
  - `done_outside_and_keys_close_the_panel`: *Done*, a tap outside, `Escape` and `Enter` close it; a tap between two controls and any other key do nothing.
  - `shell::drawing_menu::tests::settings_row_opens_the_panel`: the row closes the menu, commits an open text and opens the panel, not the palette.
  - `shell::back::tests::back_closes_the_settings`: `topmost` is `BackLayer::Menu`; one Back closes only the panel.
  - `shell::app::tests::settings_panel_takes_finger_taps`: with *Moves the page*, one finger can tap a choice and *Done*.
  - `shell::command_palette::tests::commands_view_has_no_quick_actions`, rewritten: the palette has only commands.
- **AC-2** — **Kept.** They are saved to a small file in the state folder and loaded at start.
  *Tests:*
  - `settings_round_trip`: all 96 combinations, through text and through a file.
  - `file_text_is_pinned`: the text in *File* below, for the defaults and for one other value of each key.
  - `missing_file_or_folder_gives_the_defaults`: nothing is created by loading; the first change creates the folder and the file, with no temporary file left.
  - `changes_made_elsewhere_are_saved`: `CycleSmoothing`, `ToggleGridSnap` and a new `dock_edge`, each followed by `turn`.
  - `dragging_the_grip_saves_only_at_the_end`: nothing is written while `ui.dragging_grip`.
  - `start_applies_the_file_over_a_restored_editor`: an editor with other smoothing and dots gets the values of the file.
  - `opening_another_drawing_keeps_the_settings`: `Editor::apply_file` with a file saved from an editor with other values changes none, and `turn` writes nothing.
  - `desktop_interface_never_touches_the_file`: `start(false, …)` is `None`, changes nothing, and `turn` writes nothing.
  - `failed_write_keeps_the_values_in_memory`: with no state folder, and with a folder path that is a file; `keep` returns `false`, `settings()` is the new value, and the same value is not tried again.
- **AC-3** — **Damaged file.** Unknown keys are ignored; a damaged file gives the defaults and is not overwritten until a setting changes.
  *Tests:*
  - `damaged_file_gives_the_defaults`: a known key with an unknown value, a line that is not a pair, and bytes that are not UTF-8; the bytes stay after `turn` without a change, and are replaced after a change.
  - `unknown_keys_are_ignored`: also blank lines, `\r\n`, a missing key (its default) and a repeated key (the last one wins).
  - `any_text_parses_without_panic` (proptest).

### Panel

Centred in the safe area, over the canvas, drawn where the rename field of the canvas is drawn (`draw_tablet_chrome`). It takes every event except `Resize`; `PointerDown` with the left button acts, all else but `Escape` and `Enter` is swallowed.

| Group label | Choices, in order |
|---|---|
| `A finger on the canvas` | `Moves the page`, `Draws` |
| `Dock position` | `Top`, `Left`, `Right` |
| `Writing hand` | `Right`, `Left` |
| `Anti-tremor` | `Off`, `Low`, `Medium`, `High` |
| (none) | the switch `Dots on the canvas`, chosen when on; a tap flips it |

Title `Settings`, hint `draw remembers these when it closes.`, button `Done`.

Sizes in dp: width `min(620, safe width − 16)`, padding 16, gap 8. The choices of a group share its width equally, 48 high.

- **Tall** (safe height ≥ 536): title 40; four groups of label 24 + choices 48 + gap 8; switch 48 across the whole width; hint 24; gap 8; *Done* 96×48 at the right. Height 520.
- **Short** (below 536): no title and no hint. Two columns 16 apart, two rows: finger, dock; hand, anti-tremor. Under them the switch as wide as the left column and *Done* 96×48 at the right. Height 240.

### File

`settings` in `paths::state_dir()`: UTF-8, one `key value` line per setting, in this order. The defaults are the values of today:

```text
finger move
dock top
hand right
smoothing low
dots off
```

Values: `finger` `move|draw`; `dock` `top|left|right`; `hand` `right|left`; `smoothing` `off|low|medium|high` (`SmoothingLevel::label`); `dots` `off|on`. The key ends at the first space; the rest of the line, trimmed, is the value. A line that is not blank and has no space is damage. Unknown keys are not written back.

### Types and signatures (`src/shell/settings.rs`)

```rust
/// The name of the file in the state folder.
pub const FILE_NAME: &str = "settings";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Settings {
    pub finger_draws: bool,
    pub dock_edge: DockEdge,
    pub handedness: Handedness,
    pub smoothing: SmoothingLevel,
    pub dots: bool,
}
impl Settings {
    pub fn of(editor: &Editor, shell: &TabletShell) -> Self;
    /// Through `CycleSmoothing` and `ToggleGridSnap`, only where they differ.
    pub fn apply(self, editor: &mut Editor, shell: &mut TabletShell);
    pub fn with(self, choice: SettingChoice) -> Self;
    pub fn to_text(self) -> String;
    /// `None` when `text` is damaged.
    pub fn parse(text: &str) -> Option<Self>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingChoice {
    Finger(bool), // true: draws
    Dock(DockEdge),
    Hand(Handedness),
    Smoothing(SmoothingLevel),
    Dots, // flips
}
impl SettingChoice {
    pub const fn label(self) -> &'static str;
    pub fn is_chosen(self, settings: Settings) -> bool;
}

#[derive(Debug, Clone, PartialEq)]
pub struct SettingsLayout {
    pub frame: Aabb,
    pub title: Option<Aabb>,
    pub groups: Vec<(&'static str, Aabb)>, // the four labels
    pub choices: Vec<(SettingChoice, Aabb)>, // 12, in the order of the table
    pub hint: Option<Aabb>,
    pub done: Aabb,
}
pub fn layout(viewport: Vec2, insets: SafeInsets) -> SettingsLayout;
/// Commits an open text, closes the popover, sets `shell.settings_open`.
pub fn open(editor: &mut Editor, shell: &mut TabletShell, effects: &mut Vec<Effect>) -> bool;
/// Returns whether the view needs a redraw.
pub fn handle(editor: &mut Editor, shell: &mut TabletShell, event: &InputEvent) -> bool;
pub fn draw<G: Gpu>(ctx: &mut RenderCtx<G>, layout: &SettingsLayout, settings: Settings);

/// The file and the values last kept.
#[derive(Debug)]
pub struct SettingsFile { path: Option<PathBuf>, kept: Settings }
impl SettingsFile {
    pub fn load(state_dir: Option<&Path>) -> Self;
    pub const fn settings(&self) -> Settings;
    /// Keeps and writes `settings` if they differ. Returns whether a file was
    /// written; a failure is logged once (`diag::log`, `Level::Error`).
    pub fn keep(&mut self, settings: Settings) -> bool;
}
/// `None` without the tablet interface; else loads the file and applies it.
pub fn start(tablet_ui: bool, state_dir: Option<&Path>, editor: &mut Editor,
    shell: &mut TabletShell) -> Option<SettingsFile>;
/// Once per loop turn; nothing while the dock grip is dragged.
pub fn turn(file: &mut Option<SettingsFile>, editor: &Editor, shell: &TabletShell) -> bool;
```

### Wiring

- `TabletShell` gets `pub settings_open: bool` (default `false`).
- `app::run`: `settings::start` right after `input_state(…)` (the drawing and snapshot are restored by then), and `settings::turn` after `tick_store`. `state_dir` is cloned for `snapshots_dir`.
- `dispatch_with_shell`: `settings::handle` beside the rename field. The `screen` flag of the finger routing (`app.rs`, where it reads `renaming.is_some()`) is also true while the panel is open; the soft keyboard is not asked for.
- `drawing_menu::choose`: `Settings` calls `settings::open`.
- `back.rs`: `topmost` and `back` treat `settings_open` like `renaming`.
- **Removed**, so no second settings screen stays: `PaletteView`, `TouchPaletteState::view`, `QuickAction`, `QuickActionButton`, `TouchPaletteLayout::quick_actions`, `TouchPaletteRoute::QuickAction`, `TOUCH_QUICK_ACTIONS`, `draw_touch_quick_actions`, `dispatch_touch_quick_action`, the `view` argument of `open_palette`, and the `finger_draws`, `dock_edge` and `handedness` arguments of `command_palette::draw_touch`.

## Out of scope

- The desktop interface.
- The pen's side button (no criterion names it) and *Snap to other shapes* (T262).

## Files owned

- `src/shell/settings.rs` (new)
- `src/shell/mod.rs` (module line)
- `src/shell/drawing_menu.rs`
- `src/shell/tablet_ui.rs`
- `src/shell/touch.rs`
- `src/shell/app.rs` (wiring)
- `src/shell/command_palette.rs` (its settings view goes; widened by the batch plan)
- `src/shell/back.rs` (the panel is a layer; widened by the batch plan)
- `docs/features/Touch interface.md`

## Subtasks (one commit each)

- [x] spec — `docs(T260): …`
- [x] tests — `test(T260): …`
- [x] models — `feat(T260): …`
- [x] behaviour — `feat(T260): …`
- [x] quality — `chore(T260): …`
- [x] docs — `docs(T260): …`

## Learning path

No tutorial: the task teaches no new Rust idea.

## Log

- 2026-12-25 — UNATTENDED CHOICE: the five settings are those of AC-1; the pen's side button of the prototype is left out.
- 2026-12-25 — UNATTENDED CHOICE: a centred panel replaces the settings view of the command palette, which is removed ([[ADR-T260-1 Settings file and panel]]).
- 2026-12-25 — UNATTENDED CHOICE: smoothing is called *Anti-tremor*, and opening the panel commits an open text, as the Pages panel does.
- 2026-12-25 — UNATTENDED CHOICE: one bad value makes the whole file damaged, so all five settings are the defaults, not a mix.
- 2026-12-25 — Tests step done. The types do not exist yet, so the tests do not compile. They were type-checked once against empty stubs with the signatures above and `TabletShell::settings_open`, without errors; the stubs are not in the commit. `Effect` is `draw_core::machine::Effect`. `settings::open` commits an open text as `app::open_pages` does, with `Command::GoToPage(editor.page())`. They also pin: every line of the file ends with `\n`; `handle` returns `false` for an event that does nothing; a label ends where its choices start; no key of the open panel reaches the canvas.
- 2026-12-25 — Existing tests changed in the tests step: the two `touch_palette_…` tests lost their quick action parts and that part of their names; `settings_view_has_only_the_settings` is removed with the view, and `shell::settings::tests` covers the panel; `touch_palette_lists_the_page_commands` and `commands_view_has_no_quick_actions` no longer name the view; `each_row_asks_for_its_action`, `every_old_quick_action_has_a_place`, `settings_and_commands_open_their_panels` and `app_tablet_ui_end_to_end_routes_dock_selection_bar_palette_and_pages_panel` use the panel.
- 2026-12-25 — Tests step, existing tests that pin the old view and must be updated: `command_palette.rs` (`touch_palette_layout_fits_safe_insets_with_48dp_rows_chips_and_quick_actions`, `touch_palette_routes_category_filter_row_tap_quick_actions_and_outside_dismiss`, `settings_view_has_only_the_settings`, `touch_palette_lists_the_page_commands`, `commands_view_has_no_quick_actions`), `drawing_menu.rs` (the two tests that name `PaletteView::Settings`), `app.rs` (`settings_and_commands_open_their_panels` and the test that taps `QuickAction::ToggleFingerDraws`).
- 2026-12-25 — Behaviour step done: `cargo test --workspace` is green and the code is formatted. Left for the quality step, from clippy: `app::run` is `too_many_lines` (move the `settings::start` call or another block into a helper); `SettingChoice::label` has `match_same_arms` (`Dock(Left)` and `Hand(LeftHanded)`); wildcard arms in `SettingChoice::is_chosen` and `settings::handle`. Then the rest of `scripts/check.sh`, which stopped at clippy.
- 2026-12-25 — Quality step done: `scripts/check.sh` is green. The clippy findings are fixed, with the new `app::start_session` for the restore and the settings at start. In test code, two lint fixes that change no assertion: `assert_eq!` for an `is_empty` check in `app.rs`, and `#[expect(clippy::unnecessary_wraps)]` on `Folder::dir` in `settings.rs`.
- 2026-12-25 — Docs step done; status `review`. Not checked by hand: the panel on the tablet, upright and on its side, and that the five settings come back after draw is closed and opened.
