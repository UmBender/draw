---
id: T294
title: Split the app loop
status: todo
wave: 149
branch: task/T294-split-app
depends_on: [T293]
adrs: []
feature: ""
tutorial: ""
tags: [task, process]
---

# T294 Split the app loop

## Goal

`app.rs` has 5,009 lines without tests: the loop, input state, redraw planning, pages, saving, clipboard, touch and Android.

## Spec

- **AC-1** — `app.rs` keeps the loop and its order; input state, redraw planning, documents and saving, clipboard, and platform glue are modules of `shell::app`. *Test:* `tests/file_size.rs`, no file of the result over 800 lines.
- **AC-2** — The split follows responsibilities, described in `Architecture.md`, not line counts. State used by one part only moves into that part.
- **AC-3** — No behaviour changes: the existing tests, snapshots and e2e cases pass unchanged, and the redraw budgets of `tests/perf.rs` hold. Numbers before and after in the *Log*.
- **AC-4** — `tests/public_api.rs` and `scripts/study-check.sh` pass: the paths others use still work.

Move code in commits that only move, and change it in others. A commit that only moves says so.

## Out of scope

- Any change of behaviour the criteria do not name.

## Files owned

- `src/shell/app.rs`, `src/shell/app/`
- `docs/architecture/Architecture.md`

## Subtasks (one commit each)

- [ ] spec — `docs(T294): …`
- [ ] tests — `test(T294): …`
- [ ] models — `feat(T294): …`
- [ ] behaviour — `feat(T294): …`
- [ ] quality — `chore(T294): …`
- [ ] docs — `docs(T294): …`

## Log
