---
id: T272
title: Study and exam prototypes
status: review
wave: 142
branch: task/T272-study-and-exam-prototypes
depends_on: [T271]
adrs: []
feature: ""
tutorial: ""
tags: [task, proposal, study]
---

# T272 Study and exam prototypes

## Goal

HTML prototypes of the concepts of [[T271 Study and exam proposal]] that the owner opens on the
computer and on the tablet, to feel how each one would work before anything is built.

## Known facts (2026-12-24)

- `docs/proposals/tablet-flows-prototype.html` ([[T238 Tablet flow prototype]]) already has the
  device frame, the menus, drawing with the pen and sample PDFs, and can be the base.

## Spec

- **AC-1 (Self-contained)** — No build step and no network request; it opens from `file://`.
  *Check:* no external URL in it.
- **AC-2 (Concepts side by side)** — Each concept can be tried and changed for another without
  losing the place in the story. One file per concept or one with a switch: whichever keeps
  them equal in finish, so that the idea is judged and not the polish.
- **AC-3 (Whole stories)** — Every story of the brief can be done from start to end: the pen
  writes, the clock runs (with a way to speed it up), answers are marked, the result and the
  errors come from what was done.
- **AC-4 (Awkward moments)** — Also the time running out, leaving in the middle, a skipped
  question, a wrong answer key, and the first use with nothing in it.
- **AC-5 (Real limits)** — 48 dp targets, the colours of the theme, and landscape, portrait and
  split screen. What is only sample data is marked.
- **AC-6 (Feedback)** — Each flow has *makes sense*, *does not* and a note, and all of it can be
  copied as text for [[T273 Study and exam feedback and plan]].
- **AC-7 (Checked)** — A browser script walks every flow in every size: no script error, nothing
  outside the screen, targets large enough. The result is in the log.
- **AC-8** — Only the files owned change.

The *tests*, *models*, *behaviour* and *quality* steps are skipped: there is no Rust code.

## Out of scope

- Code of the app.

## Files owned

- `docs/proposals/study-and-exam-*.html` (new)
- `docs/proposals/Study and exam proposal.md` (corrections found while prototyping)

## Subtasks (one commit each)

- [x] prototypes — `docs(T272): add the study and exam prototypes`
- [x] corrections — `docs(T272): correct the proposal from the prototypes`

## Learning path

None: a proposal, no user-facing code.

## Log

- 2026-12-24 — Written from a request of the owner, before any answer about the feature.
- 2026-12-24 — Started. The owner chose C1 *Answer sheet* and C2 *Session that drives draw*; the first
  screen of C3 is a switch. One file with a switch of concept (AC-2). The interface is in Portuguese,
  the language of the owner, who asked for it; the vault stays in English.
- 2026-12-24 — One file, `study-and-exam-prototype.html`. The side of draw is a stand-in: pen, eraser,
  undo, pages and a sample PDF.
- 2026-12-24 — Checked by script in headless Chromium: 13 flows, both concepts, landscape and portrait,
  a third and half of the screen, 936 views (targets of 48 dp, nothing outside the screen or cut), and
  40 checks of behaviour. No script error and no network request. Not tried on the tablet.
- 2026-12-24 — Looking at the pictures found four defects that the script did not see: stretched key
  cells, unreadable icons, a wrong text in the sample PDF and times in UTC. Fixed, and checked again.
- 2026-12-24 — Tests, models, behaviour and quality steps skipped: no Rust code.
- 2026-12-24 — **Waits for the owner** to try it. The feedback goes to [[T273 Study and exam feedback and plan]].
