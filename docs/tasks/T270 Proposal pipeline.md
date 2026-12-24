---
id: T270
title: Proposal pipeline
status: ready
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
- **AC-2** — It says where the owner decides, and that nothing goes past those points without
  an answer. It says how to go back a stage when the feedback breaks a concept.
- **AC-3** — Templates for the brief, for a concept and for a feedback round are in
  `docs/templates/`, made from what [[T269 Study and exam interview]] needed.
- **AC-4** — Rules for a prototype: one HTML file, no network, sample data marked as such,
  real sizes and theme, open decisions as switches, a list of flows, a way to note feedback
  on each flow and copy it out.
- **AC-5** — Every stage writes to a file, so that a new session can go on from the files alone.
- **AC-6** — It fits on about two pages, and [[Workflow]] links to it.

The *tests*, *models*, *behaviour* and *quality* steps are skipped: there is no Rust code.

## Out of scope

- The proposal itself ([[T271 Study and exam proposal]]).

## Files owned

- `docs/process/Proposal Pipeline.md` (new)
- `docs/templates/` (new templates)
- `docs/process/Workflow.md` (one link)

## Subtasks (one commit each)

- [ ] pipeline — `docs(T270): describe the proposal pipeline`
- [ ] templates — `docs(T270): add the brief, concept and feedback templates`

## Learning path

None: process only.

## Log

- 2026-12-24 — Written from a request of the owner, before any answer about the feature.
