---
id: T246
title: Drawings on disk
status: review
wave: 116
branch: task/T246-drawings-on-disk
depends_on: [T245]
adrs: [ADR-T246-1]
feature: ""
tutorial: ""
tags: [task, android, ui]
---

# T246 Drawings on disk

## Goal

The files of the drawings as a list with names, and the operations on them: new, rename, duplicate, delete and undo of the delete. No interface yet.

Idea `D2` of [[Tablet flows proposal]]; the decisions of the owner are there.
The screens to follow are in `docs/proposals/tablet-flows-prototype.html`
([[T238 Tablet flow prototype]]).

## Known facts (2026-12-22)

- Pure functions over a folder, tested in a temporary directory.
- Rules that hold: no new crate ([[ADR-0014 Minimal dependencies and no unsafe]]), `unsafe` only in `draw-sys`, the redraw budgets ([[ADR-T24-5 Redraw budgets]]), and Linux and Windows keep behaving as they do.

## Spec

Decisions: [[ADR-T246-1 A drawing is named by its file and deleted to a trash folder]].
`dr` is `shell::drawings::tests`, `ds` is `shell::drawing_store::tests`, `cf` is `core::file::tests` (new module, in `draw-core`).

- **AC-1** — **List.** Every `.draw` file of the files folder, newest first, with name, date and size. Files that are not drawings are skipped; a damaged one is listed as damaged.
  *Tests:* `dr::list_is_newest_first` — dates set with `File::set_modified`; equal dates go by name;
  `dr::list_skips_what_is_not_a_drawing` — a PNG, a save's `.tmp`, a hidden file, a folder called `x.draw` and `.trash`; `.DRAW` counts;
  `dr::list_marks_damaged_drawings` — bytes that are not text, another header, a newer version: `pages` is `Err`; an empty file is not damaged;
  `dr::list_of_a_missing_folder_is_empty`
- **AC-2** — **Names.** The name is the file name. New drawings are called `Drawing 22 Dec`, then `(2)`. Characters that a file cannot have are replaced, and the length is limited.
  *Tests:* `dr::names_are_safe_and_unique`; `dr::safe_name_limits_characters_and_bytes`; `dr::default_name_has_the_day_and_month`; `dr::numbered_names_stay_within_the_limit`;
  `ds::new_drawing_is_named_by_the_day` — the first save writes `Drawing <day> <month>.draw`, a second new drawing `… (2).draw`
- **AC-3** — **Rename and duplicate.** Neither overwrites another drawing. Renaming the open drawing keeps saving to the new file.
  *Tests:* `dr::rename_never_overwrites` — `Taken`, and both files keep their bytes; `dr::rename_refuses_an_empty_name`; `dr::rename_to_the_same_name_changes_nothing`; `dr::rename_can_change_only_the_case`; `dr::duplicate_never_overwrites` — `A copy`, then `A copy (2)`; `dr::errors_say_what_happened`;
  `ds::renamed_open_drawing_keeps_saving_to_the_new_file` — the pointer names it too, and the old file does not come back; `ds::rename_open_that_fails_keeps_the_file`; `ds::rename_open_gives_a_blank_drawing_a_file`
- **AC-4** — **Delete.** Moves the file to a trash folder, from which it can be restored; the trash is emptied of files older than 30 days at start.
  *Tests:* `dr::delete_can_be_undone` — same path, bytes and date; `dr::restore_never_overwrites`; `dr::two_deleted_drawings_with_one_name_are_both_kept`; `dr::empty_trash_removes_only_old_files` — 30 days exactly stays, one second more goes; counted from the delete, not from the last edit; a file with no time in its name stays;
  `ds::start_empties_the_trash`
- **AC-5** — **Switch.** Opening another drawing saves the current one first; if that fails, the switch is refused with the reason.
  *Tests:* `ds::switch_saves_first`; `ds::switch_is_refused_when_the_save_fails` — `NotSaved`; editor and path unchanged; `ds::switch_to_a_damaged_or_missing_drawing_is_refused`; `ds::switch_to_a_new_drawing_starts_blank` — no file and the pointer unchanged until the first change, and no background; going back gives the drawing's own background, and a drawing saved without one has none; `ds::switch_to_an_empty_file_keeps_its_file`; `ds::switch_to_the_open_drawing_keeps_the_undo`; `ds::switch_keeps_an_open_text`; `ds::switch_from_a_blank_drawing_forgets_an_old_failure`
  (`switch_saves_first` moved from `drawings` to `drawing_store`, where the open file is.)
- **AC-6** — **Number of pages.** The list gives the number of pages without loading images.
  *Tests:* `cf::page_count_is_read_from_the_head` — a text cut right after the `count` line; `0` counts as one page; `cf::page_count_refuses_a_bad_head`;
  `dr::page_count_is_read_from_the_head` — a good head followed by more than `HEAD_BYTES` of damage still gives its count

### `crates/draw-core/src/core/file.rs`

```rust
impl DocFile {
    /// The number of pages that the start of a document file gives. `head`
    /// may end anywhere after the `count` line.
    /// # Errors: a SnapshotError, as `parse` gives for the same lines.
    pub fn page_count(head: &str) -> Result<usize, SnapshotError>;
}
```

- Reads the header and version (one private function shared with `parse`), `[pages]`, `current` and `count`, with the limits of `Editor::read_file`. The answer is `count.max(1)`. Nothing after `count` is looked at.

### `src/shell/drawings.rs` (new, no GPU; module line in `src/shell/mod.rs`)

```rust
pub const TRASH_DIR: &str = ".trash";
pub const TRASH_KEEP: Duration = Duration::from_secs(30 * 86_400);
pub const MAX_NAME_CHARS: usize = 80;
pub const MAX_NAME_BYTES: usize = 200;
pub const HEAD_BYTES: u64 = 4096;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrawingEntry {
    pub path: PathBuf,
    pub name: String,
    pub modified: SystemTime,
    pub bytes: u64,
    /// The number of pages, or why the file is damaged.
    pub pages: Result<usize, String>,
}

/// A deleted drawing: what `restore` needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trashed { pub from: PathBuf, pub trashed: PathBuf }

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DrawingError {
    EmptyName,
    /// Another drawing has this name.
    Taken(String),
    /// The open drawing could not be saved, and why.
    NotSaved(String),
    /// The drawing to open is missing or damaged; the message names it.
    NotOpened(String),
    /// A file operation failed; the message names the file.
    Io(String),
}
// Display and std::error::Error.

pub fn list(files_dir: &Path) -> Vec<DrawingEntry>;
pub fn name_of(path: &Path) -> String;
pub fn safe_name(typed: &str) -> Option<String>;
pub fn default_name(unix_secs: u64) -> String;
pub fn free_path(dir: &Path, name: &str) -> PathBuf;
pub fn rename(path: &Path, typed: &str) -> Result<PathBuf, DrawingError>;
pub fn duplicate(path: &Path) -> Result<PathBuf, DrawingError>;
pub fn delete(path: &Path, unix_secs: u64) -> Result<Trashed, DrawingError>;
pub fn restore(trashed: &Trashed) -> Result<PathBuf, DrawingError>;
pub fn empty_trash(files_dir: &Path, unix_secs: u64) -> usize;
```

| Function | Rules |
|----------|-------|
| `list` | Regular files, extension `draw` in any case, name not starting with `.`. Reads `HEAD_BYTES` at most, as lossy UTF-8; only whitespace is `Ok(1)`. A file that cannot be read is `Err`; one that vanished is left out. |
| `name_of` | The file stem, lossy. |
| `safe_name` | `/ \ : * ? " < > \|` and control characters become `-`; spaces and dots go from both ends; cut at a character to `MAX_NAME_CHARS` and `MAX_NAME_BYTES`; spaces and dots go from the end again. Accents stay. `None` when nothing is left. |
| `default_name` | `Drawing 3 Jan`: UTC, no leading zero, English month of three letters. Uses `diag::file::utc_stamp`. |
| `free_path` | `<name>.draw`, then `<name> (2).draw`, `(3)`… `name` is cut so the whole stays in the limits. Never `Path::with_extension`: a name may have dots (`v1.2`). |
| `rename` | `safe_name` or `EmptyName`; the same name is `Ok(path)`; a target that exists is `Taken(name)`. When only the case changes, *exists* means an entry of the folder with exactly that name (folders of Android ignore case). |
| `duplicate` | `free_path` of `<name> copy`; copied to a temporary name that does not end in `.draw`, then renamed. |
| `delete` | Renames into `TRASH_DIR` of the file's folder, created when missing, as `<unix_secs> <name>.draw`, numbered when taken. |
| `restore` | Back to `from`; when that is taken, to `free_path` of its name. Answers where. |
| `empty_trash` | Removes files whose time is more than `TRASH_KEEP` before `unix_secs`; answers how many. No trash, or a time in the future: nothing. |

`Display`: `Type a name`; `There is already a drawing called <name>`; `The open drawing could not be saved: <why>`; the message itself for `NotOpened` and `Io` (`<path>: <error>`).

### `src/shell/drawing_store.rs`

```rust
impl DrawingStore {
    /// Renames the open drawing and keeps saving to the new file.
    pub fn rename_open(&mut self, editor: &Editor, typed: &str) -> Result<(), DrawingError>;
    /// Saves the open drawing, then opens `to`, or a new blank drawing.
    pub fn switch(&mut self, editor: &mut Editor, to: Option<&Path>) -> Result<(), DrawingError>;
}
```

- `new_path` answers `free_path(files_dir, &default_name(now))`.
- `DrawingStore::new` calls `empty_trash` when there is a files folder: it runs once, at start, only with the tablet interface.
- The pointer is written by one function, shared by `write_drawing`, `rename_open` and `switch`. A pointer that fails is only logged, as today.
- `rename_open`: `wait()`, then `drawings::rename` of the file, the new path and the pointer. A change that waits stays waiting. Without a file: the name must be safe and free in the files folder, and the drawing is written there now, blank or not; if that fails, `NotSaved` and the store has no file again. The files folder is created first, since it may not exist; with no files folder at all it is `NotSaved(NO_FILES_DIR)`.
- `switch`, in this order:
  1. An open text edit is kept by sending the editor the `Key::Escape` event, as Back does (`back.rs`).
  2. `flush`. If the drawing does not `stays_unwritten` and `failure()` is some: `NotSaved(failure)`.
  3. `to` is the open file: `Ok`, and nothing else happens.
  4. `file::open(to)`: `Missing` and `Refused` give `NotOpened`, with the editor and the store as they were. `Loaded` is applied; `Empty` and `None` apply `Editor::new().file()`.
  5. The background comes from the file, as the rest of the page does (T228): `apply_file` replaces every page, so the old one does not stay. `switch` never calls `set_background`, which would strip the drawing's own background and add an undo entry.
  6. The store is as `new` would make it for `to`, with `failure` cleared and `failed_writes` kept (the message watcher compares it). The pointer names `to`; for a new drawing it does not change until the first write.
- To delete the open drawing, the caller switches away first and then calls `drawings::delete`; otherwise the next save would write the file again. To duplicate it, the caller calls `flush` first. Both callers come with [[T247 Drawings screen]].

## Out of scope

- The screen: [[T247 Drawings screen]]. Folders, tags and sync.

## Files owned

- `src/shell/drawings.rs` (new)
- `src/shell/mod.rs` (module line)
- `src/shell/drawing_store.rs`
- `src/shell/file.rs`
- `crates/draw-core/src/core/file.rs` (reading the head)

## Subtasks (one commit each)

- [x] spec — `docs(T246): …`
- [x] tests — `test(T246): …`
- [x] models — `feat(T246): …`
- [x] behaviour — `feat(T246): …`
- [x] quality — `chore(T246): …`
- [x] docs — `docs(T246): …`

## Learning path

No tutorial: the task teaches no new Rust idea.

## Log

- 2026-12-23 — Spec written, with ADR-T246-1. `src/shell/file.rs` needs no change.
- 2026-12-23 — UNATTENDED CHOICE: the day in `Drawing 22 Dec` is in UTC, so late in the evening in Brazil it is already the next day. The local day needs the time zone from Android.
- 2026-12-23 — UNATTENDED CHOICE: the list reads only the start of each file. A file damaged further in is listed as good and refused, with the reason, when opened.
- 2026-12-23 — UNATTENDED CHOICE: the number of pages is the number of pages the file holds. Version 1 leaves out blank pages, so they do not count; version 2 (T249) will hold them.
- 2026-12-23 — UNATTENDED CHOICE: the 30 days count from the delete, not from the last edit.
- 2026-12-23 — UNATTENDED CHOICE: renaming to a name in use is refused; only new, duplicated and restored drawings get a number.
- 2026-12-23 — BLOCKED (batch): `ds::switch_to_a_new_drawing_starts_blank` cannot pass, and step 5 of `switch` in the spec rests on a wrong fact. A drawing's file does hold the backgrounds of its pages (T228): `a_text` has a `background` line, and the test asserts that line is in the file on disk. After `switch(Some(&a))` the test asks for both `ed.background().is_none()` and `text(&ed) == a_text`, which no editor can give. Following step 5 (`set_background(None)` after loading) would also strip A's own background, add an undo entry and lose the image at the next save. Recommended fix: delete step 5 and the words "a file holds no background" (`apply_file` already replaces every page, background included, and `Editor::new().file()` has none); in the last part of the test, switch to a drawing saved without a background, or expect A's own background (`ed.background().is_some()`). The behaviour step is written and in `git stash` (`batch-T246-2026-12-23 …`): after `git stash pop`, remove the `set_background(None)` call and its comment in `switch`. With it, 840 tests of `draw` pass and only this one fails; the 1792 of `draw-core` pass. Clippy, fmt and docs were not run.
- 2026-12-23 — UNBLOCKED: step 5 of `switch` corrected, since a file does hold the backgrounds of its pages. The end of `ds::switch_to_a_new_drawing_starts_blank` now expects the drawing's own background back, and none from a drawing saved without one.
- 2026-12-23 — Behaviour, quality and docs done, every gate of `scripts/check.sh` green, status `review`. No tutorial. The stash `batch-T246-2026-12-23` is in the behaviour commit and may be dropped.
