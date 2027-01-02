---
id: T292
title: Tests out of the source files
status: todo
wave: 149
branch: task/T292-tests-out
depends_on: [T291]
adrs: []
feature: ""
tutorial: ""
tags: [task, process]
---

# T292 Tests out of the source files

## Goal

85,985 of the 187,453 lines under `src` and `crates` are inline tests; `editor.rs` has 11,396.
Every search and read of the code pays for them. Move the large test modules next to the code.

## Spec

- **AC-1** — Each `mod tests` over 300 lines lives in its own file (`editor/tests.rs`, or a folder split by subject when it is over 1,500 lines), with the same test paths as far as the split allows. *Test:* `tests/file_size.rs`.
- **AC-2** — The list of tests (`cargo test -- --list`) has the same count, and the same names apart from the new subject module. The *Log* has both counts. Nothing was made `pub` for it.
- **AC-3** — `tests/file_size.rs` has a ratchet in `quality/sizes.toml`: no new file over 800 lines without tests, and today's larger files may only shrink. The message says how to split.
- **AC-4** — The time and the peak memory of `cargo test -p draw-core` and of the app are not worse. Numbers in the *Log*.

## Out of scope

- Any change of behaviour the criteria do not name.

## Files owned

- `src/`, `crates/`, test modules only
- `tests/file_size.rs`, `quality/sizes.toml`

## Subtasks (one commit each)

- [ ] spec — `docs(T292): …`
- [ ] tests — `test(T292): …`
- [ ] models — `feat(T292): …`
- [ ] behaviour — `feat(T292): …`
- [ ] quality — `chore(T292): …`
- [ ] docs — `docs(T292): …`

## Log
