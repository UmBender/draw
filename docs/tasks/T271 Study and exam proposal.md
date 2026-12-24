---
id: T271
title: Study and exam proposal
status: review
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
  *Check:* section *Survey*, with *What is really missing*.
- **AC-2 (Concepts)** — Two or three concepts that differ in how the feature works, not in
  looks. One of them is the smallest that is worth using. Each one tells every story of the
  brief from start to end.
  *Check:* section *Concepts*, three *Stories* in each.
- **AC-3 (Honest cost)** — Per concept: size, risk, what it does to the file format, the
  budgets, the dependencies and draw's principles, and what is reused. Facts read in the
  code name the file.
  *Check:* the fields of each concept, and *What was read in the code*.
- **AC-4 (Coverage)** — A table of the *must haves* of the brief against the concepts; what a
  concept leaves out is said.
  *Check:* one row in *Coverage* per *must have* of the brief.
- **AC-5 (Ideas)** — The parts are ranked with `docs/templates/Proposal.md`, all verdicts `pending`.
  *Check:* section *Ranking*; each score is value ÷ cost, highest first.
- **AC-6 (Decisions)** — A recommendation, and the questions that the prototypes must answer.
  *Check:* sections *Recommendation* and *Questions for the prototypes*.
- **AC-7** — [[T232 Stroke times and session mode]] is checked for overlap; the change it needs
  is written in the proposal.
  *Check:* section *What T232 needs to change*.
- **AC-8** — Only the files owned change. *Check:* `git diff --stat main`.

The *tests*, *models*, *behaviour* and *quality* steps are skipped: there is no Rust code.

## Out of scope

- Prototypes and code.

## Files owned

- `docs/proposals/Study and exam proposal.md` (new)

## Subtasks (one commit each)

- [x] research — `docs(T271): survey study and exam tools`
- [x] concepts — `docs(T271): propose study and exam concepts`

## Learning path

None: a proposal, no user-facing code.

## Log

- 2026-12-24 — Written from a request of the owner, before any answer about the feature.
- 2026-12-24 — Started. Dependencies [[T269 Study and exam interview]] and [[T270 Proposal pipeline]] are `done`.
- 2026-12-24 — Survey: the belief that nothing is like it is half right. Answer sheets with time per
  question and a key exist (OMR Master is the closest). Read from store pages and documentation;
  no app was installed.
- 2026-12-24 — Three concepts: C1 *Answer sheet*, C2 *Session that drives draw*, C3 *Prepared block*.
  Recommended: C1 first, growing into C2.
- 2026-12-24 — Found while reading: [[T232 Stroke times and session mode]] cannot return a result on
  exit when draw is opened in split screen. The change is in the proposal; T232 was not edited.
- 2026-12-24 — To confirm on the tablet: whether the Google Drive app lets another app choose one of
  its folders.
- 2026-12-24 — Checked by script: wikilinks, scores and their order, ideas against the ranking, and
  one coverage row for each of the 13 must haves.
- 2026-12-24 — Tests, models, behaviour and quality steps skipped: no Rust code.
- 2026-12-24 — **Waits for the owner**: which concepts go to the prototype. The answer is written in
  *Recommendation*, and [[T272 Study and exam prototypes]] does not start before it.
- 2026-12-24 — The owner chose C1 and C2 for the prototype and agreed with the proposed decisions.
