---
id: T293
title: Split the editor
status: todo
wave: 149
branch: task/T293-split-editor
depends_on: [T292]
adrs: []
feature: ""
tutorial: ""
tags: [task, process]
---

# T293 Split the editor

## Goal

`editor.rs` owns all state, routes input, applies commands, edits text, and talks to snapshots.

## Spec

- **AC-1** — `editor.rs` keeps the type and its entry points; input routing, commands, text editing and queries are modules of `core::editor`. *Test:* `tests/file_size.rs`, no file of the result over 800 lines.
- **AC-2** — The split follows responsibilities, described in `Architecture.md`, not line counts. State used by one part only moves into that part.
- **AC-3** — No behaviour changes: the existing tests, snapshots and e2e cases pass unchanged, and the redraw budgets of `tests/perf.rs` hold. Numbers before and after in the *Log*.
- **AC-4** — `tests/public_api.rs` and `scripts/study-check.sh` pass: the paths others use still work.

Move code in commits that only move, and change it in others. A commit that only moves says so.

## Out of scope

- Any change of behaviour the criteria do not name.

## Files owned

- `crates/draw-core/src/core/editor.rs`, `crates/draw-core/src/core/editor/`
- `docs/architecture/Architecture.md`

## Subtasks (one commit each)

- [ ] spec — `docs(T293): …`
- [ ] tests — `test(T293): …`
- [ ] models — `feat(T293): …`
- [ ] behaviour — `feat(T293): …`
- [ ] quality — `chore(T293): …`
- [ ] docs — `docs(T293): …`

## Log
