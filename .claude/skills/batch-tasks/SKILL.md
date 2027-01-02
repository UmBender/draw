---
name: batch-tasks
description: Plan a list of tasks from docs/tasks with the owner, then run them unattended (e.g. overnight), one sandboxed Claude Code session at a time, surviving usage limits, network loss, crashes and reboots; each finished task is checked by an independent evaluator. Use when asked to plan, run, resume or report a batch of tasks, or to "implement these tasks while I sleep".
argument-hint: plan <IDs…> | run | status | report | triage
---

# batch-tasks

`batch.sh` runs the tasks of `.batch/queue` in order, each in fresh sessions
that continue from git. Its header lists every option. The runner is the one
of the popis repository with Rust defaults; fix a bug in both.

## How a task ends

1. Sessions follow `implement-task`, one phase each (steps 1-4, then 5-7),
   inside `sandbox.sh`: the repository is writable, the rest read-only, no
   credentials, cargo offline.
2. On `review`, the runner runs `scripts/check.sh` itself, refuses a new
   `#[ignore]`, and restores any git ref the session should not have moved.
3. A fresh session on another model (`evaluator.md`) judges every `AC-n` by
   running things. It can send the task back twice, only with a command and
   what it printed. After that the task ends in `review` as `CONTESTED`.
4. Every session, gate, evaluation and end is a line of
   `.batch/events.jsonl`, with the commit, the result and the seconds.

Tasks stop in `review`. Merging is the integrator's job
(`docs/process/Parallel Execution.md`).

## Plan

With the owner present: read the notes, ask every open decision at once, check
that no note has more than 7 criteria, and write `.batch/plan.md` from
`plan.template.md`, `.batch/queue`, `.batch/settings.json` from
`settings.template.json` and `.batch/requires` (one program per line).

Queue lines: `<ID> <main|after:ID> [model=] [effort=] [impl=model/effort]
[verify=full] [eval=off]`. Use `eval=off` only for mechanical tasks that
another gate proves.

## Run

```sh
.claude/skills/batch-tasks/batch.sh check
tmux new -d -s batch '.claude/skills/batch-tasks/batch.sh run'
```

`stop` ends after the current task; running again continues. On the owner's
16 GB desktop, `BATCH_MEMORY_MAX` caps the whole batch and `DRAW_GATE_JOBS`
and `DRAW_GATE_THREADS` set the parallelism of the gates.

## After

`batch.sh report` and `cost`. For a blocked task, read
`.batch/logs/<ID>-*`, fix the cause, then `batch.sh unblock <ID>`. For a
`CONTESTED` one, read the verdict and decide with the owner.

Tests: `python3 -m unittest discover -s .claude/skills/batch-tasks/tests`.
