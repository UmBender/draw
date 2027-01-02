---
id: T291
title: Comment clean-up in draw-sys and draw-gfx
status: todo
wave: 149
branch: task/T291-comments-sys
depends_on: [T290]
adrs: [ADR-T288-1]
feature: ""
tutorial: ""
tags: [task, process]
---

# T291 Comment clean-up in draw-sys and draw-gfx

## Goal

Read the comments of draw-sys and draw-gfx and keep only those that [[ADR-T288-1 Comments say what the code cannot]]
allows. This needs judgement, file by file: the script cannot tell a reason from a restatement.

## Spec

- **AC-1** — No id of a task, an ADR or a criterion is left in comments. When the sentence around it gives a reason, the reason stays. *Test:* `scripts/comments.py`, count 0 for these paths.
- **AC-2** — Comments that repeat the name, the type or the next line are gone. The *Log* gives the comment lines before and after, and ten examples of comments kept with why.
- **AC-3** — Every `// SAFETY:` comment and `# Safety` section stays whole, and so do references to protocol, Win32, X11, Wayland and Android documentation. *Test:* the count of both is the same before and after.
- **AC-4** — Nothing but comments changed. *Test:* `scripts/same_tokens.py` against the base, and `check.sh`.

Work and commit one file, or one folder of small files, at a time. Do not rewrite a comment that is fine.

## Out of scope

- Any change of behaviour the criteria do not name.

## Files owned

- `crates/draw-sys/`, `crates/draw-gfx/`, comments only
- `quality/comments.toml`

## Subtasks (one commit each)

- [ ] spec — `docs(T291): …`
- [ ] tests — `test(T291): …`
- [ ] models — `feat(T291): …`
- [ ] behaviour — `feat(T291): …`
- [ ] quality — `chore(T291): …`
- [ ] docs — `docs(T291): …`

## Log
