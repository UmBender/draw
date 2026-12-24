---
id: T270
title: Proposal pipeline
status: review
wave: 140
branch: task/T270-proposal-pipeline
depends_on: [T269]
adrs: []
feature: ""
tutorial: ""
tags: [task, proposal, study]
---

# T270 Proposal pipeline

## Goal

A written, repeatable way to go from an idea of the owner to tasks ready to build, for
features that have no model to copy: `docs/process/Proposal Pipeline.md`. The study and exam
feature is the first to use it.

## Known facts (2026-12-24)

- It was done twice without being written down: survey, prototype and plan in
  [[T237 Tablet flow survey]], [[T238 Tablet flow prototype]] and
  [[T239 Plan the tablet flow tasks]], and before that [[T226 Tablet interaction proposal]].
  What worked there: nine fields per idea, a ranking with verdicts, decisions as switches in
  the prototype, a second round after the owner tried it.
- `docs/templates/Proposal.md` ranks separate ideas. It has no place for *alternative
  concepts of the same feature*, which this feature needs.
- [[Workflow]] starts at a task that is already defined; the pipeline ends there.

## Spec

- **AC-1** — The pipeline has these stages, each with input, output file, who acts, and the
  condition to go on: interview → brief → research → concepts → proposal → prototypes →
  feedback → verdicts → tasks.
  *Check:* script: nine rows in this order, no empty cell.
- **AC-2** — It says where the owner decides, and that nothing goes past those points without
  an answer. It says how to go back a stage when the feedback breaks a concept.
  *Check:* reading; every stage marked as the owner's names the answer it waits for.
- **AC-3** — Templates for the brief, for a concept and for a feedback round are in
  `docs/templates/`, made from what [[T269 Study and exam interview]] needed.
  *Check:* script: every section of [[Study and exam brief]] has its place in the brief template;
  the concept template has what AC-2 to AC-4 of [[T271 Study and exam proposal]] ask for.
- **AC-4** — Rules for a prototype: one HTML file, no network, sample data marked as such,
  real sizes and theme, open decisions as switches, a list of flows, a way to note feedback
  on each flow and copy it out.
  *Check:* reading, against AC-1 to AC-7 of [[T272 Study and exam prototypes]].
- **AC-5** — Every stage writes to a file, so that a new session can go on from the files alone.
  *Check:* the note says how to find the current stage from the files.
- **AC-6** — It fits on about two pages, and [[Workflow]] links to it.
  *Check:* script: at most 1000 words, and every wikilink of the changed notes resolves.

The *tests*, *models*, *behaviour* and *quality* steps are skipped: there is no Rust code.

## Out of scope

- The proposal itself ([[T271 Study and exam proposal]]).

## Files owned

- `docs/process/Proposal Pipeline.md` (new)
- `docs/templates/` (new templates)
- `docs/process/Workflow.md` (one link)

## Subtasks (one commit each)

- [x] spec — `docs(T270): specify the pipeline acceptance criteria`
- [x] pipeline — `docs(T270): describe the proposal pipeline`
- [x] templates — `docs(T270): add the brief, concept and feedback templates`
- [x] docs — `docs(T270): close the pipeline task note`

## Learning path

None: process only.

## Log

- 2026-12-24 — Written from a request of the owner, before any answer about the feature.
- 2026-12-24 — Started. Each criterion got a check, by script or by reading.
- 2026-12-24 — The pipeline has 962 words. A concept and a feedback round are sections inside the
  proposal, not files of their own, because T271 and T273 own only the proposal.
- 2026-12-24 — One stop was added that the tasks did not have: after the proposal, the owner says
  which concepts to prototype. T271 has to end with that question.
- 2026-12-24 — AC-1, AC-3 and AC-6 checked by script, AC-2, AC-4 and AC-5 by reading;
  `scripts/check.sh` is green. Tests, models, behaviour and quality steps skipped: no Rust code.
