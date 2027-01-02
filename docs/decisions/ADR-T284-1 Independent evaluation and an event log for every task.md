---
id: ADR-T284-1
title: Independent evaluation and an event log for every task
status: accepted
kind: decision
date: 2027-01-01
task: T284
builds_on: [ADR-T77-1]
amends: []
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr]
---

# ADR-T284-1 Independent evaluation and an event log for every task

## Context

The session that writes the code also writes its tests, its *Log* and the word `review`.
The runner only checked that `check.sh` was green, and it was the oldest runner of the
owner's projects: no sandbox, no audit of test changes. `main` was red in CI after 5 of
the 12 pushes since 2026-12-24, mostly on coverage, which no local step ran.

## Decision

- draw uses the runner of popis: sessions run in a `bwrap` sandbox, the runner guards the
  git refs, and a new `#[ignore]` refuses the review.
- After green gates, a fresh session on another model judges each criterion by running
  things. It sends a task back only with a command and its output, at most twice. Then
  the gates win and the task is marked `CONTESTED` for the owner.
- Each session, gate, evaluation and end is one line of `.batch/events.jsonl`.
- The gate scripts read `DRAW_GATE_JOBS`, `DRAW_GATE_THREADS`, `DRAW_GATE_MEMORY` and
  `DRAW_GATE_CPU`; the defaults are the old laptop limits.

## Alternatives considered

- **A reviewer with a veto:** published pilots show that a judge that only reads the
  change accepts real regressions and rejects real improvements too often.
- **More rules in the prompt:** nothing checks them.

## Consequences

One more session per task. Mechanical tasks that another gate proves use `eval=off`.

## Rollback plan

`BATCH_EVAL=off`; the old runner is in git.
