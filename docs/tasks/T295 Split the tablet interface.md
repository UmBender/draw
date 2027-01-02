---
id: T295
title: Split the tablet interface
status: todo
wave: 149
branch: task/T295-split-tablet
depends_on: [T294]
adrs: []
feature: ""
tutorial: ""
tags: [task, process]
---

# T295 Split the tablet interface

## Goal

`tablet_ui.rs` has 3,592 lines without tests and the longest function of the app, `route`.

## Spec

- **AC-1** — Layout, drawing, hit testing and routing are modules, and `route` is split by surface, no function over 80 lines. *Test:* `tests/file_size.rs`, no file of the result over 800 lines.
- **AC-2** — The split follows responsibilities, described in `Architecture.md`, not line counts. State used by one part only moves into that part.
- **AC-3** — No behaviour changes: the existing tests, snapshots and e2e cases pass unchanged, and the redraw budgets of `tests/perf.rs` hold. Numbers before and after in the *Log*.
- **AC-4** — `tests/public_api.rs` and `scripts/study-check.sh` pass: the paths others use still work.

Move code in commits that only move, and change it in others. A commit that only moves says so.

## Out of scope

- Any change of behaviour the criteria do not name.

## Files owned

- `src/shell/tablet_ui.rs`, `src/shell/tablet_ui/`
- `docs/architecture/Architecture.md`

## Subtasks (one commit each)

- [ ] spec — `docs(T295): …`
- [ ] tests — `test(T295): …`
- [ ] models — `feat(T295): …`
- [ ] behaviour — `feat(T295): …`
- [ ] quality — `chore(T295): …`
- [ ] docs — `docs(T295): …`

## Log
