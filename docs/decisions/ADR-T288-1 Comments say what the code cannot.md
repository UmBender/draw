---
id: ADR-T288-1
title: Comments say what the code cannot
status: accepted
kind: decision
date: 2027-01-01
task: T288
builds_on: [ADR-0010]
amends: [ADR-0010]
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr]
---

# ADR-T288-1 Comments say what the code cannot

## Context

24,698 of 169,512 non-empty lines in `src` and `crates` are comments (14.6 %). The process
asked for them:

- `implement-task` asked for Arrange-Act-Assert, which became 6,081 marker comments;
- `missing_docs` applied to the whole workspace, so private plumbing of the app has a
  sentence per field;
- steps cite their task, so 2,243 comment lines name a task, an ADR or a criterion that
  `git blame` and the notes already give.

A comment that restates the code is re-read by every session and goes stale silently.

## Decision

A comment states a reason, an external constraint, a unit, an invariant or a trap.

- No `Arrange` / `Act` / `Assert` markers: a blank line separates the three parts.
- No task, ADR or criterion ids in code. Exceptions: names of regression tests, and
  `// SAFETY:` comments, which stay complete.
- No comment that repeats the name, the type or the next line.
- `missing_docs` stays on for `draw-core` and `draw-types`, which `study` uses, and for
  the unsafe surface of `draw-sys`. It is off for the application crate.
- A module header says what the module is for and what must stay true, in at most 12
  lines. Longer explanations belong in `docs/architecture`.

`scripts/comments.py` counts the violations per crate and only lets the number fall.

## Alternatives considered

- **A density limit:** it punishes the comments that are worth having.
- **Strip everything:** loses the reasons and the unsafe contracts.

## Consequences

The sweep touches most files. It changes only comments, which a token comparison proves.

## Rollback plan

Revert the sweep commits; they hold nothing else.
