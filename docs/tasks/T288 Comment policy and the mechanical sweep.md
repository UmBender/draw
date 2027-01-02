---
id: T288
title: Comment policy and the mechanical sweep
status: todo
wave: 149
branch: task/T288-comment-policy
depends_on: [T287]
adrs: [ADR-T288-1]
feature: ""
tutorial: ""
tags: [task, process]
---

# T288 Comment policy and the mechanical sweep

## Goal

Apply [[ADR-T288-1 Comments say what the code cannot]]: the gate, and the part of the clean-up
that a script can do safely.

## Spec

- **AC-1** — `scripts/same_tokens.py <ref>` compares each `.rs` file with its version at `<ref>` after removing comments and blank lines, with strings, raw strings, chars and nested block comments handled, and fails on any other difference. Doc comments count as comments. *Test:* `tests/comments.rs`, with traps such as `"// not a comment"`.
- **AC-2** — `scripts/comments.py` counts per crate: bare Arrange/Act/Assert markers, ids of tasks, ADRs and criteria, and module headers over 12 lines. `quality/comments.toml` holds the numbers and only lets them fall. Each message names the file, the line and what to do. *Test:* `tests/comments.rs`.
- **AC-3** — The 4,605 bare `// Arrange`, `// Act` and `// Assert` lines are gone from `src`, `crates` and `tests`, with a blank line kept between the parts. Markers with text keep the text when it says something. *Test:* the count is 0.
- **AC-4** — `missing_docs` follows the ADR, set in the root of each crate.
- **AC-5** — `same_tokens.py` passes for the whole sweep, apart from the lint attributes, and `check.sh` is green.

## Out of scope

- Any change of behaviour the criteria do not name.

## Files owned

- `scripts/same_tokens.py`, `scripts/comments.py`, `quality/`, `tests/comments.rs`
- every `.rs` file, comments only
- `Cargo.toml` and crate roots, lint levels only

## Subtasks (one commit each)

- [ ] spec — `docs(T288): …`
- [ ] tests — `test(T288): …`
- [ ] models — `feat(T288): …`
- [ ] behaviour — `feat(T288): …`
- [ ] quality — `chore(T288): …`
- [ ] docs — `docs(T288): …`

## Log
