---
tags: [process]
---

# Agent Audit

`scripts/agent-audit.py` measures where the tokens of agent sessions go
([[T223 Audit what agent sessions read]]). Run it before changing notes,
skills, the code style or the quality gates to make agent runs cheaper,
and again after, to compare.

## Running it

```sh
scripts/agent-audit.py --batch-only               # sessions of the batch runner and agy
scripts/agent-audit.py --task T214 --task T218    # some tasks only
scripts/agent-audit.py --since 2026-12-15 --top 40
```

It reads, and never changes:

- Claude Code transcripts in `~/.claude/projects/<repo path>/*.jsonl`, with
  their subagents in `<session>/subagents/`;
- the batch runner's results `.batch/logs/<ID>-<n>.json` (task, run, cost)
  and agy logs `.batch/logs/<ID>-<n>.jsonl`, also under
  `.batch/archive-*/logs/`.

It writes `events.csv`, `sessions.csv` and `report.md` to `.batch/audit/`
(git-ignored), or to `--out`. `--repo` and `--project` point it at another
repository and transcript folder.

## Reading the numbers

- **Context** — what one API call sends: system prompt, tools, `CLAUDE.md`,
  the skill, and the conversation so far.
- **Re-sent** — the sum of the context over every call of a session. Every
  call sends the whole context again, mostly as cache reads, so this is
  what usage grows with: more calls *and* a bigger context both cost.
- **Fixed overhead** — the context of a session's first call. Every call
  re-sends at least this much, so it is multiplied by the number of calls.
- **Added** — how much one tool result made the context grow: the growth
  from its call to the next, minus that call's output, shared among the
  call's results by size. It is measured, not estimated; `chars/4` beside
  it is the result's own size, for results the context does not show
  (agy, the last call of a session).
- **Re-reads** — extra reads of a file in the same session. **Whole** —
  reads without a line range.
- **Reason** — a shell call's description, otherwise the last thing the
  agent wrote before the call. Thinking is not kept in transcripts.

## What to look for

- A large fixed overhead times many calls: trim what every session loads,
  or do more per call.
- The same file read in many sessions (the plan, the task note, the
  workflow): put what is needed where the session already looks, or make
  it shorter.
- Re-reads and whole-file reads of large files: the agent did not know
  where to look; an index, a map in the task note or smaller files help.
- Repeated searches and orientation commands (`git log`, `git status`) at
  the start of each session: the prompt can say where things stand.

## Limits

- agy logs have no token usage: only sizes in characters.
- A shell line is classified by its first command.
- Costs are the runner's totals; the script holds no price table.
