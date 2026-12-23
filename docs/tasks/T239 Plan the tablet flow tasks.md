---
id: T239
title: Plan the tablet flow tasks
status: done
wave: 109
branch: task/T239-plan-the-tablet-flow-tasks
depends_on: [T237, T238]
adrs: []
feature: ""
tutorial: ""
tags: [task, planning, android, ux]
---

# T239 Plan the tablet flow tasks

## Goal

One implementation task per accepted idea, or per group of ideas that only makes
sense together, ready for the `implement-task` skill.

Starts only after the owner has tried [[T238 Tablet flow prototype]] and filled
the verdicts in [[Tablet flows proposal]].

## Spec

- **AC-1** — The verdicts and the answers to *Decisions for the owner* are
  recorded in the proposal, and its status becomes `decided`.
- **AC-2** — Every accepted idea is covered by a new task, or by several when it is
  too big for one; `later` and `rejected` ideas get none.
- **AC-3** — Each task note follows `docs/templates/Task.md`: goal, acceptance
  criteria that name their tests, files owned, dependencies. Two tasks of the
  same wave never own the same file ([[Parallel Execution]]).
- **AC-4** — What the owner changed while trying the prototype is in the tasks.
- **AC-5** — [[T232 Stroke times and session mode]] and
  [[T233 PDF pages as backgrounds]] are checked for overlap and amended if needed.

## Out of scope

- Implementing the tasks.

## Files owned

- `docs/proposals/Tablet flows proposal.md` (verdicts)
- the new task notes, and T232 and T233 if they need amending

## Subtasks (one commit each)

- [x] verdicts — `docs(T239): record the tablet flow verdicts`
- [x] tasks — `docs(T239): plan the tablet flow tasks`

## Learning path

None: planning only.

## Log
- 2026-12-22 — The owner accepted the second round as recommended. 20 ideas became
  27 tasks, T240 to T266: a task must fit a few small sessions, so D2, X1, L1, L2
  and I1 are split (AC-2 reworded). They form one chain, because almost all touch
  `app.rs` and `tablet_ui.rs`; that also satisfies AC-3.
- 2026-12-22 — PDF pages use the background layer, so lists do not have to wait
  for images as shapes. File version 2 is written only for drawings that version 1
  cannot hold.
- 2026-12-22 — [[T233 PDF pages as backgrounds]] is reduced to the desktop.
  [[T232 Stroke times and session mode]] does not overlap and stays as it is.
