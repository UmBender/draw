---
tags: [process]
---

# Proposal Pipeline

How an idea of the owner becomes tasks that are ready to build, when the feature has no model
to copy. [[Workflow]] starts where this ends. For a list of separate ideas, `templates/Proposal.md`
alone is enough.

It comes from work already done: [[T226 Tablet interaction proposal]], the tablet flows
([[T237 Tablet flow survey]], [[T238 Tablet flow prototype]], [[T239 Plan the tablet flow tasks]])
and [[T269 Study and exam interview]].

## Stages

All files are in `docs/proposals/`, except the tasks. *Agent* is whoever does the task;
**Owner** marks the stages that wait for the owner's answer.

| # | Stage | Input | Output | Who acts | Go on when |
|---|-------|-------|--------|----------|------------|
| 1 | Interview | The idea, in the owner's words | `<Feature> brief.md`, *Answers by topic* | Agent asks, **Owner** answers | Every topic has an answer or an open question |
| 2 | Brief | The answers | The same file, complete | Agent writes, **Owner** confirms | The owner confirmed it: `status: confirmed` |
| 3 | Research | The brief | `<Feature> proposal.md`, *Survey* | Agent | Each story was compared with what exists, with sources and dates |
| 4 | Concepts | Brief, survey | The same file, *Concepts* | Agent | Two or three concepts tell every story, and one is the smallest worth using |
| 5 | Proposal | The concepts | The same file, complete: coverage, ranking, recommendation, questions | Agent writes, **Owner** chooses | The owner said which concepts to prototype |
| 6 | Prototypes | The chosen concepts, the questions | `<feature>-*.html` | Agent | Every flow passed the check by script |
| 7 | Feedback | The prototypes, tried by the owner | *Feedback* in the proposal, one round at a time | **Owner** tries, agent records and changes | The owner said that it is settled |
| 8 | Verdicts | The last round | *Verdict* column and decisions, filled in | **Owner** decides, agent records | Nothing is `pending`: `status: decided` |
| 9 | Tasks | The accepted ideas | `docs/tasks/Txx *.md` | Agent | Every accepted idea has its tasks |

Usually four tasks: stages 1–2, 3–5, 6 and 7–9.

Templates: `templates/Brief.md`, `templates/Proposal.md`, `templates/Concept.md` (one per
concept, inside the proposal) and `templates/Feedback round.md` (one per round, also inside it).

## Where the owner decides

Stages 1, 2, 5, 7 and 8. **Nothing goes past them without an answer**: silence is not a yes, and
a recommendation is not a decision. The agent stops, says what it is waiting for and writes that
in the task's log. These stages never go in an unattended batch.

An answer is written with its date, in the owner's words where the wording matters. *I don't
know* is an answer: it becomes an open question for the prototypes.

## Interview

- One topic at a time, one to three questions per turn, each with a recommended answer and what
  changes if it is another. Look in the code and the notes before asking.
- Ask for the last real case. A need without one is kept, but the brief says so: it is a
  supposition for the prototypes to test.
- Point out contradictions, also with the rules of draw.
- Needs only, no solutions.
- This repository is public: leave out personal goals, dates and notes.

## Prototypes

- **One HTML file**, no build step, no network request; it opens from `file://`. Concepts are
  compared in one file with a switch, or in one file each. Either way they have the same finish,
  so that the idea is judged and not the polish.
- **Sample data is marked** as such, and so are stand-ins for screens of the system.
- **Real sizes and theme**: the window sizes of the target device, 48 dp targets, the colours of
  `crates/draw-core/src/theme.rs`.
- **Open decisions are switches**, so that the owner compares instead of imagining.
- **A list of flows**: every story of the brief and the awkward moments (first use, leaving in
  the middle, a mistake). Each flow has an id and opens directly.
- **Feedback on each flow**: *makes sense*, *does not*, and a note. It survives a reload, and is
  copied out as text in the form of `templates/Feedback round.md`. The text is also shown in a
  box to select, because a browser may refuse the clipboard.
- **Checked by script** in a browser: every flow in every size, no script error, nothing outside
  the screen, targets large enough. The result goes in the task's log.

## Going back

Feedback that breaks something sends the work back to the stage that made it:

| What the feedback says | Back to |
|------------------------|---------|
| A flow is awkward, but the concept holds | 6: change prototype and proposal, new round |
| The concept does not work | 4: mark it `dropped` with the reason, then change another or write a new one |
| A need is wrong or missing | 2: correct the brief with the date, the owner confirms that part, then check the coverage of every concept |
| None of it is worth building | 8: `rejected`, with the reason. It is a valid end |

After going back, every later stage is passed again, with its owner's answer. Dropped concepts
and old rounds are never deleted: they say why not. A task that needs a file it does not own
amends its note first ([[Workflow#Rules]]).

## Going on from the files

Every answer and every result is in a file and committed before the next topic or stage starts,
so a new session needs no memory of the last one. To find the stage, take the first line that is
true:

1. No brief, or it is not `confirmed`: stage 1 or 2. Topics without an answer come first.
2. No proposal, or it lacks *Survey*, *Concepts* or *Ranking*: stage 3, 4 or 5.
3. No answer on which concepts to prototype: stage 5, ask the owner.
4. A chosen concept has no prototype: stage 6.
5. The last feedback round is missing or not `settled`: stage 7.
6. The proposal is not `decided`: stage 8.
7. An accepted idea has no task: stage 9.

The task's log says the rest: what was tried, and what waits for the owner.
