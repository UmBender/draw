---
id: T269
title: Study and exam interview
status: review
wave: 139
branch: task/T269-study-and-exam-interview
depends_on: [T254]
adrs: []
feature: ""
tutorial: ""
tags: [task, proposal, study]
---

# T269 Study and exam interview

## Goal

A clear, written picture of what the study and exam feature must have, taken from the owner
in an interview that questions every answer ("grill me"). The result is a brief,
`docs/proposals/Study and exam brief.md`. No solution is proposed yet.

First of five steps: this interview, [[T270 Proposal pipeline]],
[[T271 Study and exam proposal]], [[T272 Study and exam prototypes]],
[[T273 Study and exam feedback and plan]].

## What the owner asked (2026-12-24, in their words)

> Gostaria de adicionar um feature para fazer questões e para simular provas, como sei que
> não tem nada muito parecido com isso no mercado, gostaria que você construisse primeiro um
> pipeline para a construação de propostas para fazer isso, daí então construir protótipos
> utilizando html para ver como ficaria na realidade. E ai então para eu dar feedback sobre
> o que faz sentido e o que não faz. Mas antes disso gostaria que você fizesse um grill-me
> para checar de forma clara o que a feature tem que ter.

"Fazer questões" can mean *solving* questions or *writing* them. Ask this first.

## Known facts (2026-12-24)

- [[Tablet flows proposal]], section *Later: a study mode*, holds the owner's earlier idea:
  organise lists and studies, tick the questions done, follow a study plan, and simulate an
  exam with time measured. The same note says the tablet is mainly for solving exercise
  lists and writing on images.
- [[PDF lists]] already opens a PDF of exercises as pages to write on (Android only), and
  each page keeps its file and page number. Drawings are kept on a Drawings screen
  ([[T246 Drawings on disk]], [[T247 Drawings screen]]).
- [[T232 Stroke times and session mode]] (not built) records when each stroke was made, and
  lets *another* app open draw for one question. The interview must settle whether the
  study feature lives inside draw or in that other app.
- [[Home]] calls draw a minimal scratch canvas with "no files to manage" and few features.
  This feature may go against that; the owner must say so knowingly.
- Rules that hold today: no new crate without an ADR ([[ADR-0014 Minimal dependencies and no unsafe]]),
  the file format promise ([[ADR-T108-1 The draw file format and its promise]]), the redraw
  budgets ([[ADR-T24-5 Redraw budgets]]). Target tablet: Lenovo Tab M11 (TB330FU).

## How to run the interview

- Talk in Portuguese; write the brief in English, like the rest of the vault. Keep the
  owner's own words as quotes where the wording matters.
- One topic at a time, one to three questions per turn. Each question comes with the
  recommended answer and what changes if it is another.
- Do not accept a vague answer: ask for the last real case ("the last mock exam you did: which
  exam, on paper or on screen, what went wrong?"). Point out contradictions with earlier
  answers and with the facts above.
- Look in the code and the notes before asking what they can answer.
- After each topic, write its answers into the brief, so that a lost session loses nothing.
- *I don't know* is an answer: it goes to *Open questions*, for the prototypes to settle.
- End by reading the whole back to the owner, who confirms or corrects it.

## Topics to cover

1. **Who and what for** — which exams or contests, which subjects, how often, alone or shared.
2. **Today** — what is used now (Nebo, paper, sites), step by step, and what hurts.
3. **Questions** — where they come from (PDF, photo, typed, a bank), what one question is
   (a page, part of a page, several pages), multiple choice or written, answer keys, how
   PDFs with many questions per page are split.
4. **Solving** — where the working goes, marking an answer, skipping, coming back, help.
5. **Exam** — time in total or per question, pause, order, what is locked during it, what
   happens at the end of the time or if the app closes.
6. **Correction** — by key, by the owner, or otherwise; partial marks; seeing the working again.
7. **After** — errors to repeat, statistics that change a decision, study plan, history.
8. **Devices** — tablet, desktop or both; moving data between them; offline.
9. **Limits** — what it must never do, what may be left out, privacy, network, AI yes or no.
10. **Success** — the smallest version worth using next week, and how to tell that it works.

## Spec

- **AC-1** — Each of the ten topics has answers in the brief, or is under *Open questions*
  with the reason. *Check:* reading the brief against the list.
- **AC-2** — The brief separates *must have*, *nice to have* and *not wanted*, and each *must
  have* names the real case it comes from.
- **AC-3** — At least three complete stories, from opening the app to closing it: solving a
  list, doing a mock exam, reviewing the errors (or those that the interview puts in their place).
- **AC-4** — Conflicts with today's principles and rules are listed, with the owner's decision.
- **AC-5** — The owner confirmed the brief; the date is in the log. Without the owner this
  task cannot be done: it does not go in an unattended batch.
- **AC-6** — Only the files owned change.

The *tests*, *models*, *behaviour* and *quality* steps are skipped: there is no Rust code.

## Out of scope

- Solutions, screens, names of menus, estimates.

## Files owned

- `docs/proposals/Study and exam brief.md` (new)

## Subtasks (one commit each)

- [x] interview — `docs(T269): record the study and exam interview`
- [x] brief — `docs(T269): settle the study and exam brief`

## Learning path

None: a proposal, no user-facing code.

## Log

- 2026-12-24 — Written from a request of the owner, before any answer about the feature.
- 2026-12-24 — Interview started.
- 2026-12-24 — Interview done, all ten topics. It took one commit per topic instead of one for the
  whole, so that a lost session would lose nothing.
- 2026-12-24 — The owner confirmed the brief (AC-5), with corrections: a streak is wanted, reminders
  are open, mock exams of mathematics come later, and the working is always written in draw.
- 2026-12-24 — The owner asked that this public repository leave out their personal goals. The brief
  has only the needs of the tool and of the integration.
- 2026-12-24 — A mock exam and the streak have no real case behind them yet (AC-2); the brief says so.
- 2026-12-24 — Tests, models, behaviour and quality steps skipped: no Rust code.
