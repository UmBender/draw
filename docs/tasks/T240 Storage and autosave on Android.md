---
id: T240
title: Storage and autosave on Android
status: review
wave: 110
branch: task/T240-storage-and-autosave-on-android
depends_on: [T236]
adrs: [ADR-T240-1]
feature: ""
tutorial: ""
tags: [task, android, ui]
---

# T240 Storage and autosave on Android

## Goal

On the tablet every drawing is saved without pressing anything and is there when draw opens again. Today `files_dir()` and `state_dir()` answer `None` on Android, so save, export and autosave write nothing.

Idea `D1` of [[Tablet flows proposal]]; the decisions of the owner are there.
The screens to follow are in `docs/proposals/tablet-flows-prototype.html`
([[T238 Tablet flow prototype]]).

## Known facts (2026-12-22)

- `AndroidPaths::from_activity_dirs` exists and is tested; `AndroidPlatform::paths()` returns it. Nothing calls it from the shell.
- `file::write_atomic`, `file::open` and `file::save_target` already do the careful parts. `Platform::take_flush_autosave` says the app is pausing.
- Rules that hold: no new crate ([[ADR-0014 Minimal dependencies and no unsafe]]), `unsafe` only in `draw-sys`, the redraw budgets ([[ADR-T24-5 Redraw budgets]]), and Linux and Windows keep behaving as they do.

## Spec

The spec step may rename or add tests; it may not drop a criterion.

- **AC-1** — **Folders.** On Android `files_dir()` is `<root>/documents` and `state_dir()` is `<root>/autosave`, from `AndroidPaths`, set once by `run_android` before `run`. Linux and Windows answers do not change.
  *Test:* `shell::paths::tests::android_dirs_come_from_the_activity_paths`
- **AC-2** — **Always in a file.** With the tablet interface the open drawing always has a file; a new one gets it on its first change, without a Save press. An empty drawing leaves no file.
  *Test:* `shell::drawing_store::tests::first_change_gives_the_drawing_a_file`
- **AC-3** — **Saved when it settles.** The file is written, atomically and on a thread, two seconds after the last change and never during a gesture. No change, no write.
  *Test:* `shell::drawing_store::tests::save_is_due_after_the_change_settles`
- **AC-4** — **Saved on pause.** When the app is paused the pending change is on disk before the pause returns.
  *Test:* `shell::drawing_store::tests::pause_writes_the_pending_change`
- **AC-5** — **Last drawing opens.** At start the last open drawing loads, with its page and view (decision 1). When it is missing or damaged, an empty drawing opens and the damaged file is left untouched.
  *Test:* `shell::drawing_store::tests::start_opens_the_last_drawing`
- **AC-6** — **Failures are kept.** A failed write is logged, retried at the next change, and available to the interface as a value ([[T241 Result messages]] shows it).
  *Test:* `shell::drawing_store::tests::failed_write_is_retried_and_reported`

### More tests per criterion

`ds` is `shell::drawing_store::tests`.

| AC | Test | What it pins |
|----|------|--------------|
| 1 | `shell::paths::tests::linux_dirs_read_the_environment` (exists) | Linux does not change |
| 2 | `ds::blank_drawing_leaves_no_file` | no file and no pointer after `tick`, `save_now` and `flush` of a blank drawing |
| 2 | `ds::emptied_drawing_keeps_its_file` | a drawing that has a file and is then erased is written empty, not deleted |
| 3 | `ds::tick_asks_to_wake_when_the_save_is_due` | `None` when nothing waits; else the time left |
| 3 | `ds::open_gesture_holds_the_save` | nothing is written, and no wake, during a gesture |
| 3 | `ds::save_runs_on_another_thread` | the writer is not the calling thread |
| 3 | `draw_sys::platform::tests::idle_timeout_covers_every_wake` | the timeout in ms |
| 4 | `ds::pause_saves_a_view_change` | a pan alone is written on pause, not by `tick` |
| 4 | `draw_sys::android::tests::pause_ack_waits_for_the_next_turn` | `onPause` is let go one turn later |
| 5 | `ds::damaged_last_drawing_is_left_untouched` | blank canvas, new file name, old bytes kept |
| 5 | `ds::missing_last_drawing_opens_blank` | no pointer, or a pointer to a file that is gone |
| 5 | `ds::other_startup_inputs_win_over_the_last_drawing` | see `starts_from_last` |
| 6 | `ds::failed_write_is_retried_on_pause` | `flush` retries without a new change |
| 2 | `ds::mark_unsaved_makes_the_whole_drawing_wait` | a recovered drawing gets a file |
| 3 | `ds::open_text_edit_holds_the_save` | as for a gesture |
| 3 | `ds::save_now_does_not_wait_for_the_change_to_settle` | `Ctrl+S` |
| 4 | `draw_sys::android::tests::on_pause_blocks_until_the_pause_is_acknowledged` | the Android-only wiring, read from the source |
| 5 | `ds::empty_last_drawing_keeps_its_file` | a file with no bytes is a blank drawing |
| 6 | `ds::no_files_folder_is_a_failure` | the failure is `NO_FILES_DIR` |
| 6 | `ds::failed_pointer_is_not_a_failed_save` | the pointer is only logged |
| all | `ds::app_runs_the_store` | `app.rs` calls the store |

### Design

Everything here is settled; [[ADR-T240-1 The open drawing is always in a file]]
has the reasons.

`src/shell/drawing_store.rs`:

```rust
pub const SETTLE: Duration = Duration::from_secs(2);
pub const WRITING_WAKE: Duration = Duration::from_millis(100);
pub const LAST_FILE: &str = "last-drawing";

pub struct DrawingStore { /* private */ }

impl DrawingStore {
    pub fn new(files_dir: Option<PathBuf>, state_dir: Option<PathBuf>,
               path: Option<PathBuf>, editor: &Editor) -> Self;
    pub fn tick(&mut self, editor: &Editor, now: Instant) -> Option<Duration>;
    pub fn save_now(&mut self, editor: &Editor);
    pub fn flush(&mut self, editor: &Editor);
    pub fn wait(&mut self);
    pub fn mark_unsaved(&mut self);
    pub fn path(&self) -> Option<&Path>;
    pub fn failure(&self) -> Option<&str>;
    pub fn writer_thread(&self) -> Option<ThreadId>;
}

pub fn open_last(editor: &mut Editor, state_dir: Option<&Path>,
                 report: &mut impl FnMut(Level, &str)) -> Option<PathBuf>;
pub fn starts_from_last(launch: &Launch, snapshot: Option<&Path>,
                        file: Option<&Path>, background: Option<&Path>) -> bool;
```

- `new`: `editor` is what `path` holds, so nothing waits. `mark_unsaved` makes
  the whole document wait (after `--recover`, `--snapshot`, `--background`).
- `tick` runs every loop turn. It first collects a finished writer. A new
  `document_revision` restarts the 2 s from `now`. It returns, in this order:
  `WRITING_WAKE` while a writer runs; `None` when nothing waits, the drawing is
  blank without a file, or a gesture or text edit is open; the time left when
  that is not zero; else it starts the writer and returns `WRITING_WAKE`.
- *Blank*: no page has shapes (`Editor::page_has_shapes`) and there is no
  `Editor::background`. A blank drawing without a file is never written.
- The page and view are part of what is saved. A view change alone does not
  start a save in `tick`; `flush` writes it if the drawing has a file. A page
  change raises `document_revision`, so it is saved like any other change.
- `path()` is the path given to `new`, or the file once its first write worked:
  after a failed first write it is still `None`.
- `save_now` starts the writer without the 2 s (`Ctrl+S`, `Effect::Save`);
  `wait` joins it; `flush` waits, then writes on the calling thread what is not
  on disk yet, even inside a gesture (the document without the gesture).
- The first write picks the first free `file::default_path` (attempts 0 to 99)
  and creates the files folder. Later writes reuse it. Writing uses
  `file::write_atomic`, then writes the path as text to
  `<state_dir>/last-drawing` with `file::write_atomic`, creating the folder.
  A failed pointer write is only logged.
- A failed write goes to `diag::log` with `file::save_log_line` and to
  `failure()`; a later success clears it. `tick` tries again only after the
  next document change plus 2 s; `flush` and `save_now` always try again.
  Without a files folder the failure is `paths::NO_FILES_DIR`.
- `open_last` reads the pointer and `file::open`s it. *Loaded*: applies it and
  returns the path. *Empty*: returns the path. *Missing* or no pointer: `None`, with no error line.
  *Refused*: reports the message as an error, returns `None`.
- `starts_from_last`: true only for `Launch::Normal` and no other input.

`src/shell/paths.rs`: `pub struct AndroidDirs { pub files: PathBuf, pub state: PathBuf }`,
`pub fn android_dirs(paths: &AndroidPaths) -> AndroidDirs` on every OS, and, only on
Android, a `OnceLock<AndroidDirs>` set by `pub fn set_android_dirs(dirs: AndroidDirs)`.
There `files_dir()` creates its folder and `state_dir()` does not, as on Linux.

`crates/draw-sys/src/platform.rs`: `fn wake_within(&mut self, _wait: Option<Duration>) {}`
in `Platform`, and `pub fn idle_timeout_ms(scheduled: bool, wait: Option<Duration>) -> i32`:
0 when scheduled, -1 without a limit, else milliseconds rounded up, at most `i32::MAX`.
Android, X11 and Wayland store the limit and use it for one `next_idle`, then drop it.
On Wayland the wait must also end when the limit is over; a held key keeps its shorter wait.

`crates/draw-sys/src/android/mod.rs`: `pub struct PauseAck` (`Default`), with
`park(&mut self, seq: u64)` (keeps the highest) and
`release(&mut self, flush_waits: bool) -> Option<u64>` (`None` while `flush_waits`, else
takes it). `on_pause` uses `push_sync`; `pump_native` calls `release(self.flush_autosave)`
and `ack_sync` on entry, before `looper_poll_once`, and `park`s the number when it takes
the pause. The flag matters: `next_idle` can take the pause, and the `poll` that follows
pumps again before the shell has called `take_flush_autosave`. The shell flushes right
after that call, so the next pump on entry knows the file is written.

`src/shell/app.rs`: `run` makes the store only when `tablet_ui_enabled`. It calls
`open_last` if `starts_from_last`; after `tick_turn_overlays` it calls `tick` and hands
the answer to `wake_within`. `take_flush_autosave` and both closing states of
`should_exit` also `flush` the store. `Effect::Save` goes to `save_now` when there is a
store, else to `save_file` as today. `run_android` sets the folders before `run`.

## Out of scope

- Showing messages: [[T241 Result messages]]. Several drawings: [[T246 Drawings on disk]].
- The desktop keeps `Ctrl+S` and its autosave as they are.

## Files owned

- `src/shell/paths.rs`
- `src/shell/drawing_store.rs` (new)
- `src/shell/mod.rs` (module line)
- `src/shell/app.rs` (wiring)
- `src/shell/autosave.rs`, `src/shell/file.rs` (reuse)
- `crates/draw-sys/src/android/` (`mod.rs`, `storage.rs`)
- `crates/draw-sys/src/platform.rs`, `crates/draw-sys/src/x11/platform.rs`,
  `crates/draw-sys/src/wayland/platform.rs` (`wake_within`)
- `docs/features/Touch interface.md` (*Limits*)

## Subtasks (one commit each)

- [x] spec — `docs(T240): …`
- [x] tests — `test(T240): …`
- [x] models — `feat(T240): …`
- [x] behaviour — `feat(T240): …`
- [x] quality — `chore(T240): …`
- [x] docs — `docs(T240): …`

## Learning path

Settled in the spec step.

## Log

- 2026-12-22 — Spec written; choices in [[ADR-T240-1 The open drawing is always in a file]].
- 2026-12-22 — UNATTENDED CHOICE: *Files owned* gains three platform files. The loop
  sleeps without a timeout, so AC-3 needs `Platform::wake_within`.
- 2026-12-22 — UNATTENDED CHOICE: a drawing that has a file and is erased keeps the file,
  written empty. Only a drawing that never had content leaves no file.
- 2026-12-22 — UNATTENDED CHOICE: a pan or zoom alone is written on pause and on exit,
  not after 2 s, so looking around does not rewrite the file.
- 2026-12-22 — UNATTENDED CHOICE: a file, `--background`, `--snapshot` or `--recover` on
  the command line wins over the last drawing.
- 2026-12-22 — UNATTENDED CHOICE: `--tablet-ui` on Windows has no timed wake; it saves at
  the next input after the 2 s and on exit.
- 2026-12-22 — Tests written; red because the types do not exist, so no compiler has
  checked them yet. Spec corrected with them: `PauseAck::release` waits for the flush, a
  page change counts as a change, `open_last` has no `files_dir` (nothing used it), and
  `path()` stays `None` after a failed first write.
- 2026-12-22 — Models added with `todo!()` bodies; all test targets compile. Left:
  behaviour (bodies, `wake_within` on the three platforms, `on_pause` and
  `pump_native`, `app.rs` wiring), quality, docs.
- 2026-12-22 — Behaviour done; `scripts/check.sh` green and
  `cargo check --target aarch64-linux-android --lib` builds. `onPause` itself runs
  only on the tablet, so it needs a check by hand: draw, leave the app at once, kill
  it and reopen. Android-target clippy reports lints, `too_many_lines` on
  `pump_native` among them; `check.sh` does not run it. Left: quality, docs
  (*Limits* of `Touch interface`).
- 2026-12-22 — Quality: `scripts/check.sh` and `scripts/android.sh check` green; no
  code change. The Android-target clippy lints left are all in `draw-sys`: three in
  `ffi.rs`, which this task did not edit, and `too_many_lines` on `pump_native`
  (132 of 100, of which this task added few), not split here. Left: docs.
- 2026-12-22 — Docs: *Limits* of [[Touch interface]]; no tutorial. Status `review`.
  Manual check on the tablet: draw, swipe the app away at once, open it again; the
  drawing is there.
