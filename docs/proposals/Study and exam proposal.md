---
title: Study and exam proposal
task: "[[T271 Study and exam proposal]]"
date: 2026-12-24
status: decided
tags: [proposal, study]
---

# Study and exam proposal

Three ways to build the study tool of the [[Study and exam brief]] and its link with draw.

The owner is asked first **which concepts to prototype** in [[T272 Study and exam prototypes]]
(see [Recommendation](#recommendation)): answered, C1 and C2. After trying them the owner
accepted C1 now and C2 later (see [Ranking](#ranking)).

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
| [OMR Master](https://play.google.com/store/apps/details?id=in.rankguard.mcqmarker) (Android, updated 2026-11-25) | The closest. An answer sheet for any book: a range of question numbers, one question at a time with its time, the key typed or read by the camera, marked by itself, slowest questions, countdown, sections, history by subject and topic, doing only the wrong ones again. Offline. Has a floating sheet over a PDF app | No dates for review, no reason for an error, no *guess* (only a bookmark). The exam can be paused, up to 5 times. Results leave as PDF. Nothing for written mathematics. Free, with ads and paid extras (0.49 to 4.99 US dollars). No source code or open licence was found, so it can be tried but not extended |
| [MarkSheet](https://enoiu.com/en/app/marksheet/) (Android, iOS, web; page updated 2026-04-29) | Answer sheets of any size and first number, time per question in a graph, partial marks, **written questions**, sheets kept as templates | No review by date, no topics or errors over time in its description. JSON is offered for sharing sheets |
| [QuizyPi](https://play.google.com/store/apps/details?id=com.reakabc.omr) (Android, updated 2026-11-05) | Answer sheets, key typed before or after, results by subject | Review by date and reasons are not mentioned. Results leave as PDF or text |
| [OMR for U](https://github.com/mdebabrata2004/OMR-for-U) (web, installable, offline) | Answer sheet, countdown that closes by itself, average time and slowest questions | The owner marks each answer right or wrong, with no key to type. Nothing after the test. Its code can be read, but all rights are reserved, so it is no base for ours |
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
| Exam with countdown that closes | Yes: OMR for U closes by itself, and offers pause only in its practice mode. With the time of every question shown afterwards: not confirmed in any |
| The same question back in 7, 21 and 60 days, by its reference | Only by making a card for each question |
| Written mathematics with a time limit, in the same history | Partly: MarkSheet has written questions and time limits, but no history by topic in its description |
| The working of each question tied to its result | Not found |
| Results that AI can read, with every time | Not found: PDF or text |

### What is really missing

The owner's belief is **half right**. The answer sheet with a clock and a key exists, is free to
try and works offline. A tool that only did that would not be worth building.

What was not found anywhere:

1. **The joins.** Session → errors with reasons → review by date, without typing any question again.
2. **Two kinds of study in one history**, by topic: letters and written mathematics.
3. **An open record** of every question, for AI and for the owner's own tools.
4. **The working tied to the question**, which no answer sheet can do without a drawing app.

Points 1 to 3 need a new tool but nothing from draw. Only point 4 needs the integration.

## What was read in the code

On `main` at `976837b`.

| Fact | Where |
|------|-------|
| draw only declares the launcher entry: no other app can open it with a file or a question | `packaging/android/app/src/main/AndroidManifest.xml` |
| draw does not read the intent it was opened with, and does not listen for a new one while open | `DrawActivity.java`: no `getIntent`, no `onNewIntent` |
| Drawings are in the app's own external folder, falling back to its internal one | `crates/draw-sys/src/android/storage.rs` (`AndroidPaths`) |
| A page from a PDF keeps the file name and page number | `crates/draw-core/src/core/background.rs` (`PageSource`) |
| A stroke has points, optional widths and a style, but no time. The reader takes the fields by position | `crates/draw-core/src/core/snapshot.rs` (`read_stroke`) |
| The document file is at version 2. A drawing that version 1 can hold is still written as version 1 | `crates/draw-core/src/core/file.rs`, `editor.rs` (`file_version`) |
| Another app can read one file at a time from draw, with a grant for its address | `ShareProvider.java` ([[ADR-T242-1 Files leave the app through one request at a time]]) |
| draw changes its layout by window width: 840 dp or more, 600 to 839, under 600 | `src/shell/tablet_ui.rs` (`SizeClass`) |

What this gives in split screen, on 1280 dp: with a third for the study tool, draw keeps about
850 dp and its full dock. With half, it gets about 640 dp and the medium layout.

Three facts of Android matter to every concept:

- An app can ask the system to open another one **beside it**, with `FLAG_ACTIVITY_LAUNCH_ADJACENT`
  together with `FLAG_ACTIVITY_NEW_TASK`. Both stay running side by side from Android 10 on
  ([multi-window](https://developer.android.com/develop/ui/views/layout/support-multi-window-mode)).
- An app opened that way **cannot give a result back on exit**: the caller gets *cancelled* at
  once ([`startActivityForResult`](https://developer.android.com/reference/android/app/Activity)).
- A folder chosen once can stay readable and writable, but it cannot be `Android/data`, where
  draw keeps its files
  ([documents](https://developer.android.com/training/data-storage/shared/documents-files)).

**To confirm on the tablet:** forum posts, such as
[this one](https://community.cryptomator.org/t/cryptomator-not-usable-without-webdav-or-not-listed-cloud-storages/11933/16), say that the Google Drive app does
not offer its folders to other apps. If that is still true, a synchronising app keeps a local
folder in step with Drive, or each session is sent with *Share*.

## Prototype

[study-and-exam-prototype.html](study-and-exam-prototype.html) ([[T272 Study and exam prototypes]]):
C1 and C2 in one file, with a switch that keeps the place, thirteen flows and the open decisions as
switches. The interface is in Portuguese. Open it in a browser; on the tablet, use *Tela cheia*.
Data, the PDF, the answer of AI and the side of draw are samples or stand-ins.

Building it settled some details, to be judged with the rest:

- **A key typed one row out of step** can be noticed: when shifting it by one row would give three or
  more right answers extra, the tool says so, and offers to insert or remove a letter.
- **Correction needs a way for annulled questions**: they leave the numbers and the review.
- **In C2 with a PDF, the question remembers the page where it was last worked on.** Three questions
  share a page, so the picture at the correction shows the page and not the question.
- **A page never turns while the pen is down**; it waits for the end of the stroke.

## Concepts

All three are a new Android tool, apart from draw, and share these parts:

- **The sheet**: the letters, *guess*, *skip* and the clock.
- **The correction**: the key typed in sequence, then a reason for each error.
- **The record**: one text file per session, in JSON Lines. A line is added at each tap, so a crash
  loses nothing, and AI reads it as it is. The reviews that are due and all the numbers are
  **calculated from the records**, never kept apart, so they cannot disagree.

```json
{"session":"2027-03-02T19:10","mode":"practice","subject":"Algebra","source":"Book A","topic":"Factoring","target_s":180}
{"q":"Book A/p34/4","visits":2,"seconds":251,"answer":"C","guess":false,"key":"D","result":"wrong","reason":"misread"}
```

They differ in **who leads the study**: the owner (C1), the page being written on (C2), or the
queue of what is left to do (C3).

### C1 Answer sheet

- **Status** — accepted (2026-12-24).
- **In one sentence** — A narrow answer sheet beside draw that knows nothing about draw; it bets
  that recording and review matter more than the link.
- **How it works** — The first screen has *New session*, *Mock exam*, the reviews that are due and
  the three numbers. The owner puts the tool and draw side by side once, by hand, and Android keeps
  the pair. In draw they write as today, in any drawing. It comes in two cuts:
  - **First cut**, the smallest worth using: session, sheet, correction, record. Mathematics is
    in it: a time limit, *solved with a hint*, and right or wrong by the owner.
  - **Second cut**: review queue, mock exam, the numbers, streak.
- **Differs from the others** — The unit is the session, started by the owner. Nothing has to be
  registered first and nothing in draw changes.
- **Leaves out** — Finding the old working from a question; the time spent writing. It knows only
  the questions already done, so it names the weak topics but cannot point to other questions of them.
- **Reuses** — draw as it is, with [[PDF lists]] for PDFs.
- **Size** — M. A small Android app with about five screens. No work in draw.
- **Risk** — low. It could fail by being little better than the answer sheets that exist: what
  makes it different is only the review, the reasons, mathematics and the record.
- **File format** — No change.
- **Budgets** — None at risk: the clock runs in the other app.
- **Dependencies** — None in draw. The new tool chooses its own.
- **Principles of draw** — Keeps them all.
- **To learn from the prototype** — Does it feel like one place, or do two apps bring the back and
  forth again? Is a third of the screen enough for the sheet?

#### Stories

1. **Solving a list from a printed book** — The owner opens the pair. The tool shows the due
   reviews and the weak topics; they tap *New session*, and choose subject, book, topic and first
   question. They write in draw, tap *B*: the time is kept and question 2 starts. At question 4
   they tap *skip*; at 7 they tap *guess* and the letter. After the last one, question 4 comes back
   with its time going on. They end the block and type the key in one go. The tool shows each
   letter beside the key, and the time against the target. They tap a reason for each of the two
   errors. The errors and the guess enter the queue, and the file is in the folder.
2. **Doing a mock exam** — They open the printed set in draw with *Open PDF*. In the tool they
   choose *Mock exam*, the total time and the number of questions; it takes off the time for the
   answer sheet and the clean copy, and shows what is left. The sheet becomes a grid of all the
   questions, in free order, with the countdown, no pause and no time per question. Somebody calls:
   the clock goes on. They write the written part. At zero the grid locks and two questions stay
   blank. They type the key and give their mark to the written part; both marks, the times and the
   topics appear. They note the interruption and give the reasons.
3. **Reviewing the errors** — Nine are due and one topic is the weakest. *Review* starts a session
   made of the nine. The first is only a reference: *Book A, page 34, question 4*. They open the
   book and solve it: right, so it returns in 21 days. The next is wrong: 7 days again. The tool
   names the weakest topic, and **the owner looks for other questions in the book**. For the
   mathematics one, the limit rings, they look at a hint in the book and tap *with a hint*: it stays
   in the queue. To see the old solution they look for it in draw, by date. On the computer, AI
   reads the week's files, and the owner changes the plan in Obsidian.

### C2 Session that drives draw

- **Status** — accepted for later, after C1 is in use (2026-12-24).
- **In one sentence** — The sheet of C1, with draw turning the page by itself for each question;
  it bets that the working tied to its question is worth changing draw.
- **How it works** — Starting a session opens draw beside the tool, in a drawing of that session.
  For a book, each question gets a blank page headed with its reference. For a PDF, the question
  is tied to the PDF page on show. When a letter is tapped, draw goes to the next question's
  page, once the pen is up. *Skip* and coming back do the same. At the correction and in a review,
  the tool shows the picture of the page as it was written. The times of the strokes separate
  thinking from writing.
- **Differs from the others** — The unit is the page of working. The two apps act as one, and the
  study tool leads.
- **Leaves out** — Like C1, it cannot point to questions not done yet.
- **Reuses** — `PageSource` for PDF pages; a page is made and turned as in [[PDF lists]];
  `ShareProvider` as the model for lending one file; the whole-page image of
  [[T243 Whole-page image]] for the picture.
- **Size** — L. All of C1, plus two pieces of draw: stroke times and the link, both in
  [[T232 Stroke times and session mode]].
- **Risk** — medium. A page that turns by itself may surprise the hand. Two apps must agree on
  which question is open, also after one of them is closed by Android.
- **File format** — Optional times on strokes need a version 3 of the document. Old files load as
  before; an older draw refuses a new one. Writing times only in drawings of a session keeps all the
  other drawings as they are.
- **Budgets** — None at risk: turning a page already exists, and draw shows no clock.
- **Dependencies** — No crate. A new exported entry in the manifest of draw.
- **Principles of draw** — Keeps "no files to manage" for the canvas. It adds a door that other
  apps can knock on, which draw does not have today.
- **To learn from the prototype** — Is the page turning by itself a help or a fright? Is seeing the
  old working in a review worth the work? One page per question, or one long page per session?

#### Stories

1. **Solving a list from a printed book** — One app is opened: the tool shows the due reviews and
   the weak topics. They choose subject, book, topic and first question, and draw opens at the side
   on a page headed *Book A · p. 34 · 1*. They write and tap *B*; draw goes to page 2. *Skip* on
   question 4 leaves its page as it is; *guess* on 7. After the last one, draw goes back to the page
   of question 4, with the working begun, and its time goes on. They type the key. Beside each wrong
   answer is the picture of its page, so the reason is chosen while looking at the mistake. The
   errors and the guess enter the queue; records and pictures go to the folder.
2. **Doing a mock exam** — *Mock exam* asks for the PDF, the total time and the number of
   questions, takes off the two averages, and opens draw on the PDF. In free order: a tap on
   question 18 in the grid takes draw to the page where 18 was last worked on, or leaves it where
   it is the first time. The countdown goes on during the call. The written part has its own pages.
   At zero the grid locks, two questions stay blank, and draw stays open. They type the key and
   give the mark of the written part from its pages. Marks, times and topics appear, now also with
   how much of each time was writing. They note the interruption and give the reasons.
3. **Reviewing the errors** — Nine are due and one topic is the weakest. The first question opens a
   clean page in draw; the old page is locked until they answer, because it would show the way.
   Right: 21 days, and both solutions can be compared. The next is wrong: 7 days again. For new
   questions of the weak topic, the owner looks in the book, as in C1. At the time limit of the
   mathematics one they ask for a hint, look it up and finish; it stays in the queue. On the
   computer, AI gets the records, and the pictures only if the owner sends them. The owner changes
   the plan in Obsidian.

### C3 Prepared block

- **Status** — dropped (2026-12-24): most work before the first question, and the owner chooses what to
  study. Its map of a source (R2) stays for later.
- **In one sentence** — The tool knows what each book and PDF contains, and offers a ready block to
  solve; it bets that deciding what to do is a bigger cost than recording it.
- **How it works** — Each source is registered once: chapters, topics, ranges of questions, which
  ones are teaching or challenge, and the key if there is one. The first screen is one card: *Today's
  block: 5 reviews, 6 of the weakest topic, 4 new, about 45 minutes*, with *Start*, *Change* and
  *Choose myself*. Recording, correction and exam are those of C1. With the key registered, a block
  is marked by itself.
- **Differs from the others** — The unit is the question, known before it is done. The tool
  proposes and the owner accepts or changes.
- **Leaves out** — The working tied to the question. The question site stays outside the map: its
  terms forbid reading it, so its sessions are started by hand.
- **Reuses** — draw as it is. The map can be written on the computer, with AI, from the table of
  contents of a book the owner has, and arrive through the same folder.
- **Size** — L. All of C1, the format and the screens of the map, the choice of questions, and the
  work of the owner to register each source.
- **Risk** — medium. A map that is tiresome to fill is never filled, and the first screen is empty
  without one. The brief wants the owner to choose and the plan to stay in Obsidian; a block that is
  always offered pulls the other way.
- **File format** — No change in draw. The map is a second format of the tool, kept for years.
- **Budgets** — None at risk.
- **Dependencies** — None in draw.
- **Principles of draw** — Keeps them all.
- **To learn from the prototype** — Does the owner accept the block or change it every time? How
  much of a map is needed before it helps: only ranges by topic, or each question?

#### Stories

1. **Solving a list from a printed book** — The card offers a block; the due reviews and weak
   topics are listed under it. The owner wants only new ones, so *Change* and *only new*: the tool
   offers questions 1 to 12 of the topic, the first ones not done. They put draw beside it, by hand.
   They write, tap the letter, *skip* 4, mark *guess* on 7, and go back to 4 with its time going on.
   If the book's key is registered, the block is already marked; if not, they type it once and it is
   kept for good. Two reasons, and the errors and the guess enter the queue. The next card takes
   them into account. The file is in the folder.
2. **Doing a mock exam** — A printed set is a source used once: the owner gives the number of
   questions and, if they like, the topics by range. From there it is the exam of C1: the averages
   taken off, the countdown without pause, free order, the call, the written part, the lock with two
   blanks, the key, the two marks, the note and the reasons. The errors enter the queue by the
   reference of the printed set.
3. **Reviewing the errors** — The card is *9 reviews*, then *6 more of the weakest topic*. The first
   is right: 21 days. The next is wrong: 7 days. Then, **without looking for them**, come questions
   of the weakest topic not done yet, with their pages. The mathematics one reaches its limit, is
   finished with a hint and stays in the queue; its old solution is somewhere in draw, by date. On
   the computer, AI reads the week, and the owner changes the plan in Obsidian. The next cards
   follow it only if they also change the proportions in the tool.

### Coverage

`yes` in C1 says in which cut. C2 and C3 contain C1, so they have the same cuts.

| Must have | C1 | C2 | C3 |
|-----------|----|----|----|
| One tap per answer, with a guess | yes, first cut | yes | yes |
| One tool for both kinds of study | yes, first cut | yes | yes |
| Time per question without writing it down | yes, first cut | yes, with writing apart from thinking | yes |
| Printed books and question sites, not only PDFs | yes, first cut | yes | partly: a source needs a map to be offered; the site is always by hand |
| What to review first, leaning towards the weak topics | partly: due questions and weak topics are shown, other questions of them are not (second cut) | partly: as C1 | yes |
| Results with times that AI can read | yes, first cut | yes | yes |
| Time limit for each mathematics question | yes, first cut | yes | yes |
| Key in sequence, a reason for each error | yes, first cut | yes, looking at the working | yes, and the key is typed once |
| Without network, through a synchronised folder | yes, first cut; the way to Drive is to be confirmed | yes, as C1 | yes, as C1; the map comes the other way |
| Mock exam with the rules of the brief | yes, second cut | yes | yes |
| Something like a streak | yes, second cut | yes | yes |
| Working in draw for every source | partly: nothing ties it to the question | yes | partly: as C1 |
| Total time really spent studying | yes, second cut; recorded from the first | yes | yes |

No concept gives **hints** by itself: the tool stops the clock at the limit and records that a hint
was used. The hint comes from the book, or later from AI on the computer.

### Recommendation

**Build C1 first, and grow it into C2.** C3 stays as one screen to try, not as a concept to build.

- C1 is the smallest and is contained in the others, so nothing is thrown away. Its first cut needs
  nothing from draw.
- C2 adds the only thing that no other app can offer. It is also the largest change to draw, so it
  should come after the record has proved useful.
- C3 asks for the most work before the first question, and goes against the wish that the owner
  chooses. What it does best, other questions of a weak topic, can be tried later with only ranges
  by topic.

**For the prototype:** C1 and C2 in full, with a switch between them, and the card of C3 as another
switch on the first screen. The comparison of C1 with C2 settles whether two apps can feel like one.

*What would change this:* if in the prototype the page that turns by itself is not missed in C1,
C2 is not worth its cost. If the owner always wants to be told what to do, C3 goes up.

**Question for the owner: which concepts go to the prototype?** Answer (2026-12-24): C1 and C2, *"prototipa
a folha de respostas e a sessão que conduz o draw"*. C3 is not prototyped as a concept; its first
screen is a switch, as recommended.

## What T232 needs to change

[[T232 Stroke times and session mode]] is the draw side of C2. C1 and C3 do not need it. Its draft
is from 2026-12-19, before PDFs, pages without limit and drawings on disk. To be amended in
[[T273 Study and exam feedback and plan]] if C2 is accepted:

| Draft of T232 | Change | Why |
|---------------|--------|-----|
| draw returns a result to the caller on exit | The study tool lends draw an address to write to, and draw writes at each page change and when it is paused | An app opened in split screen cannot return a result, and draw stays open for the whole block |
| Opened for one question | A message for each question while draw is open: *go to this question*, handled when the pen is up | A session has many questions |
| Background as a PNG, later a PDF page | A PDF opened as today, or a blank page headed with the reference | [[T254 Solve a list in PDF]] did the PDF; a printed book has no image |
| Output paths | Addresses with a grant, never paths | The files of draw are where other apps cannot reach. [A grant lasts until the activity that received it is finished](https://developer.android.com/guide/topics/providers/content-provider-basics), so each message brings a new one |
| Times are an optional field, old files unchanged | Also: version 3 of the document, written only when there are times, and only in a session | The reader takes fields by position, and an older build refuses what it does not know |
| — | Say what happens to erased strokes | Their times go with them, so the time spent writing would come out too short |
| One task | Two: stroke times (core, any system) and the link (Android) | They are useful apart, and the times should come first: strokes made without them stay without |
| Depends on T228, T229 | The link also depends on [[T264 Open and receive files from other apps]] | Both receive an intent, with draw closed or open; it should be built once |

The command-line flags for the desktop stay: they are how the link is tested without a tablet.

## Feedback

### Round 1 — 2026-12-24

- **Status** — settled (the owner tried the prototype and said that it makes sense, 2026-12-24).
- **Tried** — `study-and-exam-prototype.html` at `30d6743`. Device and window sizes were not said.

#### Flows

The owner judged the whole at once, *"parece fazer sentido a proposta"*, and confirmed having tried
it. No flow was marked by itself, and there are no notes.

| Flow | Concept | Verdict | Note |
|------|---------|---------|------|
| F1 to F13 | C1 and C2 | makes sense, as a whole | none |

#### Decisions tried as switches

The owner chose no option by name. What the prototype shows first is **taken as the starting point,
not as an answer**, and may change with use.

| Decision | Options | Starting point |
|----------|---------|----------------|
| Part of the screen for the tool | a third, half | a third |
| Marking a guess | before the letter, after, holding | before the letter |
| C2: draw turns the page | by itself, asks | open: decided with C2 |
| C2: paper | a page per question, one long page | open: decided with C2 |
| Exam: marking | numbers and letters, all the rows | numbers and letters |
| Mathematics: end of the limit | changes colour, warns on screen | changes colour |
| Streak | days with rest days, weeks | days with rest days |
| First screen | the owner chooses, prepared block | the owner chooses |
| Reminder of a review | none, calendar, notification | none |

#### What changes

Nothing. No flow was refused.

#### Next

Settled: no other round.

## How the ideas are scored

- **Value** 1–5 for the person using the feature.
- **Cost** = size (S 1, M 2, L 4) + risk to the project's goal (low 0, medium 1, high 2).
- **Score** = value ÷ cost.

## Ranking

Verdicts of the owner on 2026-12-24, after trying the prototype. **Nothing is built before some real
sessions with OMR Master**: if nothing is missed in it, the new tool is not built. The score is not the
order of the build: S1 comes first, because everything else needs it.

| # | Idea | Value | Size | Risk | Cost | Score | Verdict |
|---|------|-------|------|------|------|-------|---------|
| 1 | S2 Correction in sequence, with reasons | 5 | S | low | 1 | 5.00 | accepted |
| 2 | S3 One open record per session | 5 | S | low | 1 | 5.00 | accepted |
| 3 | S4 Mathematics in the same sheet | 4 | S | low | 1 | 4.00 | accepted |
| 4 | N1 Three numbers and the hours | 4 | S | low | 1 | 4.00 | accepted |
| 5 | N3 Weekly report by AI on the computer | 3 | S | low | 1 | 3.00 | later |
| 6 | S1 Session and answer sheet | 5 | M | low | 2 | 2.50 | accepted |
| 7 | R1 Review queue of 7, 21 and 60 days | 5 | M | low | 2 | 2.50 | accepted |
| 8 | S5 Records to the computer through a folder | 4 | S | medium | 2 | 2.00 | accepted |
| 9 | N4 Reminders in the calendar | 2 | S | low | 1 | 2.00 | later |
| 10 | N2 Streak that forgives | 3 | S | medium | 2 | 1.50 | accepted |
| 11 | E1 Mock exam | 4 | M | medium | 3 | 1.33 | accepted |
| 12 | R2 Map of a source | 4 | M | medium | 3 | 1.33 | later |
| 13 | D1 draw follows the question | 4 | M | medium | 3 | 1.33 | later |
| 14 | D2 Times of the strokes | 3 | M | medium | 3 | 1.00 | later |
| 15 | D3 The working beside the result | 3 | M | medium | 3 | 1.00 | later |
| 16 | S6 Floating sheet over draw | 2 | M | high | 4 | 0.50 | rejected |

## Recommended short list

**S1, S2, S3, S4 and S5**: the first cut of C1, which is the smallest version that the brief asks
for. R1 comes right after, since without it the tool is only a better answer sheet.

## Decisions for the owner

Answered on 2026-12-24: *"as decisões propostas parecem fazer sentido"*. So the three
recommendations hold. For 3, the new tool gets a repository of its own, beside this one.

1. **Which concepts go to the prototype?** Recommended: C1 and C2 in full, and the first screen of
   C3 as a switch.
2. **Use OMR Master until the first cut exists?** Recommended: yes, for some real sessions. It costs
   nothing and tests the main bet, one tap per question, before anything is built. What is missed in
   it becomes the specification. If nothing is missed, the new tool is not worth building.
3. **Where does the new tool live?** Recommended: a repository of its own, so that draw stays small
   and the study may stay private. Its tasks would be planned there, and only D1 to D3 here.

## Questions for the prototypes

From the open questions of the brief and from the concepts. In the prototype: 1 is the switch of
concept; 2, 3, 6, 7, 9, 10 and 11 are switches; 4 is flow F3, 5 is F8 and 8 is F1.

1. Do two apps side by side feel like one? Compare C1 with C2.
2. Which split: a third or half of the screen for the tool? And in portrait?
3. *Guess*: before the letter, after it, or by holding the letter?
4. A wrong letter tapped by mistake: how does the owner go back, when the next question has started?
5. The key typed with one row out of step: is it seen in time, and how is it corrected?
6. Exam: is the grid of all questions enough for free order? Is the last hour shown differently?
7. Streak: does it count days or weeks, and how does it show a day of illness or rest?
8. First use, with nothing recorded: what does the first screen say?
9. Is the card with a prepared block welcome, or in the way?
10. Reminders: calendar, notification or none?
11. Mathematics at the time limit: does it ring, or only change colour?

The clean copy of the written part and its average time, the printed PDF of the question site and
the rules of a mathematics mock exam cannot be answered by a prototype. The owner has to try the
first two for real, and the last one waits.

## Ideas

Ideas S, E, R and N are in the new tool and cost draw nothing: no change to start-up, frame time,
binary, format or dependencies. Only D1 to D3 change draw.

## Recording

### S1 Session and answer sheet

- **Value** — 5. It is the main need: recording without effort.
- **Problem** — Writing answers and times by hand is tiresome.
- **In use** — Choose subject, source and first question. Then one tap per question: a letter,
  *guess* with a letter, or *skip*. The clock and the number go on by themselves; *pause* outside an
  exam. The last tap can be undone.
- **Size** — M: two screens, the clock and coming back paused after a crash.
- **Risk** — low: other apps show that it works.
- **Extends** — Nothing in draw.

### S2 Correction in sequence, with reasons

- **Value** — 5. It turns answers into something to learn from.
- **Problem** — Checking one by one, and errors without a cause.
- **In use** — Type `BDACC…`; each letter lands on its question, and a tap corrects one. For each
  wrong answer, one of five reasons. For a site, tap right or wrong.
- **Size** — S. **Risk** — low.

### S3 One open record per session

- **Value** — 5. The review, the numbers and AI all come from it.
- **Problem** — Existing apps keep the results inside, or give a PDF.
- **In use** — Nothing to do: one text file per session, a line at each tap.
- **Size** — S. **Risk** — low, if the format has a version from the first day.

### S4 Mathematics in the same sheet

- **Value** — 4. One tool for the two kinds of study.
- **Problem** — No app found keeps a history by topic of both.
- **In use** — Instead of letters: *solved*, *with a hint*, *stuck*. A time limit per question. The
  owner judges at the correction.
- **Size** — S, on top of S1. **Risk** — low.

### S5 Records to the computer through a folder

- **Value** — 4. The analysis is on the computer.
- **Problem** — Files stuck in the tablet.
- **In use** — Choose the folder once. If Drive cannot be chosen, a synchronising app or *Share*.
- **Size** — S. **Risk** — medium: it depends on what Drive allows, to be confirmed first.

### S6 Floating sheet over draw

- **Value** — 2. draw keeps the whole screen.
- **Problem** — Split screen takes a third of the width from the working.
- **In use** — A small panel over draw, moved with a finger.
- **Size** — M. **Risk** — high: it needs a special permission, covers the working, and catches the
  hand while writing. Split screen needs none of it.

## Exam

### E1 Mock exam

- **Value** — 4. A must have, but with no real case yet.
- **Problem** — An exam on paper has no silent record of the time of each question, and its errors
  do not reach the review.
- **In use** — Total time and number of questions; a grid in free order; countdown without pause;
  locks at zero. The time of the end is saved, so closing the app does not stop the clock.
- **Size** — M. **Risk** — medium: its rules are a supposition until the owner does one.

## Review

### R1 Review queue of 7, 21 and 60 days

- **Value** — 5. It is what makes the record worth keeping.
- **Problem** — Knowing what to do again without going through old notes.
- **In use** — Wrong, guessed, slow or with a hint: it comes back after 7, 21 and 60 days, and from 7
  again if wrong. Shown by reference, and never with the old letter.
- **Size** — M. **Risk** — low. The letter may be remembered: the record says that it is a review, so
  the numbers can leave it out.

### R2 Map of a source

- **Value** — 4. Points to questions not done yet of a weak topic.
- **Problem** — A book has too many questions per topic to do them all.
- **In use** — Ranges by topic, written once on the computer: *Factoring: p. 30–38, 1 to 42*.
- **Size** — M. **Risk** — medium: nobody likes filling it in. Ranges are enough to begin with.

## Numbers and habit

### N1 Three numbers and the hours

- **Value** — 4. **Problem** — Knowing where marks and time are lost.
- **In use** — Right answers by topic, time against the target, hours per week by subject. The
  target is the exam time divided by the questions, with a weight per subject if the owner sets one.
- **Size** — S, from the records. **Risk** — low.

### N2 Streak that forgives

- **Value** — 3. The owner finds it important; its form is open.
- **Problem** — Keeping the habit.
- **In use** — Two forms to compare: days in a row with rest days that do not break it, or weeks that
  reached a number of sessions.
- **Size** — S. **Risk** — medium: if it punishes illness, it becomes a reason to stop.

### N3 Weekly report by AI on the computer

- **Value** — 3. **Problem** — Seeing the pattern behind the numbers.
- **In use** — A ready prompt that points to the folder. Results only, never the text of questions
  from the site.
- **Size** — S. **Risk** — low: it is run by the owner, when they want.

### N4 Reminders in the calendar

- **Value** — 2. **Problem** — Forgetting a review.
- **In use** — One calendar event per day with something due.
- **Size** — S. **Risk** — low.

## Integration with draw

### D1 draw follows the question

- **Value** — 4. It answers "everything in one place".
- **Problem** — Two apps that do not know each other.
- **In use** — draw opens beside the tool and turns to the page of each question.
- **Size** — M: receive a message with draw closed or open, find or make the page.
- **Cost** — Start-up: none when opened normally. Frame time: one page change. Binary: small.
- **Risk** — medium: the two may disagree after Android closes one.
- **Extends** — [[PDF lists]].
- **Dependency** — None. The new entry for other apps needs an ADR.
- **Budgets** — None at risk.

### D2 Times of the strokes

- **Value** — 3. Separates thinking from writing.
- **Problem** — A slow question may be slow to understand or slow to write.
- **In use** — Nothing to do: recorded in the drawings of a session.
- **Size** — M: model, format and tests.
- **Cost** — Start-up: none. Frame time: none. Binary: small. Two numbers more per stroke in the file.
- **Risk** — medium: the format is a promise kept for ever.
- **Extends** — The document file ([[ADR-T108-1 The draw file format and its promise]]).
- **Dependency** — None. Version 3 of the format needs an ADR.
- **Budgets** — None at risk.

### D3 The working beside the result

- **Value** — 3. The reason of an error is easier to see while looking at it.
- **Problem** — Old solutions are found by date, or not at all.
- **In use** — At the correction, and after answering a review, the picture of the page.
- **Size** — M: draw writes a picture of the page to the address lent by the tool.
- **Cost** — Start-up: none. Frame time: a picture is made when the page changes, so not while the
  pen is down. Binary: none.
- **Risk** — medium: pictures take room in the synchronised folder.
- **Extends** — [[T243 Whole-page image]].
- **Dependency** — D1.
- **Budgets** — Making the picture must not delay the next page; to be measured.

## Tasks

The tasks of the new tool are planned in its own repository, beside this one, as decided. Each
accepted idea has its own there:

| Idea | Tasks there | Cut |
|------|-------------|-----|
| — | E00 sessions with OMR Master, **by the owner, before anything else**; E01 the empty app | first |
| S5 | E02 the folder and Drive, checked on the tablet | first |
| S3 | E03 the record | first |
| S1 | E04 the rules of a session, E05 its screens | first |
| S4 | E06 mathematics | first |
| S2 | E07 correction and reasons | first |
| R1 | E08 review queue | second |
| N1, N2 | E09 numbers and hours, E10 streak | second |
| E1 | E11 mock exam | second |

Here, only [[T232 Stroke times and session mode]] concerns it. It was amended for D1, D2 and D3, which
are for later: it waits until the first two cuts are in use. R2, N3 and N4 have no task yet.

## Left out

- **Reading the question site or its app** — its terms forbid it.
- **Reading a printed key with the camera** — OMR Master does it. Typing the letters is quick and
  works without a network.
- **Marking a mathematics solution by AI on the tablet** — the brief puts AI on the computer, after
  the study.
- **Making the study part of draw** — decided in the brief.
