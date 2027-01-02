---
id: T284
title: Independent evaluation in the batch
status: done
wave: 149
branch: main
depends_on: []
adrs: [ADR-T284-1]
feature: ""
tutorial: ""
tags: [task, process]
---

# T284 Independent evaluation in the batch

## Goal

draw runs on the same runner as popis, sandboxed, and a task ends only after a session that did
not write it has checked each criterion by running something.

## Log

- 2027-01-01 — Done on `main`: batch sessions do not change their own skill. Tests in
  `.claude/skills/batch-tasks/tests/test_batch.py`.
