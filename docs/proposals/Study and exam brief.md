---
title: Study and exam brief
task: "[[T269 Study and exam interview]]"
date: 2026-12-24
status: interview
tags: [proposal, study]
---

# Study and exam brief

What a new study tool, and its integration with draw, must have, taken from the owner in an
interview. It describes needs, not solutions; those come in [[T271 Study and exam proposal]].

This repository is public. The brief leaves out the owner's personal goals, dates and notes.

A topic marked *not asked yet* is where the interview goes on.

## What the feature is

A tool to support study: solving questions, not writing them. The questions come ready-made,
in PDF or in a printed book. draw stays the place to write by hand, and gives the minimum
needed to integrate.

## Answers by topic

### 1. Who and what for

- One tool for two kinds of study: mathematics with written solutions, solved without exam
  pressure, and exams of multiple-choice questions.
- *Assumed, to confirm at the end:* used by the owner alone, no accounts, no sharing;
  simulating an exam serves the multiple-choice exams, not the written mathematics.

### 2. Today

- Questions were solved on paper and in a handwriting app. What hurts is going back and forth,
  mostly for organisation and time. The owner wants everything in one place.
- Time per question was written down by hand, which was tiresome.
- A time is read against a target: the time of the exam divided by the number of questions,
  with weights when the difficulty varies a lot.
- Notes are kept in Obsidian, for its links between notes. It stays the place for notes.

### 3. Questions

- They come in PDF, in printed books and on a question site the owner subscribes to.
- For a printed book, only the reference is kept (book, page, number), with the answer, the
  time and the result. No photo of the question. *Assumed:* the same for a question site.
- Books mix two kinds of question: teaching ones, and a larger set to challenge oneself, which
  has only the letter of the answer.
- Not every question of a topic is done. Which ones, and when, should follow spaced repetition.

*Still to settle:* where the working is written with a printed book.

### 4. Solving

- Recording a question must be practical: for multiple choice, one tap on the letter chosen, and
  the next question starts. The time and the question number go on by themselves.
- The subject and the book are chosen once, at the start of a session.
- An answer can be marked as a **guess**, so that a lucky hit still comes back for review.
- The reason for an error is asked only at correction, and only for wrong answers.
- When stuck on multiple choice: try for a while, then skip and come back.
- When stuck on mathematics: go on up to a time limit, then ask for a hint.

### 5. Exam

The owner has not done a full mock exam yet, so this topic is a supposition for the prototypes
to test.

- The whole time of the exam, counting down. **No pause.** Anything that happened meanwhile is
  written by the owner in the analysis afterwards.
- Free order: skip, come back, change an answer.
- Answer key and hints are locked until the end. The time of each question is measured
  silently and shown only afterwards.
- At the end of the time the exam closes, and what is missing stays blank.
- If the tool closes or the battery dies, the exam goes on from where it was, and the clock
  did not stop.
- An exam can have a written part. Its mark is given by the owner and counts beside the mark
  of the multiple-choice part.
- The time to fill the answer sheet and to make the clean copy of the written part is taken off
  the exam time, from an average, instead of being simulated.

In practice outside an exam: time per question counting up and visible, pause allowed, key and
hints at the correction of the block; after a crash it comes back paused.

### 6. Correction

- Question site: it corrects by itself; the owner only marks right or wrong.
- Book with only the letters of the key: at the end of the block the owner types the letters in
  sequence, and the tool compares.
- PDF whose key is already in a catalog: corrected by the tool.
- Written mathematics: the owner judges, and AI helps later, on the computer.
- Reasons for an error, one short list: missing basics, trick of the question, misread, wrong
  calculation, ran out of time.

### 7. After

- The results must be in a format that AI tools can read easily, to judge performance as a
  whole, with the time of each question.
- The owner wants to see how long was really spent studying.
- Spaced repetition: the tool keeps track of what was done and shows what to review first.
- A wrong question comes back, **and** the review leans towards the topics with more errors,
  bringing other questions of them. So each question needs a topic. To watch: a repeated
  multiple-choice question can be answered from memory of the letter.

- A question comes back after 7, 21 and 60 days, and starts again from 7 if it is wrong. What
  enters the queue: wrong, guessed, slow, or solved with a hint.
- Three numbers are shown: right answers by topic, time per question against the target, and
  hours studied per week by subject. No daily streak and no pressure to keep one.
- The tool shows the reviews that are due and the weak topics; the owner chooses. The weekly
  plan stays in Obsidian.

### 8. Devices

- Tablet for solving, recording and mock exams; computer for the analysis with AI.
- The question site is opened on the computer. It also has a tablet app.
- The owner asked whether the questions and answers of the site can be exported, or read by an
  overlay. Checked on 2026-12-24, from public pages only:
  - Its help posts (about 2021) say that a set of questions can be printed to PDF. No export of
    the answers or of the performance was found.
  - Its terms forbid automated access to the material, and copying it without consent. So the
    tool must not read the site or its app by itself.
  - On Android an overlay can draw over another app, but the app under it can hide overlays.
    Reading the content of another app needs an accessibility service. Side by side in split
    screen needs neither.

- Everything on the tablet works without a network.
- Data moves between tablet and computer through a folder synchronised with Google Drive.

### 9. Limits

- Never show the answer before the owner tries.
- Never send the owner's notes to the internet without being asked.
- Never interrupt with notifications.
- AI is wanted, on the computer, after the study. *Assumed, to confirm at the end:* for
  questions of the site it gets the results only, not the text of the questions.

### 10. Success

*Not asked yet.*

## Must have

- Recording a question is practical: one tap for a multiple-choice answer, with a way to mark a
  guess. *Case:* keeping records by hand was tiresome.
- One tool for both kinds of study. *Case:* the owner does both and wants one place instead of
  going back and forth.
- Time spent on each question, measured without writing it down. *Case:* noting the times by
  hand while solving.
- Work with printed books and question sites, not only PDFs. *Case:* a printed book and a
  question site are in use now.
- Track what was done and show what to review first, by spaced repetition, leaning towards the
  topics with more errors. *Case:* a book has
  too many questions per topic to do them all.
- Results, with the time of each question, in a format that AI tools can read. *Case:* the
  owner already analyses the times with a tool of their own, and uses AI to judge the results.
- A time limit for each mathematics question. *Case:* the owner already plans study sessions with
  one.
- Correct a block quickly by typing the key in sequence, with a reason for each error. *Case:*
  the book in use has only the letters in its key.
- Work without a network on the tablet, and pass the data to the computer through a synchronised
  folder. *Case:* study sheets already travel through Google Drive.
- A mock exam with the rules of topic 5. *Case:* none yet; the owner has not done a full one.
- Total time really spent studying. *Case:* the
  owner wants to know the real hours, by week and subject.

## Nice to have

- Making the clean copy of the written part in the tool (see *Open questions*).

## Not wanted

- Showing the answer before an attempt, notifications, or sending notes to the internet
  without being asked.
- Accounts and sharing.
- Daily streaks.
- Writing questions in the tool.
- Replacing Obsidian for notes.
- Reading the question site or its app automatically: its terms forbid it.

## Stories

*To fill.*

## Conflicts with today's rules

*To fill.*

## Open questions

- **A separate application or a part of draw?** The owner leans to a separate application, run
  together with draw, with draw giving only the minimum needed to integrate
  ([[T232 Stroke times and session mode]] is close to this). To weigh against the wish for one
  place: two applications can bring the back and forth again. For
  [[T271 Study and exam proposal]] to compare.
- **Where is the clean copy of the written part made?** In the tool, or on paper with a pen, to
  practise the mistakes that ink does not forgive. The owner is undecided.
- **How long do the answer sheet and the clean copy take?** The average to take off the exam
  time has to be measured once.
- **Does the PDF printed by the question site carry the key and the number of each question?**
  The owner can check it with an account.
