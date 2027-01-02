---
id: T299
title: Intermittent d3d11 parity failure
status: todo
wave: 149
branch: task/T299-d3d11-parity-flake
depends_on: []
adrs: []
feature: ""
tutorial: ""
tags: [task, bug]
---

# T299 Intermittent d3d11 parity failure

## Goal

`cargo test -p draw-gfx --test d3d11_parity` failed once inside
`scripts/check.sh` while T287 was on its quality step. Nine later runs, one of
them the whole `check.sh`, passed, and the output of the failure was not kept.
Find the cause, or show that the test cannot fail by chance.

## Spec

To be written by whoever takes the task, after reproducing the failure.

## Log
