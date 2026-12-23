---
id: T240
title: Storage and autosave on Android
status: todo
wave: 110
branch: task/T240-storage-and-autosave-on-android
depends_on: [T236]
adrs: []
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
- `docs/features/Touch interface.md` (*Limits*)

## Subtasks (one commit each)

- [ ] spec — `docs(T240): …`
- [ ] tests — `test(T240): …`
- [ ] models — `feat(T240): …`
- [ ] behaviour — `feat(T240): …`
- [ ] quality — `chore(T240): …`
- [ ] docs — `docs(T240): …`

## Learning path

Settled in the spec step.

## Log
