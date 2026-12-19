---
id: T219
title: Crashes in the X11 tests
status: in-progress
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

- **AC-1** — The crash is reproduced with a command written in the *Log*, with a stack of the thread that crashed. The reference command (the *AC-1 command*), run from the repository root after `cargo test -p draw-sys --test x11 --test x11_selection --no-run`:

  ```
  stress-ng --cpu 0 --timeout 590s & timeout 590 scripts/repeat.sh <n> target/debug/deps/<x11|x11_selection>-<hash> --test-threads=8
  ```

  run in chunks that fit 10 minutes, each chunk's count and result written in the *Log*. A crash is read with `coredumpctl list`, `coredumpctl dump <pid> -o target/t219/core` and `gdb -batch -ex 'thread apply all bt' <binary> target/t219/core`. If 500 runs of each program do not reproduce it, the *Log* says so and the search goes on with a memory checker: AddressSanitizer (`cargo +nightly test -Zbuild-std --target x86_64-unknown-linux-gnu -p draw-sys --test x11 --test x11_selection` with `RUSTFLAGS=-Zsanitizer=address`, `CARGO_TARGET_DIR=target/sanitizer-address`, `ASAN_OPTIONS=detect_leaks=0`) on both programs, and valgrind on single tests (`x11_egl_fallback_swaps_on_the_window` first).
- **AC-2** — The *Log* names the cause and the evidence for it (stack, checker report, or the smallest program or test order that triggers it).
- **AC-3** — If the cause is in this repository, it is fixed with a regression test `regression_T219_<slug>` in the test file of the program that crashed (`crates/draw-sys/tests/x11.rs` or `crates/draw-sys/tests/x11_selection.rs`), `<slug>` naming the cause; the test fails (crash or checker report) before the fix and passes after it. If the cause is in Mesa, the *Log* links or describes the upstream bug, and the tests avoid it (for example a lock that keeps GLX and EGL tests apart) only if the *Log* shows from the code that `draw-sys` never does the same thing in the app (ADR-T219-1 if a lock or test structure changes). No test is retried, ignored or skipped.
- **AC-4** — `x11_platform_schedule_update_ends_the_wait` (in `crates/draw-sys/tests/x11.rs`) compares the two waits with each other instead of with 8 ms: it measures `K = 5` scheduled waits and `K` idle waits in the same process and asserts `2 × min(scheduled) < min(idle)` (and `min(idle) >= FRAME_WAIT / 2`, so an idle wait that ends at once is still caught). Taking the minimum of several waits removes the spikes of a busy machine; a scheduled update that does not end the wait gives `min(scheduled) ≈ FRAME_WAIT ≈ min(idle)` and fails. The *Log* records one mutation check: with the `schedule_update` call removed from the test, the test fails.
- **AC-5** — The AC-1 command passes 500 times in a row for each program after the fix (chunks and counts in the *Log*), and `scripts/check.sh` is green.

## Out of scope

- Retrying or ignoring failed tests: it would hide a memory error.
- The Wayland and Windows tests.

## Files owned

- `crates/draw-sys/src/x11/` and `crates/draw-sys/src/egl.rs`, only for the cause found
- `crates/draw-sys/tests/x11.rs`, `crates/draw-sys/tests/x11_selection.rs`
- `crates/draw-sys/tests/common/xvfb.rs`
- this note

## Subtasks (one commit each)

- [x] spec — `docs(T219): specify the X11 crash acceptance criteria`
- [ ] tests — `test(T219): reproduce the X11 crash`
- [ ] behaviour — `fix(T219): <the cause>`
- [ ] quality — `chore(T219): pass clippy and rustfmt`
- [ ] docs — `docs(T219): record the cause of the X11 crashes`

No models step: no new types are expected (say so in the *Log* if that changes).

## Log

- 2026-12-16 — written from the three failures that T214 recorded, the CI log and `coredumpctl`. Nothing was reproduced yet.
- 2026-12-19 — spec: branch created, ACs name the AC-1 command, the checkers and the tests. UNATTENDED CHOICE: AC-4 compares the minimum of 5 scheduled waits with the minimum of 5 idle waits (`2 × min(scheduled) < min(idle)`, `min(idle) >= FRAME_WAIT / 2`) instead of a fixed 8 ms; the test keeps its name. The `tests` step runs the AC-1 chunks (reproduction or "not reproduced" plus checkers), writes the AC-4 test and, once the cause is known, `regression_T219_<slug>`.
- *What is left*: tests (AC-1 runs, AC-4 rewrite, regression test), behaviour (fix), quality, docs.
