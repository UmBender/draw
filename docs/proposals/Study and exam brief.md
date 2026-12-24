---
title: Study and exam brief
task: "[[T269 Study and exam interview]]"
date: 2026-12-24
status: confirmed
tags: [proposal, study]
---

# Study and exam brief

What a new study tool, and its integration with draw, must have, taken from the owner in an
interview. It describes needs, not solutions; those come in [[T271 Study and exam proposal]].

This repository is public. The brief leaves out the owner's personal goals, dates and notes.

Confirmed by the owner on 2026-12-24, with corrections that are already in the text.

## What the feature is

A tool to support study: solving questions, not writing them. The questions come ready-made,
in PDF or in a printed book. draw stays the place to write by hand, and gives the minimum
needed to integrate.

## Answers by topic

### 1. Who and what for

- One tool for two kinds of study: mathematics with written solutions, solved without exam
  pressure, and exams of multiple-choice questions.
- Used by the owner alone: no accounts, no sharing.
- Mock exams are for the multiple-choice exams first. The owner means to do mock exams of
  mathematics too, later.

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
  time and the result. No photo of the question. The same for a question site.
- Books mix two kinds of question: teaching ones, and a larger set to challenge oneself, which
  has only the letter of the answer.
- Not every question of a topic is done. Which ones, and when, should follow spaced repetition.

- The working is written by hand in draw, also when the question is in a printed book.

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
  hours studied per week by subject.
- Something like the streak of Duolingo, to keep the habit. The owner finds it important; its
  form is open.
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
- AI is wanted, on the computer, after the study. For questions of the site it gets the results only, not the text of the questions.

### 10. Success

The smallest version worth using next week:

- start a session by choosing the subject and the source (book, site or PDF);
- one tap per question: a letter, *guess* or *skip*, with the time counted by itself;
- at the end, type the key and give the reason of each error;
- save everything in a file that AI can read.

Later: spaced repetition, mock exams, mathematics with a time limit, integration with draw.
Since everything is recorded from the first day, the review starts with a history.

It works if, after two weeks of use:

- every session of questions was recorded, with no notes kept elsewhere;
- recording took one tap per question;
- the numbers changed at least one decision about what to study.

If the first one fails, the tool failed.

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
- Something like the streak of Duolingo. *Case:* the owner names Duolingo as the model; no case
  from their own study yet.
- The working written in draw for every source. *Case:* the owner prefers it to paper, also with
  the printed book in use.
- Total time really spent studying. *Case:* the
  owner wants to know the real hours, by week and subject.

## Nice to have

- Making the clean copy of the written part in the tool (see *Open questions*).
- Mock exams of written mathematics, later.
- Reminders, perhaps by exporting to a calendar (see *Open questions*).

## Not wanted

- Showing the answer before an attempt, or sending notes to the internet without being asked.
- Accounts and sharing.
- Writing questions in the tool.
- Replacing Obsidian for notes.
- Reading the question site or its app automatically: its terms forbid it.

## Stories

### Solving a list from a printed book

1. The owner opens the tool and draw on the tablet, beside the book. It shows the reviews that are due
   and the weak topics. They choose to do new questions.
2. They choose the subject, the book and the topic, and the number of the first question.
3. They solve question 1, with the working in draw, and tap the letter. The time is kept and question 2 starts.
4. Question 4 is hard. After a while they tap *skip*. In question 7 they are not sure: they tap
   the letter and mark *guess*.
5. The last question is done, so the tool goes back to question 4, and its time goes on from
   where it was.
6. They end the block, open the key of the book and type the letters in sequence. The tool
   shows what was right and wrong, and the time of each question against the target.
7. For each of the two wrong answers they tap a reason. The wrong ones and the guess enter the
   review queue.
8. They close the tool. The session is in the synchronised folder, ready for the computer.

### Doing a mock exam

1. The owner prints a set of questions from the site to PDF and puts it on the tablet.
2. They start a mock exam: the total time and the number of questions. The tool takes off the
   average time for the answer sheet and for the clean copy, and shows what is left.
3. The clock counts down and cannot be paused. They answer in any order, skip, come back and
   change answers. The working is written by hand in draw. No key, no hint, no time per question.
4. Somebody calls them for five minutes. The clock goes on.
5. They write the written part. The time ends and the exam closes; two questions stay blank.
6. They type the key and give their own mark to the written part. The tool shows both marks, the
   time of each question and the right answers by topic.
7. In the analysis they note the interruption, and give the reasons of the errors.

### Reviewing the errors

1. The owner opens the tool. Nine questions are due, and one topic stands out as the weakest.
2. They start the review. A question that was wrong 7 days ago comes back, by its reference:
   book, page and number. They open the book and solve it.
3. It is right this time, so it comes back in 21 days. The next one is wrong again: it starts
   again from 7.
4. The tool then points to other questions of the weakest topic, not done yet.
5. Among the due ones is a mathematics question. They write the solution in draw. At the time
   limit they ask for a hint and finish it, so it stays in the queue.
6. On the computer, AI reads the results of the week and says where time and marks are lost. The
   owner decides to change next week's plan, in Obsidian.

## Conflicts with today's rules

| Rule | Conflict | Decision of the owner |
|------|----------|-----------------------|
| draw is a minimal scratch canvas, with no files to manage and few features ([[Home]]) | Sessions, statistics and review need files and many screens | The study lives entirely in the new tool. draw only learns to open at the right question and to give back the drawing with the times of the strokes |
| No new crate without an ADR ([[ADR-0014 Minimal dependencies and no unsafe]]) | None expected: PDF pages and the network folder are not draw's job here | Kept |
| The file format promise ([[ADR-T108-1 The draw file format and its promise]]) | Stroke times are a new optional field | Kept: old files do not change ([[T232 Stroke times and session mode]]) |
| The redraw budgets ([[ADR-T24-5 Redraw budgets]]) | None: the clock is in the new tool, not in draw | Kept |

## Open questions

- **How do the two applications feel like one?** The study lives in a new tool, next to draw.
  Two applications can bring the back and forth again. For [[T271 Study and exam proposal]] to
  compare.
- **Where is the clean copy of the written part made?** In the tool, or on paper with a pen, to
  practise the mistakes that ink does not forgive. The owner is undecided.
- **How long do the answer sheet and the clean copy take?** The average to take off the exam
  time has to be measured once.
- **Does the PDF printed by the question site carry the key and the number of each question?**
  The owner can check it with an account.
- **What does the streak count, and what happens on a day without study?** Illness and rest must
  not make it a reason to stop.
- **Reminders:** notifications of the tool, an export to the calendar, or none. The owner leans to
  the calendar.
- **How does the first version live with draw before the integration exists?** The working goes
  in draw from the start, and opening draw at the right question comes later.
- **What is a mock exam of written mathematics?** Its rules were not discussed; topic 5 is about
  multiple choice.
