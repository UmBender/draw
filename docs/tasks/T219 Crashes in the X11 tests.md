---
id: T219
title: Crashes in the X11 tests
status: ready
wave: 95
branch: task/T219-crashes-in-the-x11-tests
depends_on: []
adrs: []
feature: ""
tutorial: ""
tags: [task, x11, unsafe, tests]
---

# T219 Crashes in the X11 tests

## Goal

The cause of the intermittent crashes of the X11 tests of `draw-sys` is known, and fixed if it is in this repository. The wait test no longer fails on a busy machine.

## Known facts (2026-12-16)

- **Heap corruption, in CI**: `tests/x11_selection.rs` died of `SIGABRT` with `free(): chunks in smallbin corrupted`, after 10 of its 15 tests had passed (job `coverage (ratchet)`, https://github.com/UmBender/draw/actions/runs/49802123459, commit `4576ba5`). The next run passed.
- **Crash on the owner's PC**: `tests/x11.rs` died of `SIGSEGV` on 2026-12-16 10:45 while `x11_egl_fallback_swaps_on_the_window` ran. `coredumpctl` names the thread that crashed, `llvmpipe-5`, a worker of Mesa's software renderer. No core was stored, so there is no stack. The test file then passed alone and in the next full run.
- **Late frame, on the owner's PC**: `x11_platform_schedule_update_ends_the_wait` measured 24.6 ms where it allows 8 ms. The load of the machine is the likely cause, not proven.
- The tests of one file run in parallel threads of one process, each with its own `Xvfb`. `x11_egl_fallback_swaps_on_the_window` takes no `SIGNAL_LOCK` guard, so it runs beside the GLX tests.
- T214 saw all three; its branch changed no X11 code.

Not known: whether the two crashes have one cause, and whether it is in `draw-sys` (the app would be affected too), in the tests or in Mesa. Two guesses to check, neither tried: the order in which `X11Platform` frees the GL surface, the context, the window and the connection while `llvmpipe` still draws; and GLX and EGL used at the same time in one process.

## Spec

- **AC-1** — The crash is reproduced with a command written in the *Log* (for example `scripts/repeat.sh` on the two test programs, under load), with a stack of the thread that crashed. If 500 runs of each program do not reproduce it, say so and go on with a memory checker (valgrind or AddressSanitizer).
- **AC-2** — The *Log* names the cause and the evidence for it.
- **AC-3** — If the cause is in this repository, it is fixed with a regression test `regression_T219_<slug>`. If it is in Mesa, the *Log* links or describes the upstream bug and the tests avoid it without hiding a bug of `draw-sys`.
- **AC-4** — `x11_platform_schedule_update_ends_the_wait` still fails when a scheduled update does not end the wait, and does not depend on an absolute time of 8 ms.
- **AC-5** — The command of AC-1 passes 500 times in a row after the fix.

## Out of scope

- Retrying or ignoring failed tests: it would hide a memory error.
- The Wayland and Windows tests.

## Files owned

- `crates/draw-sys/src/x11/` and `crates/draw-sys/src/egl.rs`, only for the cause found
- `crates/draw-sys/tests/x11.rs`, `crates/draw-sys/tests/x11_selection.rs`
- `crates/draw-sys/tests/common/xvfb.rs`
- this note

## Subtasks (one commit each)

- [ ] spec — `docs(T219): specify the X11 crash acceptance criteria`
- [ ] tests — `test(T219): reproduce the X11 crash`
- [ ] behaviour — `fix(T219): <the cause>`
- [ ] quality — `chore(T219): pass clippy and rustfmt`
- [ ] docs — `docs(T219): record the cause of the X11 crashes`

No models step: no new types are expected (say so in the *Log* if that changes).

## Log

- 2026-12-16 — written from the three failures that T214 recorded, the CI log and `coredumpctl`. Nothing was reproduced yet.
