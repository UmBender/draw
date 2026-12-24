---
id: T271
title: Study and exam proposal
status: ready
wave: 141
branch: task/T271-study-and-exam-proposal
depends_on: [T269, T270]
adrs: []
feature: ""
tutorial: ""
tags: [task, proposal, study]
---

# T271 Study and exam proposal

## Goal

`docs/proposals/Study and exam proposal.md`: two or three different concepts of the whole
feature that answer the brief of [[T269 Study and exam interview]], compared, with a
recommendation, following [[T270 Proposal pipeline]].

## Known facts (2026-12-24)

- The owner believes nothing on the market is much like it. That is to be checked, not assumed.
- Facts about what exists in draw are in [[T269 Study and exam interview]].

## Spec

- **AC-1 (Research)** — What exists is looked up with sources and dates: apps for question
  lists, exam simulators, PDF note apps, error notebooks, spaced repetition. For each: what it
  does for the stories of the brief and where it stops. It ends with what is really missing.
- **AC-2 (Concepts)** — Two or three concepts that differ in how the feature works, not in
  looks. One of them is the smallest that is worth using. Each one tells every story of the
  brief from start to end.
- **AC-3 (Honest cost)** — Per concept: size, risk, what it does to the file format, the
  budgets, the dependencies and draw's principles, and what is reused. Facts read in the
  code name the file.
- **AC-4 (Coverage)** — A table of the *must haves* of the brief against the concepts; what a
  concept leaves out is said.
- **AC-5 (Ideas)** — The parts are ranked with `docs/templates/Proposal.md`, all verdicts `pending`.
- **AC-6 (Decisions)** — A recommendation, and the questions that the prototypes must answer.
- **AC-7** — [[T232 Stroke times and session mode]] is checked for overlap; the change it needs
  is written in the proposal.
- **AC-8** — Only the files owned change.

The *tests*, *models*, *behaviour* and *quality* steps are skipped: there is no Rust code.

## Out of scope

- Prototypes and code.

## Files owned

- `docs/proposals/Study and exam proposal.md` (new)

## Subtasks (one commit each)

- [ ] research — `docs(T271): survey study and exam tools`
- [ ] concepts — `docs(T271): propose study and exam concepts`

## Learning path

None: a proposal, no user-facing code.

## Log

- 2026-12-24 — Written from a request of the owner, before any answer about the feature.
