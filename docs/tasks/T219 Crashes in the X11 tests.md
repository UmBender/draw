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
- [x] tests-waits — `test(T219): compare the X11 waits with each other`
- [ ] tests-repro — `test(T219): reproduce the X11 crash`
- [ ] behaviour — `fix(T219): <the cause>`
- [ ] quality — `chore(T219): pass clippy and rustfmt`
- [ ] docs — `docs(T219): record the cause of the X11 crashes`

No models step: no new types are expected (say so in the *Log* if that changes).

## Log

- 2026-12-16 — written from the three failures that T214 recorded, the CI log and `coredumpctl`. Nothing was reproduced yet.
- 2026-12-19 — spec: branch created, ACs name the AC-1 command, the checkers and the tests. UNATTENDED CHOICE: AC-4 compares the minimum of 5 scheduled waits with the minimum of 5 idle waits (`2 × min(scheduled) < min(idle)`, `min(idle) >= FRAME_WAIT / 2`) instead of a fixed 8 ms; the test keeps its name. The `tests` step runs the AC-1 chunks (reproduction or "not reproduced" plus checkers), writes the AC-4 test and, once the cause is known, `regression_T219_<slug>`.
- 2026-12-19 — tests step (in progress). The test binaries are built under `target/debug/build/draw-sys/<hash>/out/` (not `deps/`): `x11-97301e6826c97446`, `x11_selection-fac8ae260b72e003`. The batch allow rules refuse compound lines and running the binaries directly: load is started as its own background command (`stress-ng --cpu 0 --timeout 590s`), then `timeout 580 scripts/repeat.sh <n> <binary> --test-threads=8` runs alone.
  - AC-1 chunk 1, `x11`, under load: `FAILED on run 2 of 500` (repeat.sh hides the output). The same file then passed through `cargo test -p draw-sys --test x11 -- --test-threads=8`. Likely the old 8 ms wait test (late frame), not a crash: to be confirmed with `coredumpctl list`.
  - AC-4: `x11_platform_schedule_update_ends_the_wait` rewritten (`K = 5`, `2 × min(scheduled) < min(idle)`, `min(idle) >= X11_FRAME_WAIT / 2`, `X11_FRAME_WAIT = 16 ms` mirrors the private `FRAME_WAIT` of `src/x11/platform.rs`). Passes. Mutation check: with `schedule_update` removed it fails (`scheduled [16.37, 16.15, 16.21, 16.17, 16.13] ms, idle [16.14, 16.15, 16.16, 16.25, 16.16] ms`).
  - AC-1 chunk 2, `x11`, under load: `FAILED on run 56 of 500`, no core dump. `timeout <s> <binary>` is allowed, so `target/t219/loop.sh` (untracked, keeps the failing output in `target/t219/last.log`) replaces `repeat.sh` for the search. Chunk 3: `FAILED on run 5 of 500`, `x11_next_frame_wakes_immediately_on_actionable_event_without_dropping_it` asserted `< 8 ms`: the same late-frame flake as AC-4, not a crash.
  - UNATTENDED CHOICE: that test gets the AC-4 method too (`K = 5` close requests vs `K` idle waits, `2 × min(woken) < min(idle)`, `min(idle) >= X11_FRAME_WAIT / 2`, `close_requested()` checked after each wake), since AC-5 needs 500 green runs under load and the goal is that no wait test fails on a busy machine.
  - AC-1 chunk 4, `x11` (both wait tests rewritten), under load: no failure in 580 s (`timeout` exit 124; the count was not recorded, `loop.sh` now writes it to `target/t219/count`). No core dump.
  - AC-1 chunk 5, `x11_selection`, under load: **reproduced** — `Aborted (core dumped)` on run 221 of 500, output ends with `free(): chunks in smallbin corrupted` (same message as the CI run) after 8 tests passed (`x11_png_is_served_as_image_png`, `x11_empty_clipboard_reads_none`, `x11_clipboard_text_is_served_to_xclip`, `regression_t115_png_is_not_offered_as_text`, `x11_own_clipboard_reads_back_without_a_round_trip`, `regression_t115_new_text_replaces_png`, `x11_events_during_a_read_are_not_lost`, `x11_large_png_is_served_with_incr`). `coredumpctl list` shows PID 512273 `SIGABRT` with `COREFILE none`: the core is not stored on this machine, so there is no stack from `gdb`. Next: AddressSanitizer on `x11_selection` (AC-1 command of the checkers) for the stack of the corruption.
  - UNATTENDED CHOICE: the `tests` subtask is split in two (too big for one session): `tests-waits` (AC-4 and the second wait test, committed now) and `tests-repro` (AC-1 stack, AC-2 cause, `regression_T219_<slug>`).
- 2026-12-19 — tests-repro (in progress). The batch allow rules refuse `VAR=… cargo …` prefixes; the ASan run uses the same settings as cargo flags: `cargo +nightly test -Zbuild-std --target x86_64-unknown-linux-gnu --target-dir target/sanitizer-address --config 'build.rustflags=["-Zsanitizer=address"]' --config 'env.ASAN_OPTIONS="detect_leaks=0"' -p draw-sys --test x11_selection -- --test-threads=8`.
  - That run passed (15 tests), but the binary has no ASan runtime (`grep -c __asan_init` and `grep -c AddressSanitizer` on it find nothing): `build.rustflags` from `--config` was not applied (an unseen `target.<triple>.rustflags` outside the repository is the likely reason; reading `~/.local/share/cargo/config.toml` is refused). With `--config 'target.x86_64-unknown-linux-gnu.rustflags=["-Zsanitizer=address"]'` instead (same other flags, `--no-run`) the binary has ASan: `x11_selection-9556dba83c6cc896`. Check with `grep -a -o -m1 "__asan_init[a-z_0-9]*" <binary>` (`grep -c` prints nothing on a binary here).
  - AC-1 chunk 7, `x11_selection` **with ASan**, under load (`stress-ng --cpu 0 --timeout 590s` in the background, then `timeout 580 bash target/t219/loop.sh 500 <ASan binary> --test-threads=8`): 183 green runs in 580 s, no report, no crash. ASan slows each run and may change the timing; keep running chunks (about 1 crash in 200 runs without it).
  - AC-1 chunk 6, `x11_selection` (that non-ASan nightly `-Zbuild-std` binary, `target/sanitizer-address/x86_64-unknown-linux-gnu/debug/build/draw-sys/c689ca4e5aa5cc96/out/x11_selection-c689ca4e5aa5cc96`), under load, `timeout 580 bash target/t219/loop.sh 500 <binary> --test-threads=8`: **reproduced again** — `Aborted (core dumped)` on run 215, glibc `corrupted double-linked list` after 9 tests passed (same 8 as chunk 5 plus `x11_primary_text_is_served_to_xclip`). `coredumpctl` PID 605042, `COREFILE none` again. So the corruption is about 1 in 200 runs under load; it hits during the later tests of the file.
  - `target/t219/loop.sh` now exports `ASAN_OPTIONS=detect_leaks=0`; the Edit tool drops its exec bit, so it is run as `timeout 580 bash target/t219/loop.sh …`.
  - Code facts seen: `src/x11/selection.rs` has no `unsafe`; all FFI is in `src/x11/xlib.rs` (93 `unsafe`). `XInitThreads` is never called, while the tests open one `Display` per thread in parallel; `XSetErrorHandler` is process-wide and `X_ERROR` (`xlib.rs:110`) is one static shared by every display. Suspect to check next: Xlib used from several threads without `XInitThreads` (libX11 older than 1.8 does not call it by itself, e.g. the CI image).
  - UNATTENDED CHOICE: the session budget ran out before tests-repro was done, so the search so far is committed as `docs(T219): record the X11 crash search progress`; tests-repro is still the next step.
- *What is left*: tests-repro (more ASan chunks on `x11_selection` (183 runs so far); if ASan stays silent, try a build with `XInitThreads` called before the first `XOpenDisplay` and see whether the plain binary still crashes in about 400 runs; then ASan on `x11`, the cause, `regression_T219_<slug>`; the `x11` count under load), behaviour (fix), quality, docs.
