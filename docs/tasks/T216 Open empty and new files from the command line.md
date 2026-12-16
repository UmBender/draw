---
id: T216
title: Open empty and new files from the command line
status: done
wave: 93
branch: task/T216-open-empty-and-new-files
depends_on: []
adrs: ["[[ADR-T216-1 An empty file opens as a new drawing]]"]
feature: ""
tutorial: ""
tags: [task, cli, shell]
---

# T216 Open empty and new files from the command line

## Goal

`draw -d x.draw` works like `vim x.draw`: an existing drawing opens, an empty or missing file starts a blank canvas, and `Ctrl+S` always writes to `x.draw`. Nothing is created before the first save. A file that cannot be used is reported in the terminal before it is released.

## Known facts (2026-12-16)

Read from the code, not yet run:

- A drawing opens and `Ctrl+S` writes over it; a missing file opens blank and the first `Ctrl+S` creates it (`src/shell/file.rs`, `open` and `save_target`).
- An empty file is `Opened::Refused`, because `DocFile::parse` finds no header. `Ctrl+S` then writes a new `draw-<date>-<time>.draw` in the files folder.
- The detached copy has null stdio, so a refusal only reaches the log.
- A missing parent folder is noticed only when the save fails.
- Every argument with a single dash is refused today, so `-d` is free.

## Spec

Design:

- `Opened` gets a variant `Empty`: the file is valid UTF-8 and has only whitespace, or has no bytes. `save_target` returns the argument for it. `DocFile::parse` does not change: the rule belongs to opening, not to the format.
- `src/shell/file.rs` gets `pub fn check(path: &Path) -> Result<(), String>`: an error when `open` gives `Refused`, or when the file is missing and its parent folder does not exist. It writes nothing. A bare file name has the current folder as its parent.
- `main` calls `check` on `options.file` right before `options::detach`. On an error it prints `draw: <message>` and exits `1`, without starting the copy.
- `-d` is a short form of `--detach`. `without_detach` removes both, so that the copy does not detach again.

Acceptance criteria:

- **AC-1** — An empty or whitespace-only file opens as a blank canvas, and is not changed by opening it. *Tests:* `src/shell/file.rs` `open_of_an_empty_or_blank_file_is_empty`.
- **AC-2** — `Ctrl+S` writes to the argument when it was a drawing, empty or missing; a damaged, newer or binary file is still refused and never overwritten. *Tests:* `save_target_is_the_argument_unless_it_was_refused` (extended with `Empty` and `Loaded`), `open_of_a_truncated_newer_or_binary_file_is_refused_and_untouched` (unchanged).
- **AC-3** — Opening a missing file creates nothing; the first save creates it. *Tests:* `src/shell/file.rs` `open_of_a_missing_file_creates_nothing`, `first_save_creates_the_missing_file`.
- **AC-4** — With `--detach`, a refused file or a missing parent folder prints the reason on stderr and exits `1`, and no window starts. *Tests:* `src/shell/file.rs` `check_accepts_good_empty_and_missing_files`, `check_refuses_a_damaged_file_and_a_missing_folder`; `tests/detach_cli.rs` `detach_with_a_damaged_file_exits_1`, `detach_with_a_missing_folder_exits_1`.
- **AC-5** — Without `--detach`, a missing parent folder is reported on stderr and in the log at startup; the window still opens. *Test:* `src/shell/app.rs` `open_file_argument_reports_a_missing_folder`.
- **AC-6** — `-d` does the same as `--detach`, and the detached copy gets neither. `-d=<value>` and other single-dash options are still refused. *Tests:* `tests/options.rs` `short_detach_flag_sets_option`, `short_detach_flag_refuses_value`, `without_detach_removes_the_short_flag`.
- **AC-7** — `--help` and the site list `-d, --detach`. *Test:* `src/main.rs` `help_lists_the_flags` (extended).

## Out of scope

- Short forms of other options, and grouped ones (`-dx`).
- Creating missing folders.
- Opening more than one file.
- Showing a refused file inside the window.

## Files owned

- `src/shell/file.rs`
- `src/shell/options.rs`
- `src/shell/app.rs` (`open_file_argument` and its test only)
- `src/main.rs`
- `tests/options.rs`
- `tests/detach_cli.rs`
- `site/src/configuration.md`
- `docs/decisions/ADR-T216-1 An empty file opens as a new drawing.md` (amends ADR-T108-1)
- this note

## Subtasks (one commit each)

- [x] spec — `docs(T216): specify opening empty and new files` (on `main`)
- [x] tests — `test(T216): pin empty files, the detach check and -d`
- [x] models — `feat(T216): add the empty case to Opened`
- [x] behaviour — `feat(T216): open empty files and check the file before detaching`
- [x] quality — `chore(T216): pass clippy and rustfmt`
- [x] docs — `docs(T216): document -d and empty files`

## Log

- 2026-12-16 — written from the owner's request: open and save in place, like vim, also for an empty or missing file, and a short `-d`.
- 2026-12-16 — tests step. UNATTENDED CHOICE: `open_file_argument` takes a third argument, `report: &mut impl FnMut(Level, &str)`, so that AC-5 can be tested without the global logger; `app.rs` passes a closure that prints errors on stderr and calls `diag::log`. Extra test `open_file_argument_reports_nothing_for_an_empty_file`. The `check` message for a missing folder names the file (`x.draw`). `tests/detach_cli.rs` removes `DISPLAY` and `WAYLAND_DISPLAY` so a wrongly started copy cannot open a window.
- 2026-12-16 — docs step. `site/src/configuration.md` documents `-d`, empty and missing files, and the detach check. Status set to `review`.
- 2026-12-16 — integrated into `main`.
