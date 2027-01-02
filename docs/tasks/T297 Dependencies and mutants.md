---
id: T297
title: Dependencies and mutants
status: todo
wave: 149
branch: task/T297-deps-and-mutants
depends_on: [T296]
adrs: []
feature: ""
tutorial: ""
tags: [task, process]
---

# T297 Dependencies and mutants

## Goal

Coverage says a line ran, not that a test would notice a mistake in it. And nothing checks the
few dependencies for advisories or licences.

## Spec

- **AC-1** — `deny.toml` covers advisories, licences, duplicate versions and sources. `cargo deny` offline parts are in the `task` stage, skipped with a message when it is not installed; advisories are in `nightly`. *Test:* `tests/deps.rs`, `tests/gates.rs`.
- **AC-2** — `scripts/mutants.sh <ref>` runs `cargo mutants --in-diff` for the changes since `<ref>`, on `draw-core` and `draw-types`, with a time limit, outside the working tree. *Test:* `tests/gates.rs` with a stand-in.
- **AC-3** — It runs in `nightly` as a report. Run it now on `file.rs`, `history.rs` and `snap.rs`; for each survivor, add a test that kills it or write in the *Log* why it is equivalent.
- **AC-4** — The *Log* compares the survivors with the coverage of the same files.

## Out of scope

- Any change of behaviour the criteria do not name.

## Files owned

- `deny.toml`, `scripts/mutants.sh`, `quality/gates.toml`, `.github/workflows/`
- `tests/`, and the test modules of the three files

## Subtasks (one commit each)

- [ ] spec — `docs(T297): …`
- [ ] tests — `test(T297): …`
- [ ] models — `feat(T297): …`
- [ ] behaviour — `feat(T297): …`
- [ ] quality — `chore(T297): …`
- [ ] docs — `docs(T297): …`

## Log
