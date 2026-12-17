---
id: T223
title: Audit what agent sessions read
status: done
wave: 96
branch: task/T223-audit-agent-sessions
depends_on: []
adrs: []
feature: ""
tutorial: ""
tags: [task, process, tooling, batch]
---

# T223 Audit what agent sessions read

## Goal

One command shows where the tokens of agent sessions go: which files were read or searched, what was looked for in each, why, how much context each result added, and what every session re-sent. It measures before anything in the notes, skills, code style or quality gates is changed to make batch runs cheaper or better.

## Known facts (2026-12-17)

Read from the files, and from a draft run of the script on the 62 batch sessions of 2026-12-15 and 2026-12-16:

- Claude Code keeps one transcript per session in `~/.claude/projects/-home-bender-repos-draw/<session>.jsonl`, subagents in `<session>/subagents/*.jsonl`. An `assistant` record holds `message.id`, `message.model`, `message.usage` and `tool_use` parts (`name`, `input`); one API message can span several records with the same `id` and usage. A `user` record holds `tool_result` parts and `toolUseResult` (`file.numLines`, `file.totalLines` for `Read`). An `attachment` record of type `instructions` lists the loaded `CLAUDE.md` files. Thinking is not kept.
- The batch runner (`.claude/skills/batch-tasks/batch.sh`) starts Claude sessions with `--session-id` and writes the result to `.batch/logs/<ID>-<n>.json` (`session_id`, `total_cost_usd`, `num_turns`); old batches move to `.batch/archive-<date>/logs/`. Batch transcripts have `entrypoint` `sdk-cli`, interactive ones `cli`.
- agy sessions write `.batch/logs/<ID>-<n>.jsonl`: an `init` event (`conversation_id`, `init.model`) and `step_update` events whose `tool_info` has `name`, `parameters` (`Path`, `StartLine`, `EndLine`, `CommandLine`…) and an `output` such as `24 lines, 1193 bytes` that describes the whole file. No token usage.
- The draft run: 30.5M tokens re-sent against 1.25M added by tool results; the first call of a session is about 25k tokens, and those 25k times the number of calls are 51% of everything re-sent; `.batch/plan.md` was read 64 times in 42 sessions; `git log --oneline` ran 67 times.
- Scripts are tested from Rust integration tests that run them (`tests/ci.rs` runs `scripts/check.sh`). `scripts/math_metrics.py` is the one Python script.

## Spec

Design:

- `scripts/agent-audit.py`, Python 3 standard library only, no network, read-only on its inputs.
- Options: `--since YYYY-MM-DD`, `--task <ID>` (repeatable), `--batch-only`, `--top N`, `--out DIR` (default `.batch/audit/`), and for tests `--project DIR` (transcripts, default derived from the repo path) and `--repo DIR` (repo root for `.batch/` and relative paths, default the script's parent).
- Tokens: the context of an API call is `input + cache_read + cache_creation`. *Re-sent* is the sum of the context over every call of a session. A tool result's *added* tokens are the growth of the context from its call to the next, minus that call's output, shared among the call's results by their size in characters. An image counts as a fixed size, not its base64. No prices: cost is the runner's `total_cost_usd`.
- Kinds: `read`, `search`, `list`, `edit`, `write`, `shell`, `skill`, `agent`, `other`. A shell line takes the kind of its first command; files are words that name existing files; grep patterns skip options and their values.
- Reason: a Bash call's `description`, else the last text the agent wrote before the call.
- Outputs: `events.csv`, `sessions.csv` and `report.md`, with the columns and sections of the draft (totals, fixed overhead, tool calls by kind, files ranked by tokens added with re-reads and whole-file reads, what was looked for in the costliest files, repeated searches, other shell commands, largest results, per task, per session).

Fixtures in `tests/files/agent-audit/`, hand-written so every number can be checked by hand:

- `repo/` — a stand-in repository root (`--repo`): `notes.md` (3 lines), `src/lib.rs`, and `.batch/logs/T900-1.json` (`session_id` `aaaa…`, `total_cost_usd` `0.5`) and `.batch/logs/T901-1.jsonl` (agy).
- `project/` — the transcript folder (`--project`): `aaaa….jsonl`, a batch session (`sdk-cli`) for T900 with a Read, a Grep, a shell `sed`, a shell `ls | grep`, a `git commit -m`, one API message split over two records, two parallel tool calls in one message, and one malformed line; `aaaa…/subagents/agent-1.jsonl` with one Read; `bbbb….jsonl`, an interactive session (`cli`) whose first prompt names T902 and that starts on a later day.

Each test copies the fixtures to a temporary folder, runs `python3 scripts/agent-audit.py --repo <tmp>/repo --project <tmp>/project --out <tmp>/out …`, and reads the CSV files and the report. The helper `audit(args) -> Option<Output>` returns `None`, and the test returns early after printing `python3 not found: skipping`, when `python3` cannot be started.

Acceptance criteria:

- **AC-1** — Every tool call becomes one row of `events.csv` with session, task, tool, kind, files and detail; a Read keeps its line range and the file's total lines. *Test:* `tests/agent_audit.rs` `each_tool_call_is_one_event`.
- **AC-2** — Usage is counted once per API message, and *added* is the context growth shared by result size; the numbers match hand-computed values for the fixture. *Test:* `added_tokens_follow_the_context_growth`.
- **AC-3** — A session gets its task, run and cost from the runner's `.json` when there is one, else the task from its first prompt. *Test:* `sessions_get_task_run_and_cost`.
- **AC-4** — Shell lines: `grep -n -A3 'x' f` is a search for `x` in `f`; `ls d | grep T1` is a listing; `sed -n 1,40p f` is a read of `f` with `1,40p`; `git commit -m "…"` records the commit message on the session. *Test:* `shell_lines_are_classified`.
- **AC-5** — Subagent calls are counted in their parent session and marked in the reason. *Test:* `subagents_count_in_their_parent`.
- **AC-6** — agy logs give events with the share of the file that was read, and no token figures. *Test:* `agy_logs_give_events`.
- **AC-7** — `--since`, `--task` and `--batch-only` filter sessions; no match exits `1` with a message. *Test:* `filters_select_sessions`.
- **AC-8** — `report.md` has every section, and re-reads and whole-file reads are counted per file. *Test:* `report_has_every_section`.
- **AC-9** — The script writes only to `--out`, and a malformed line in a transcript is skipped. *Test:* `inputs_are_untouched_and_bad_lines_skipped`.
- **AC-10** — The tests skip with a message when `python3` is missing. *Test:* the `audit` helper in `tests/agent_audit.rs`, used by every test above.

## Out of scope

- Changing notes, skills, the code style or the quality gates: that comes after reading the report.
- Prices per model, charts, a web page.
- Reading other projects' transcripts or sending data anywhere.

## Files owned

- `scripts/agent-audit.py`
- `tests/agent_audit.rs`
- `tests/files/agent-audit/`
- `tests/ci.rs` (`package_of_test_program` only: `python3` is on every runner)
- `docs/process/Agent Audit.md` (how to run it and read the report)
- this note

## Subtasks (one commit each)

- [x] spec — `docs(T223): specify the agent session audit` (on `main`)
- [x] tests — `test(T223): pin the agent session audit`
- [x] models — skipped: a standalone script with no types shared with the crates
- [x] behaviour — `feat(T223): audit what agent sessions read and cost`
- [x] quality — `chore(T223): pass clippy and the CI program list`
- [x] docs — `docs(T223): document the agent session audit`

## Log

- 2026-12-17 — written from the owner's request: before proposing changes to notes, skills, code style or quality gates, a simple tool to measure which files agents read, what they looked for, why, and what it cost. A working draft of `scripts/agent-audit.py` exists, uncommitted; the behaviour step starts from it once the tests are in.
- 2026-12-17 — spec step on `task/T223-audit-agent-sessions`: fixtures and the test helper settled. The draft is kept outside the tree until the behaviour step, so the tests commit stays red.
- 2026-12-17 — tests step: 9 tests in `tests/agent_audit.rs`, red because the script is missing. UNATTENDED CHOICE: the fixtures hold `@REPO@`, replaced by the copy's repository path, so absolute paths in transcripts resolve inside the temporary copy. AC-10 has no test of its own: every test goes through the `audit` helper that skips without `python3`.
- 2026-12-17 — models step skipped, as planned. Behaviour step: the draft with `--repo` (also the default for `--project` and `--out`); the 9 tests pass, and a run on the real batch sessions still gives 62 sessions and 2046 tool calls.
- 2026-12-17 — quality step: clippy wanted `#![allow(clippy::expect_used)]` (as in `tests/detach_cli.rs`) and merged match arms; `regression_T194_ci_test_jobs_install_every_test_program` needed `python3` in `package_of_test_program`, so `tests/ci.rs` was added to *Files owned* for that function. The helper now runs `python3 -c …` first and skips when it fails (a Windows installer stub), and the fixture path is JSON-escaped for Windows. `scripts/check.sh` green.
- 2026-12-17 — docs step: `docs/process/Agent Audit.md` explains how to run the script and read the report. No feature or tutorial note: the task has no `feature` and changes nothing in the app. Status set to `review`.
- 2026-12-17 — integrated into `main`.
