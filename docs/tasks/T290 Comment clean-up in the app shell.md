---
id: T290
title: Comment clean-up in the app shell
status: todo
wave: 149
branch: task/T290-comments-shell
depends_on: [T289]
adrs: [ADR-T288-1]
feature: ""
tutorial: ""
tags: [task, process]
---

# T290 Comment clean-up in the app shell

## Goal

Read the comments of the app shell and keep only those that [[ADR-T288-1 Comments say what the code cannot]]
allows. This needs judgement, file by file: the script cannot tell a reason from a restatement.

## Spec

- **AC-1** — No id of a task, an ADR or a criterion is left in comments. When the sentence around it gives a reason, the reason stays. *Test:* `scripts/comments.py`, count 0 for these paths.
- **AC-2** — Comments that repeat the name, the type or the next line are gone. The *Log* gives the comment lines before and after, and ten examples of comments kept with why.
- **AC-3** — A field or function whose meaning was only in the deleted comment gets noted in the *Log* as a naming problem; it is not renamed here.
- **AC-4** — Nothing but comments changed. *Test:* `scripts/same_tokens.py` against the base, and `check.sh`.

Work and commit one file, or one folder of small files, at a time. Do not rewrite a comment that is fine.

## Out of scope

- Any change of behaviour the criteria do not name.

## Files owned

- `src/`, `tests/`, comments only
- `quality/comments.toml`

## Subtasks (one commit each)

- [ ] spec — `docs(T290): …`
- [ ] tests — `test(T290): …`
- [ ] models — `feat(T290): …`
- [ ] behaviour — `feat(T290): …`
- [ ] quality — `chore(T290): …`
- [ ] docs — `docs(T290): …`

## Log
