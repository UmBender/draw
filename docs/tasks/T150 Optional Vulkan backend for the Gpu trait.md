---
id: T150
title: Optional Vulkan backend for the Gpu trait
status: done
wave: 74
branch: task/T150-optional-vulkan-backend-for-the-gpu-trai
depends_on: [T149]
adrs: [ADR-T150-1]
feature: ""
tutorial: ""
tags: [task, 2.0, optional]
---

# T150 Optional Vulkan backend for the Gpu trait

## Goal

A Vulkan implementation of `Gpu`, chosen at start-up, built only if a measurement asks for it. Not part of the 2.0.0 release.

## Known facts (2026-11-12)

- Condition (proposal, *OpenGL or Vulkan*): the audit or a benchmark shows that driver overhead or frame pacing is the ceiling on the target, or the owner drops hardware without Vulkan. If the condition does not hold this task stays `todo` or is closed as not needed.

## Spec

Decided: not built ([[ADR-T150-1 Vulkan backend not built]]). There is no code, so there are no tests.

- **AC-1** — The condition is stated with the measurement that triggers it, in `ADR-T150-1`, before any code. Checked by reading the ADR.
- **AC-2** (not applicable) — If built: instance, device, swapchain with resize and suboptimal handling, synchronisation and an own memory allocator, each as an `unsafe` primitive with the full set of [[T142 draw-sys foundation with dlopen, safe wrappers and the unsafe test set]] and validation layers on in the tests.
  `Gpu` conformance tests shared with the OpenGL backend.
- **AC-3** (not applicable) — Selected by a `match` in `main`, monomorphised, still no `dyn`; the e2e suite passes with it.

## Out of scope

- Anything in another task of [[T50 Version 2.0.0 refactor]]; new user-facing features.

## Files owned

- `crates/draw-sys/src/vulkan/**`, `crates/draw-gfx/src/gpu/vulkan.rs`
- this note and `ADR-T150-*`

## Subtasks (one commit each)

- [x] spec — `docs(T150): decide whether Vulkan is needed`
- (not applicable: not built) tests, models, behaviour, quality and docs as in the workflow

## Log

- 2026-11-12 — written from [[2.0 Architecture proposal]] and the owner's decisions. Optional: built only if its condition holds.
- 2026-12-09 — closed as not needed (owner decision): no recorded measurement shows driver overhead or frame pacing as the ceiling, and no hardware was dropped ([[ADR-T150-1 Vulkan backend not built]]). No code, so no tests, feature note or tutorial. For the integrator: move to done/closed and update the indexes. Note that the T149 *Log* has no native frame times although its AC-3 asked for them.
- 2026-12-09 — UNATTENDED CHOICE: the trigger thresholds in `ADR-T150-1` (more than half of an over-budget frame in the driver; more than 1 % of refreshes missed through GL presentation) are not from the owner. Review them.
- 2026-12-09 — merged into `main` as not built ([[ADR-T150-1 Vulkan backend not built]]). The trigger thresholds of the ADR were an unattended choice and still wait for the owner's review.
