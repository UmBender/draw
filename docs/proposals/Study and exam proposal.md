---
title: Study and exam proposal
task: "[[T271 Study and exam proposal]]"
date: 2026-12-24
status: awaiting-verdicts
tags: [proposal, study]
---

# Study and exam proposal

Three ways to build the study tool of the [[Study and exam brief]] and its link with draw.

The owner is asked first **which concepts to prototype** in [[T272 Study and exam prototypes]]
(see [Recommendation](#recommendation)). The verdicts of the ranking come after trying them.

This repository is public: the proposal describes the tool and the integration, not the owner's
goals or sources.

## Limits every idea is measured against

| Limit | Value | Source |
|-------|-------|--------|
| Where the study lives | In a new tool; draw only opens at the right question and gives back the drawing with the times of the strokes | [[Study and exam brief#Conflicts with today's rules]] |
| Recording | One tap per multiple-choice question | [[Study and exam brief#Must have]] |
| Network | None needed on the tablet; data leaves through a synchronised folder | [[Study and exam brief#Must have]] |
| Dependencies of draw | No new crate without an ADR | [[ADR-0014 Minimal dependencies and no unsafe]] |
| File format of draw | Every later build reads every version from 1 up | [[ADR-T108-1 The draw file format and its promise]] |
| Redraw of draw | Overlay under 2 ms, full under 16 ms | [[ADR-T24-5 Redraw budgets]] |
| Binary of draw | Under 20 MiB | [[ADR-T82-1 Shipped binary limit of 20 MiB]] |
| Target tablet | Lenovo Tab M11, Android 15, 1280 × 800 dp in landscape | [[Tablet flows proposal]] |

## Survey

Is there really nothing like it? Checked on 2026-12-24, from store listings, help pages and
documentation. **No app was installed**: this is what they say of themselves. *Updated* is the
date in the store.

### Lists of questions and exam simulators

| App | Does for our stories | Stops at |
|-----|----------------------|----------|
| [OMR Master](https://play.google.com/store/apps/details?id=in.rankguard.mcqmarker) (Android, updated 2026-11-25) | The closest. An answer sheet for any book: a range of question numbers, one question at a time with its time, the key typed or read by the camera, marked by itself, slowest questions, countdown, sections, history by subject and topic, doing only the wrong ones again. Offline. Has a floating sheet over a PDF app | No dates for review, no reason for an error, no *guess* (only a bookmark). The exam can be paused, up to 5 times. Results leave as PDF. Nothing for written mathematics |
| [MarkSheet](https://enoiu.com/en/app/marksheet/) (Android, iOS, web; page updated 2026-04-29) | Answer sheets of any size and first number, time per question in a graph, partial marks, **written questions**, sheets kept as templates | No review by date, no topics or errors over time in its description. JSON is offered for sharing sheets |
| [QuizyPi](https://play.google.com/store/apps/details?id=com.reakabc.omr) (Android, updated 2026-11-05) | Answer sheets, key typed before or after, results by subject | Review by date and reasons are not mentioned. Results leave as PDF or text |
| [OMR for U](https://github.com/mdebabrata2004/OMR-for-U) (web, installable, offline) | Answer sheet, countdown that closes by itself, average time and slowest questions | The owner marks each answer right or wrong, with no key to type. Nothing after the test |
| [Exam Timer](https://play.google.com/store/apps/details?id=com.create.aozora.examtimer) (Android, updated 2026-12-18) | Time per question against a target, records, rate of right answers | No letters and no key in its description |

Question sites and question banks do all of this for **their own** questions. They do not take in a
printed book or a PDF, so they cannot be the one place.

### Handwriting and PDF apps

| App | Does for our stories | Stops at |
|-----|----------------------|----------|
| draw, today | A PDF of exercises becomes pages to write on, each with its file and page number ([[PDF lists]]) | Knows nothing of questions, answers or time |
| [Goodnotes](https://support.goodnotes.com/hc/en-us/articles/10012900399887) | Handwriting on PDF; a timer with a history of sessions | Its help page gives the timer for iPhone and iPad only (read as a search extract). The timer is per session |
| [Flexcil](https://apps.apple.com/us/app/flexcil-note-good-pdf-reader/id1531466462) | Writing beside a PDF, links between the two | No answers or time per question in the listing |

### Error notebooks, spaced repetition and study control

| App | Does for our stories | Stops at |
|-----|----------------------|----------|
| [Anki](https://docs.ankiweb.net/deck-options.html) | Decides when a card comes back, times each card, works offline | The unit is a card made by hand with a front and a back. Each question of a book would have to be typed as a card first |
| [TacticalStudy](https://apps.apple.com/ms/app/tacticalstudy/id6757744235) (iOS; search extract) | Practice problems marked *correct*, *hard* or *incorrect*, back after some days | No Android version found |
| Error notebooks, such as [Error Note](https://apps.apple.com/us/app/error-note/id6755984755) and [MistakeBook](https://apps.apple.com/de/app/mistakebook/id6757340127) (iOS; search extracts) | A photo or text of the wrong question, back by date | Each error is entered by hand, after the fact. No time, no session |
| [Aprovado](https://apps.apple.com/us/app/aprovado/id586767537) (Android and iOS) | Hours of study, review dates, exercises logged as totals, graphs, sync | Works by subject, not by question |

### The stories against the closest apps

| Part of a story | Exists? |
|-----------------|---------|
| One tap per letter, with the time counted | Yes: OMR Master |
| *Guess* that brings a lucky hit back | Not found. A bookmark comes close, by hand |
| Key typed in sequence and marked | Yes: OMR Master, QuizyPi |
| Reason of each error | Only in error notebooks, typed one by one |
| Exam with countdown that closes | Yes, several. Without pause and silent about the times until the end: not found |
| The same question back in 7, 21 and 60 days, by its reference | Only by making a card for each question |
| Written mathematics with a time limit, in the same history | Not found |
| The working of each question tied to its result | Not found |
| Results that AI can read, with every time | Not found: PDF or text |

### What is really missing

The owner's belief is **half right**. The answer sheet with a clock and a key exists, is free to
try and works offline. A tool that only did that would not be worth building.

What was not found anywhere:

1. **The joins.** Session → errors with reasons → review by date, without typing any question again.
2. **Two kinds of study in one history**: letters and written mathematics.
3. **An open record** of every question, for AI and for the owner's own tools.
4. **The working tied to the question**, which no answer sheet can do without a drawing app.

Points 1 to 3 need a new tool but nothing from draw. Only point 4 needs the integration.
