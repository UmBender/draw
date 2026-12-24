---
id: T273
title: Study and exam feedback and plan
status: review
wave: 143
branch: task/T273-study-and-exam-feedback-and-plan
depends_on: [T272]
adrs: []
feature: ""
tutorial: ""
tags: [task, proposal, study]
---

# T273 Study and exam feedback and plan

## Goal

The owner's feedback on [[T272 Study and exam prototypes]] turned into decisions, and the
accepted parts turned into tasks for the `implement-task` skill.

Starts only after the owner has tried the prototypes.

## Spec

- **AC-1 (Feedback)** — For each flow and concept: what makes sense, what does not and why, in
  the owner's words. Unclear points are asked again, as in [[T269 Study and exam interview]].
- **AC-2 (Rounds)** — What does not make sense is changed in the proposal and the prototypes and
  shown again, until the owner says it is settled. Each round is dated.
- **AC-3 (Verdicts)** — Every idea has `accepted`, `later` or `rejected`, every decision has an
  answer, and the proposal becomes `decided`.
- **AC-4 (Tasks)** — Every accepted idea is covered by tasks that follow `docs/templates/Task.md`,
  each small enough for a few short sessions; the first ones give the smallest version worth using.
- **AC-5** — [[T232 Stroke times and session mode]] and the tasks not built yet are amended where
  they overlap. New principles for draw, if any, get an ADR.

The *tests*, *models*, *behaviour* and *quality* steps are skipped: there is no Rust code.

## Out of scope

- Implementing the tasks.

## Files owned

- `docs/proposals/Study and exam proposal.md`, `docs/proposals/study-and-exam-*.html`
- the new task notes, and T232 if it needs amending

## Subtasks (one commit each)

- [x] feedback — `docs(T273): record the study and exam feedback`
- [x] verdicts — `docs(T273): record the study and exam verdicts`
- [x] tasks — `docs(T273): plan the study and exam tasks`

## Learning path

None: planning only.

## Log

- 2026-12-24 — Written from a request of the owner, before any answer about the feature.
- 2026-12-24 — One round. The owner tried the prototype and said that it makes sense, as a whole and
  without notes per flow. The options shown first are the starting point where nothing was chosen.
- 2026-12-24 — Verdicts: C1 now, C2 later, C3 dropped. Nine ideas accepted, six for later, one rejected.
  Building waits for the owner's sessions with OMR Master.
- 2026-12-24 — The tasks of the new tool are in its own repository, as decided, so AC-4 is met there and
  not in `docs/tasks`. The proposal says which task covers which idea.
- 2026-12-24 — [[T232 Stroke times and session mode]] amended for D1 to D3; it now also depends on
  [[T264 Open and receive files from other apps]]. No new principle for draw, so no ADR.
- 2026-12-24 — Tests, models, behaviour and quality steps skipped: no Rust code.
