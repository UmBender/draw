---
id: T237
title: Tablet flow survey
status: review
wave: 107
branch: task/T237-tablet-flow-survey
depends_on: [T231, T235, T236]
adrs: []
feature: ""
tutorial: ""
tags: [task, proposal, android, ux]
---

# T237 Tablet flow survey

## Goal

A proposal, `docs/proposals/Tablet flows proposal.md`, that lists every place
where the tablet still follows a desktop flow that makes no sense there, or
where a tool is hard to reach or unclear, and proposes the menus that fix it.
[[T226 Tablet interaction proposal]] asked "can every command be reached by
touch?". This task asks the next question: "does the activity work from start to
end on a tablet?", for example, where does an exported PNG go?

First of three steps: this survey, then [[T238 Tablet flow prototype]], then
[[T239 Plan the tablet flow tasks]].

## Spec

- **AC-1 (Survey by activity)** — The survey goes activity by activity (start,
  save, export, insert, copy and paste, pages, tools, settings, help, leave) and
  gives each finding an id, what happens today, a severity and its evidence.
  *Check:* every finding names a source file, or says it was seen in the running
  interface.
- **AC-2 (Honest evidence)** — What was read in the code, what was seen in the
  running interface and what still needs a check on the tablet are kept apart.
  *Check:* reading the *How this was checked* section.
- **AC-3 (Ideas)** — Every idea has the nine fields of
  `docs/templates/Proposal.md` and names the findings it solves; every finding is
  solved by an idea, or is listed as left out with a reason.
  *Check:* script over the note.
- **AC-4 (Ranking)** — One ranking row per idea, scored with the template's
  formula, sorted, all verdicts `pending`; short list of at most five.
  *Check:* script over the note.
- **AC-5 (Docs only)** — Only the files owned change. *Check:* `git diff --name-only main`.

The *tests*, *models*, *behaviour* and *quality* steps are skipped: there is no
code, as in [[T226 Tablet interaction proposal]].

## Out of scope

- Code of any kind.
- The prototype ([[T238 Tablet flow prototype]]) and the implementation tasks
  ([[T239 Plan the tablet flow tasks]]).

## Files owned

- `docs/proposals/Tablet flows proposal.md`
- the task notes T237, T238 and T239 (created here)

## Subtasks (one commit each)

- [x] spec — `docs(T237): plan the tablet flow tasks and specify the survey`
- [x] proposal — `docs(T237): survey the tablet flows and propose menus`

## Learning path

None: a proposal, no user-facing code.

## Log

- 2026-12-22 — Planned with T238 and T239 at the owner's request: survey first,
  then a browser prototype, both reviewed by the owner before any task is written.
- 2026-12-22 — Wrote the proposal: 29 findings and 16 ideas. Main finding: on
  Android nothing is written to storage (`files_dir` and `state_dir` are `None`),
  so save, export and autosave fail without a message. The interface was run with
  `--tablet-ui` on a virtual display; the tablet was unplugged, so three points are
  listed in the proposal to confirm on it. AC-3 and AC-4 checked by script.
