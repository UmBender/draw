---
id: T286
title: Living documents that match the code
status: todo
wave: 149
branch: task/T286-living-docs
depends_on: [T285]
adrs: []
feature: ""
tutorial: ""
tags: [task, process]
---

# T286 Living documents that match the code

## Goal

`CLAUDE.md`, which every session reads first, still describes macroquad and `src/core/`.
`Architecture.md` describes the vendored miniquad. 77 of the 284 file paths in living documents
do not exist, in 44 of 105 documents. Fix them and make the next one fail a test.

## Spec

- **AC-1** — `CLAUDE.md` is a map of at most 80 lines: the five crates and what each may depend on, where to look, the commands, and the rules. Every statement in it is true of the code. *Test:* `tests/docs.rs` checks the crate list and each path.
- **AC-2** — `docs/architecture/Architecture.md` describes today: five crates, the `draw-sys` platforms, the two GPU backends, the machine, and the frame. Each claim was checked against the code, not copied from the old note. History goes to the ADRs, not to the note.
- **AC-3** — `scripts/docs_check.py` fails on a path or a wikilink that does not exist in living documents (`CLAUDE.md`, `README.md`, `docs/{architecture,process,features,tutorials}`, `site/src`, `.claude/skills`, except vendored `rust-skills`), and ignores notes that are history (`tasks`, `decisions`, `proposals`). It is a gate of the `task` stage. *Test:* `tests/docs.rs` with a broken sample.
- **AC-4** — An architecture or feature note declares `covers:` (paths) and `reviewed:` (commit). The gate reports a note whose paths changed in 40 commits or more since then, and fails at 120. *Test:* `tests/docs.rs` with a throwaway repository.
- **AC-5** — The 77 broken paths and the broken wikilinks are fixed. A tutorial about the macroquad period says so in its first line instead of being rewritten.
- **AC-6** — A tutorial is no longer part of every task: `Workflow.md` asks for one only when the task note names it.

## Out of scope

- Any change of behaviour the criteria do not name.

## Files owned

- `CLAUDE.md`, `README.md`, `docs/{architecture,process,features,tutorials}/`, `scripts/docs_check.py`, `tests/docs.rs`, `quality/gates.toml`

## Subtasks (one commit each)

- [ ] spec — `docs(T286): …`
- [ ] tests — `test(T286): …`
- [ ] models — `feat(T286): …`
- [ ] behaviour — `feat(T286): …`
- [ ] quality — `chore(T286): …`
- [ ] docs — `docs(T286): …`

## Log
