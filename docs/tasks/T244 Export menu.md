---
id: T244
title: Export menu
status: review
wave: 114
branch: task/T244-export-menu
depends_on: [T243]
adrs: []
feature: "[[Touch interface]]"
tutorial: ""
tags: [task, android, ui]
---

# T244 Export menu

## Goal

An *Export* button in the dock opens a panel that says what is exported, in which format and where it goes, before anything is written.

Idea `X1` of [[Tablet flows proposal]]; the decisions of the owner are there.
The screens to follow are in `docs/proposals/tablet-flows-prototype.html`
([[T238 Tablet flow prototype]]).

## Known facts (2026-12-22)

- Look and texts: flow *Export a PNG* of the prototype.
- Rules that hold: no new crate ([[ADR-0014 Minimal dependencies and no unsafe]]), `unsafe` only in `draw-sys`, the redraw budgets ([[ADR-T24-5 Redraw budgets]]), and Linux and Windows keep behaving as they do.

## Spec

`em` is `shell::export_menu::tests`, `ui` is `shell::tablet_ui::tests`, `app` is `shell::app::tests`, `ex` is `shell::export::tests`, `m` is `shell::message::tests`.

- **AC-1** — **Dock.** The dock has an *Export* button. To make room in landscape the five shapes share one button that shows the last one used (decision 6), and zoom leaves the dock on narrow windows.
  *Tests:* `ui::dock_has_export_and_one_shapes_button` — the exact control lists below, for the three docks and both hands;
  `ui::shape_button_selects_then_opens_the_shapes` — the first tap selects the last shape used, a tap on the shape in use opens the Shapes popover, the next one closes it; after Rect and then Pen the button still shows Rect.
- **AC-2** — **What.** This page (default, decision 3), what is on screen, the selection when there is one. SVG offers this page only.
  *Tests:* `em::choices_follow_the_state`; `em::opening_starts_with_this_page`
- **AC-3** — **Format.** PNG, SVG or `.draw`; PNG has *Transparent background*.
  *Tests:* `em::formats_offer_their_options`;
  `app::export_bytes_follow_the_request` — PNG, SVG and `.draw` bytes; an empty page gives `ExportError::Empty` for PNG and SVG
- **AC-4** — **Where.** *Save to gallery* (PNG only, default, decision 4), *Save to folder…*, *Share…*. The names come from the drawing and the page.
  *Tests:* `em::destinations_follow_the_format`; `em::file_names_come_from_the_drawing_and_the_page`;
  `ui::export_panel_routes_every_choice` — each control changes the menu and keeps the panel open; a destination closes it and gives one `TabletRoute::Export`; a disabled control does nothing
- **AC-5** — **Result.** Every ending has a message: done with the place, cancelled says nothing, failed gives the reason and *Try again*.
  *Tests:* `app::export_results_become_messages` — with a fake platform: done, cancelled, failed, refused (`Busy`), and a result with an unknown id is ignored;
  `em::texts_name_the_place_or_the_reason` — the exact texts below;
  `app::try_again_repeats_the_export` — a tap on the button asks for the same `ExportRequest` once;
  `app::loop_sends_and_polls_exports` — the loop calls `export_bytes`, `send_export` and `poll_exports`;
  `m::actions_name_their_button_and_command` (changed: `command()` is an `Option`); `m::saved_to_names_the_folder_and_the_file`
- **AC-6** — **Layout.** The panel fits landscape, portrait and split screen with 48 dp targets, and also runs with `--tablet-ui` on the desktop, where the three destinations write to the files folder.
  *Tests:* `ui::export_panel_fits_every_window` — 1440x900, 1280x800, 800x1280, 540x900, 400x800 and 1280x400, with and without insets, dock on the three edges: the frame is inside the safe area, controls are inside the frame, disjoint and at least 48 dp a side;
  `app::desktop_destinations_write_to_the_files_folder` — a platform without file requests, all three destinations;
  `ex::write_named_never_replaces_a_file`

### Dock

| Dock | Controls, right-handed order |
|------|------------------------------|
| Expanded (19) | Grip, Pen, Eraser, `Shape(last)`, Text, Select, three colours, Style, Undo, Redo, PagePrev, Pages, PageNext, Zoom, Export, OpenPalette, ToggleCollapse |
| Medium and side docks (12) | as today, with Export where Zoom was |
| Compact (7) | Pen, Eraser, Style, Undo, Export, OpenPalette, ToggleCollapse |

Medium keeps its `OpenPopover(Shapes)` button, because Text and Select live in that popover. *Fit* and *Reset view* stay in the command list.

### `src/shell/export_menu.rs` (new, no GPU and no platform calls)

Every enum and struct derives `Debug, Clone, Copy, PartialEq, Eq`; the first two enums and `ExportMenu` also derive `Default`.

```rust
pub enum ExportWhat { #[default] Page, Screen, Selection }
pub enum ExportFormat { #[default] Png, Svg, Draw }
impl ExportFormat {
    pub const fn extension(self) -> &'static str;  // "png", "svg", "draw"
    pub const fn mime(self) -> SafMimeType;        // PngImage, SvgImage, DrawDocument
}
pub enum ExportDestination { Gallery, Folder, Share }
impl ExportDestination { pub const fn target(self) -> FileTarget; }

pub enum ExportControl {
    What(ExportWhat), Format(ExportFormat), Transparent, To(ExportDestination),
}

pub struct ExportMenu { pub what: ExportWhat, pub format: ExportFormat, pub transparent: bool }
impl ExportMenu {
    /// The menu as the panel opens: `what` is Page, the rest is kept.
    pub const fn opened(self) -> Self;
    /// `what` as it can be now: Page for SVG and .draw, and for a selection that is gone.
    pub fn what_now(self, has_selection: bool) -> ExportWhat;
    /// Page, Screen, Selection for PNG; Page for SVG; empty for .draw.
    pub fn whats(self) -> &'static [ExportWhat];
    pub fn is_enabled(self, control: ExportControl, has_selection: bool) -> bool;
    pub fn is_active(self, control: ExportControl, has_selection: bool) -> bool;
    /// Gallery for PNG, else Folder: drawn as the main button.
    pub const fn main_destination(self) -> ExportDestination;
    /// After a tap; unchanged when the control is disabled or a destination.
    pub fn chosen(self, control: ExportControl, has_selection: bool) -> Self;
    /// What a destination asks for; None when it is disabled.
    pub fn request(self, to: ExportDestination, page: usize, has_selection: bool)
        -> Option<ExportRequest>;
}

/// `what` and `transparent` are already as they can be: `transparent` is
/// false unless the format is PNG and `what` is not Screen.
pub struct ExportRequest {
    pub what: ExportWhat, pub format: ExportFormat, pub transparent: bool,
    pub to: ExportDestination, pub page: usize, // page from 0
}

/// `drawing` is the name without extension. The result went through `clean_file_name`.
pub fn file_name(drawing: &str, request: ExportRequest) -> String;
pub fn result_message(request: ExportRequest, name: &str, outcome: &FileOutcome) -> Option<Message>;
pub const fn control_label(control: ExportControl, narrow: bool) -> &'static str;
```

- `is_enabled`: `What(w)` when `whats()` has it (and Selection needs a selection); `Format` always; `Transparent` for PNG when `what_now` is not Screen; `To(Gallery)` for PNG only; Folder and Share always.
- `is_active`: `What` compares with `what_now`; `Transparent` is active when enabled and set; `To` is active for `main_destination`.
- File names, for the drawing `graphs` and the second page: `graphs-p2.png` (page and screen), `graphs-p2-selection.png`, `graphs-p2.svg`, `graphs.draw`.

| Control | Label | Narrow |
|---------|-------|--------|
| What | `This page`, `On screen`, `Selection` | the same |
| Format | `PNG image`, `SVG vector`, `.draw file` | `PNG`, `SVG`, `.draw` |
| Transparent | `Transparent background` | the same |
| To | `Save to gallery`, `Save to folder…`, `Share…` | `Gallery`, `Folder…`, `Share…` |

| Outcome | Message | Action |
|---------|---------|--------|
| Done, the place holds a `/` | `Saved to Pictures/draw: graphs-p2.png` | — |
| Done, another place `P` (the document's name) | `Saved: P` | — |
| Done to gallery or folder, no place | `Saved: graphs-p2.png` | — |
| Done to share, any place | `Sent to the share screen: graphs-p2.png` | — |
| Cancelled | none | — |
| Failed | `Could not export: ` and the reason; `the storage is full` when the reason holds `(os error 28)` | *Try again* |

### `src/shell/message.rs`

- `MessageAction::ExportAgain(ExportRequest)`, label `Try again`.
- `MessageAction::command(self) -> Option<Command>`: `None` for `ExportAgain`, `Some` of today's command for the others.
- `pub fn saved_to(path: &Path) -> Self`: today's text of a written PNG (`Saved to X: F`, or `Saved: F`); `png_exported` and `svg_exported` use it.

### `src/shell/tablet_ui.rs` and `src/shell/ui_shapes.rs`

- `Icon::Export`: the prototype's `export` icon, an arrow up out of a tray.
- `ActivePopover::Export`; `DockControlKind::Shape(Tool)` (group Tools, icon of the tool) and `DockControlKind::Export(ExportControl)` (no icon, text label). `OpenPopover(Export)` is in the group Menu, borderless, with `Icon::Export`.
- `TabletUiState` gains `pub export: ExportMenu` and `pub last_shape: Option<Tool>`.
- `pub fn shape_button_tool(state: &TabletUiState, editor: &Editor) -> Tool`: the tool in use if it is Line, Arrow, Rect, Ellipse, Grid or Bucket; else `last_shape`; else Line. `route` stores the tool in use in `last_shape` first thing, for every event, when it is one of these six.
- `Shape(tool)`: when `editor.tool() == tool` it toggles the Shapes popover, else it closes any popover and applies `SetTool(tool)`. It is active when it is the tool in use or the Shapes popover is open. `anchor_popover_origin` takes it as the anchor of Shapes.
- Opening `OpenPopover(Export)` sets `state.export = state.export.opened()`.
- `TabletRoute::Export(ExportRequest)`: from an enabled `To`, which also closes the popover. Other enabled controls store `chosen(..)` and give `Redraw`. A disabled one gives `Swallow`.
- `fn layout_export_popover(safe: Aabb, state: &TabletUiState) -> (Vec2, Vec<DockControl>)`. "Has a selection" is `editor.selection_bounds().is_some()`, used by routing and drawing.
  - Width `min(520, safe.width() - 2 * FLOAT_GAP_DP)`. Four rows of `MIN_TARGET_DP`, `MIN_GAP_DP` apart, with `POPOVER_PAD_DP` around: What (3), Format (3), Transparent (whole width), To (3), in equal columns.
  - All ten controls are always laid out, so the panel does not jump. What is not available is drawn dimmed, as `dock_control_is_disabled` does today.
  - Labels are narrow when a column is under 140 dp.

### `src/shell/export.rs`

```rust
/// Writes `bytes` to `name` in `dir`, or to `stem-1.ext`, `stem-2.ext`, … when
/// it exists. Never replaces a file; a failed write leaves no partial file.
pub fn write_named(dir: &Path, name: &str, bytes: &[u8]) -> Result<PathBuf, ExportError>
```

### `src/shell/app.rs`

- `TabletShell` gains `export_asked: Option<ExportRequest>` and `export_sent: Option<SentExport>`, with `struct SentExport { id: FileRequestId, request: ExportRequest, name: String }`.
- `dispatch_with_shell`: `TabletRoute::Export(request)` and a tap on `ExportAgain(request)` set `export_asked` and return true. Other actions apply their command as today.
- `fn export_bytes<G: Gpu>(ctx: &mut RenderCtx<G>, frame: &CachedFrame<G>, editor: &Editor, request: ExportRequest) -> Result<Vec<u8>, ExportError>`
  - PNG of the page or selection: `page_image::render` with the samples of the frame, then `export::encode_png`. PNG of the screen: `frame.read_view`, as `Ctrl+E`.
  - SVG: `Empty` when `page_image::content_box` of the page is `None`, else `document_to_svg` of `Editor::page_document` with the fonts of `export_svg`; share that code.
  - `.draw`: `editor.file().to_text()`.
- `fn send_export<P: Platform>(platform: &mut P, shell: &mut TabletShell, request: ExportRequest, name: String, bytes: Result<Vec<u8>, ExportError>, files_dir: Option<&Path>)`
  - An error in `bytes` is a `Failed` with its `Display`.
  - `Platform::request_file`: `Ok(id)` fills `export_sent`; `Err(Unsupported)` writes with `export::write_named` and says `Message::saved_to`; without a folder it fails with `paths::NO_FILES_DIR`; any other error is a `Failed` with its `Display`, and leaves `export_sent` alone.
- `fn poll_exports<P: Platform>(platform: &mut P, shell: &mut TabletShell)`: takes every result; the one whose id is in `export_sent` clears it and says `result_message`; others are dropped. Called each turn next to `serve_effects`.
- `present_turn` serves `export_asked` where it serves `export_pending`: after the frame, only when `!frame.rerender`, then `schedule_update`. An asked export counts as pending for `skip_idle`.
- The drawing name is the file stem of `DrawingStore::path`, else of the save path, else `drawing`. `present_turn` gets it as a new `&str` parameter.
- Each ending is logged with `diag::log`: Info, or Error for a failure.

### For the tests step

- These existing tests pin what AC-1 changes, and may be updated only for that: `size_class_reflows_expanded_1440x900_medium_800x1280_and_compact_540x900_inside_safe_insets` (`Tool(Rect)` in the Expanded dock becomes `Shape(_)`), and any other `ui` test that finds a shape or Zoom button in a dock that no longer has it.

## Out of scope

- All pages in one go. PDF export (idea L3, later). A preview of the image in the panel.
- *Copy image* in the panel. *Export* in the selection bar.

## Files owned

- `src/shell/export_menu.rs` (new)
- `src/shell/mod.rs` (module line)
- `src/shell/tablet_ui.rs`
- `src/shell/ui_shapes.rs` (icons)
- `src/shell/app.rs` (wiring)
- `src/shell/export.rs`
- `src/shell/message.rs` (*Try again* and `saved_to`; added by the spec step)
- `docs/features/Touch interface.md`

## Subtasks (one commit each)

- [x] spec — `docs(T244): …`
- [x] tests — `test(T244): …`
- [x] models — `feat(T244): …`
- [x] behaviour — `feat(T244): …`
- [x] quality — `chore(T244): …`
- [x] docs — `docs(T244): …`

## Learning path

No tutorial: the task teaches no new Rust idea.

## Log

- 2026-12-23 — Spec written. `src/shell/message.rs` added to *Files owned*: *Try again* must repeat an export with its choices, which no `Command` can carry.
- 2026-12-23 — UNATTENDED CHOICE: the panel always opens on *This page*, also with a selection (decision 3); the prototype opened on the selection. The format and the background of the last export are kept while draw runs.
- 2026-12-23 — UNATTENDED CHOICE: *On screen* has no transparent background. It is the picture that is on the screen, dots included, as with `Ctrl+E`.
- 2026-12-23 — UNATTENDED CHOICE: the switch reads *Transparent background* (AC-3), off by default, instead of the prototype's *Canvas colour behind*.
- 2026-12-23 — UNATTENDED CHOICE: *Bucket fill* counts as a shape for the Shapes button, so the tool in use is always visible in landscape.
- 2026-12-23 — UNATTENDED CHOICE: *Copy image* of the prototype is left out; AC-4 names three destinations.
- 2026-12-23 — Tests written. They do not compile yet: `cargo check --tests` reports only the items this note names and errors that follow from them, so the tests were never run. The module line of `export_menu` is in `mod.rs`. A format tap changes only `format`; `what` and `transparent` come back with PNG. `SentExport` needs no derive for the tests. Two tests were added to those of the spec: `app::loop_sends_and_polls_exports` and `m::saved_to_names_the_folder_and_the_file`.
- 2026-12-23 — UNATTENDED CHOICE: a share says *Sent to the share screen*, because Android does not report whether the file was sent.
- 2026-12-23 — Models added; tests compile. Left for the behaviour step: every `todo!()` (`grep -rn 'todo!' src/shell`), the dock layouts and labels, `route` (`last_shape`, `Shape`, `Export`), and the `app.rs` wiring of AC-5.
- 2026-12-23 — Behaviour done; all tests pass. Left: quality (clippy, fmt, `scripts/check.sh`), then docs (`docs/features/Touch interface.md`, status `review`).
- 2026-12-23 — Quality done: `scripts/check.sh` and `scripts/android.sh check` green. Four assertions of the committed tests (three in `app.rs`, one in `export_menu.rs`) were rewritten only to satisfy clippy (`manual_assert_eq`, `assert_is_empty`, case-sensitive extension); they check the same things. Left: docs.
- 2026-12-23 — Docs done (`docs/features/Touch interface.md`); status `review`. To check by hand on the tablet: a PNG to the gallery, to a folder and shared; the panel in landscape, portrait and split screen.
