---
id: T287
title: Compatibility contract
status: todo
wave: 149
branch: task/T287-compat-contract
depends_on: [T286]
adrs: []
feature: ""
tutorial: ""
tags: [task, process]
---

# T287 Compatibility contract

## Goal

Before the large files are split, pin what others depend on: the files users saved and the
API that `study` compiles against. Today nothing in draw notices when it breaks `study`, which
is pinned 107 commits behind.

## Spec

- **AC-1** — `tests/public_api.rs` uses every item that `study` uses today, through the paths it uses, with the `library` feature. Removing or moving one fails to compile. *Test:* itself.
- **AC-2** — `scripts/study-check.sh` copies `study` to a temporary folder, points its `draw` dependency at this tree and runs `cargo check`, offline. Without `~/repos/study` it says so and passes. It is in the `integration` stage. *Test:* a stand-in project in `tests/gates.rs`.
- **AC-3** — If `study` does not compile against `main` today, the *Log* lists each break and its fix, and a new note is written for the `study` side. Do not edit `~/repos/study`.
- **AC-4** — Each file version has a fixture with every shape kind that version could hold, and it loads, is drawn, and saved again without loss. A test fails if `file::VERSION` rises without a new fixture. *Test:* `tests/files.rs`.
- **AC-5** — The same for settings and autosave snapshots: the oldest supported version has a fixture that loads. *Test:* `tests/snapshots.rs`.
- **AC-6** — `docs/architecture/Compatibility.md` lists each promise (files, snapshots, settings, command line, library API, platforms) with the test that holds it, and names the promises with no test.

## Out of scope

- Any change of behaviour the criteria do not name.

## Files owned

- `tests/public_api.rs`, `tests/files.rs`, `tests/files/`, `tests/snapshots.rs`, `tests/snapshots/`, `scripts/study-check.sh`, `quality/gates.toml`
- `docs/architecture/Compatibility.md`

## Subtasks (one commit each)

- [ ] spec — `docs(T287): …`
- [ ] tests — `test(T287): …`
- [ ] models — `feat(T287): …`
- [ ] behaviour — `feat(T287): …`
- [ ] quality — `chore(T287): …`
- [ ] docs — `docs(T287): …`

## Log
