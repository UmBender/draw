---
id: T289
title: Comment clean-up in draw-core and draw-types
status: todo
wave: 149
branch: task/T289-comments-core
depends_on: [T288]
adrs: [ADR-T288-1]
feature: ""
tutorial: ""
tags: [task, process]
---

# T289 Comment clean-up in draw-core and draw-types

## Goal

Read the comments of draw-core and draw-types and keep only those that [[ADR-T288-1 Comments say what the code cannot]]
allows. This needs judgement, file by file: the script cannot tell a reason from a restatement.

## Spec

- **AC-1** — No id of a task, an ADR or a criterion is left in comments. When the sentence around it gives a reason, the reason stays. *Test:* `scripts/comments.py`, count 0 for these paths.
- **AC-2** — Comments that repeat the name, the type or the next line are gone. The *Log* gives the comment lines before and after, and ten examples of comments kept with why.
- **AC-3** — Public items that `study` can reach keep a doc comment that says something the signature does not: units, ranges, errors, panics.
- **AC-4** — Nothing but comments changed. *Test:* `scripts/same_tokens.py` against the base, and `check.sh`.

Work and commit one file, or one folder of small files, at a time. Do not rewrite a comment that is fine.

## Out of scope

- Any change of behaviour the criteria do not name.

## Files owned

- `crates/draw-core/`, `crates/draw-types/`, comments only
- `quality/comments.toml`

## Subtasks (one commit each)

- [ ] spec — `docs(T289): …`
- [ ] tests — `test(T289): …`
- [ ] models — `feat(T289): …`
- [ ] behaviour — `feat(T289): …`
- [ ] quality — `chore(T289): …`
- [ ] docs — `docs(T289): …`

## Log
