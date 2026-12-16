---
id: T214
title: Windows end-to-end suite runs green
status: done
wave: 94
branch: task/T214-windows-e2e-green
depends_on: [T218]
adrs: [ADR-T214-1, ADR-T214-2]
feature: "[[Windows]]"
tutorial: ""
tags: [task, windows]
---

# T214 Windows end-to-end suite runs green

## Goal

The `e2e-windows` job of the nightly workflow runs the suite against `draw.exe` and passes.

## Known facts (2026-12-15)

- The job was merged with T204 but has never run: the last nightly was before the merge.
- Its checkout lacks what the `windows` job of `ci.yml` has (`core.protectNTFS false` and a sparse checkout without the T152 note, whose name has a `*`), so it is expected to fail before any test.
- `run_all` runs every folder of `tests/e2e/`, including cases that need Unix: `launch-sigint`, `regression-T79-no-keymap`.
- `export-view` writes to the Windows documents folder, not under a test `HOME`.
- An unmerged earlier T204 is on `origin/task/T204-windows-e2e-suite-and-release-gate` (11 commits, ADR-T204-1 and ADR-T204-2). It may be read for ideas; the harness on `main` is the one to fix.

## Spec

Design: [[ADR-T214-1 Windows end-to-end runs capture the window and set the user folders aside]].
Tests marked *all* run on Linux too. Except for AC-1 they are in `tests/e2e_windows.rs`.

- **AC-1** — The job checks the repository out on Windows. *Test:* `nightly_windows_job_checks_out_like_ci` in `tests/ci.rs` (*all*): `e2e-windows` has the `core.protectNTFS false` step before its checkout, the same sparse checkout lines as the `windows` job of `ci.yml`, and a `timeout-minutes`.
- **AC-2** — Cases that cannot run on Windows are skipped by an explicit list with a reason each, printed by the run. *Test:* `windows_skips_are_listed_with_a_reason` (*all*): every name is an existing case, the reason is not empty, and the list is exactly the cases whose `input` has `sigint` or `end-keyboard`.
- **AC-3** — Every other case passes against the shared `expected.snap`. *Test:* `e2e_windows_every_case` (Windows). The harness defects found by reading it are pinned on their own (*all*):
  - `every_windows_case_translates` — every step of every case not skipped goes through `step_to_simulated` without a panic. Red today: the parser writes `button1`, `button_bit` knows only `left`.
  - `button_bit_reads_the_parser_names` — left, right and middle are bits 0, 1 and 2 of the mask, as `draw-sys` reads it.
  - `step_to_simulated_hold_repeats_then_releases` — `hold r 900` is key down, `Wait(900)`, key down (the auto-repeat), key up. Red today: `-P` and `-p` are typed as text.
  - `case_filter_selects_by_exact_name` — no filter or an empty one selects every case, `text-formula` only that one.
  - `e2e_script_passes_the_case_to_the_harness` — `scripts/e2e.ps1` sets `DRAW_E2E_CASE` from `-Case`. Today it adds a second libtest filter, which selects nothing more.
  - `window_args_size_and_capture` — the arguments of the window mode of `scripts/e2e.ps1` (ADR-T214-1).
  - `exported_png_needs_exactly_one_file` — none or two PNG files is an error.
  - `set_aside_restores_the_folder`, `set_aside_without_a_folder_leaves_none`, `set_aside_refuses_an_existing_saved_folder` (the error names the saved folder, and both folders keep their files).
- **AC-4** — A pixel golden `*.d3d11.*` is added only where D3D11 differs from the shared golden in anti-aliasing; each is listed in the *Log* for the owner to look at. *Tests:* `e2e_windows_every_case`; `update_writes_only_d3d11_images` (*all*): `expected.ppm` → `expected.d3d11.ppm`, any `.snap` → nothing. Today `-Update` overwrites the shared goldens.
- **AC-5** — The `end-to-end (Windows)` job is green on the branch head, with the run URL in the *Log*.

Names the tests pin, all in `tests/e2e_windows.rs`, outside `#[cfg(windows)]`:

- `struct Skip { case: &'static str, reason: &'static str }` and `const WINDOWS_SKIPS: &[Skip]`: `launch-sigint` (Windows has no `SIGINT`; log-off is tested by `tests/windows_process.rs`) and `regression-T79-no-keymap` (a Wayland keymap event). `fn skip_reason(case: &str) -> Option<&'static str>`; the run prints `e2e-windows: skipped <case>: <reason>`.
- `WinInput::Wait(u32)`, milliseconds. `button_bit` takes `button1` (left), `button2` (middle) and `button3` (right), as the parser writes them.
- `fn case_selected(case: &str, filter: Option<&str>) -> bool`
- `enum WindowAction { Resize(u32, u32), Capture(PathBuf) }` and `fn window_args(window: usize, action: &WindowAction) -> Vec<String>`: `-Window <handle>`, then `-Width <w> -Height <h>` or `-Capture <file>`.
- `fn exported_png(dir: &Path) -> Result<PathBuf, String>`
- `struct SetAside`, `fn SetAside::new(dir: &Path) -> Result<Self, String>`: renames `dir` to `<dir>.e2e-saved`; `Drop` removes what the run left and renames it back.
- `fn update_target(case_dir: &Path, name: &str) -> Option<PathBuf>`

Windows-only behaviour, checked by `e2e_windows_every_case`:

- The window is 800×600 before the first step; `resize` sizes it and waits for `viewport <w>.0 <h>.0` in the dump.
- The screenshot is the captured window, kept as `actual.ppm` in `target/e2e/<case>/`, with `actual.snap` and a copy of `draw.log`: the artifact of a failed run is where a `.d3d11.` golden comes from.
- `export` compares the one PNG in `documents()\draw` with the captured window.
- The state folder is emptied between cases. A missing `draw.log` is a failure, not an empty log.
- `draw.exe` is killed when a case fails, so it cannot cover the next one.

## Out of scope

- New cases or app features.
- The other nightly jobs: `end-to-end` stays red here until [[T212 End-to-end export case follows the files folder]] is merged.
- The `windows (stable)` job, red until [[T213 Native fault exit code on Windows]] is merged.

## Files owned

- `.github/workflows/nightly.yml` (the `e2e-windows` job)
- `scripts/e2e.ps1`
- `tests/e2e_windows.rs`, `tests/common/e2e.rs`
- `tests/e2e/**` (only new `*.d3d11.*` goldens)
- `tests/ci.rs` (the nightly tests)
- `src/shell/diag/e2e.rs` (the frame read-back)
- `docs/features/End-to-end tests.md`
- the ADRs this task writes
- this note

## Subtasks (one commit each)

- [x] spec — `docs(T214): specify Windows end-to-end acceptance criteria`
- [x] tests — `test(T214): pin the Windows checkout and the skip list`
- [x] behaviour — `fix(T214): …`
- [x] quality — `chore(T214): pass clippy and rustfmt`
- [x] docs — `docs(T214): describe how the end-to-end suite runs on Windows`

No models step: the few types of the harness (`Skip`, `WindowAction`, `SetAside`) come with the behaviour.

## Log

- 2026-12-15 — written from the review of the push to `main`; validates T204 AC-1.
- 2026-12-16 — spec (batch): branch from `main`. No CI run yet (0 of 8): the defects pinned under AC-3 and AC-4 were found by reading the harness, and would hide each other in CI.
  - UNATTENDED CHOICE: pixels come from a capture of the window, not from `--e2e-frame`, which has no toolbar or menus (ADR-T214-1).
  - UNATTENDED CHOICE: the real state and files folders are set aside and restored, because the app does not read `LOCALAPPDATA` (ADR-T214-1).
  - UNATTENDED CHOICE: `launch-sigint` is skipped although the harness maps it to a log-off: that path has its own test in `tests/windows_process.rs`.
  - Not known until CI runs: whether the screen of `windows-latest` can be captured, and whether posted keys give the same text and modifiers as on Linux.
  - Next: tests step.
- 2026-12-16 — tests (batch): red. `nightly_windows_job_checks_out_like_ci` fails on the missing `protectNTFS` step; `tests/e2e_windows.rs` does not compile, only for the names the spec lists.
  - `step_to_simulated_translates_keys_and_pointer` (T204) now presses `button1`: the parser never writes `left`.
  - Next: behaviour step. First make the Linux tests green (types, `nightly.yml`, `scripts/e2e.ps1`, the Windows runner), then push the branch, start `nightly.yml` on it and read the `end-to-end (Windows)` job.
- 2026-12-16 — behaviour, first part (batch): `tests/e2e_windows.rs` and `tests/ci.rs` pass on Linux. **The step is not finished**: the `#[cfg(windows)]` runner and the C# in `scripts/e2e.ps1` have not been compiled or run anywhere yet.
  - UNATTENDED CHOICE: the window mode also moves the real pointer to the last corner of the screen, so it does not hover the window.
  - UNATTENDED CHOICE: the sync timeout is 60 s instead of 120 s, so several hung cases fit in the 60 minutes of the job.
  - Left: (1) `gh run list --branch task/T214-windows-e2e-green` for a run on this commit, else push and start `nightly.yml`; (2) fix what the `end-to-end (Windows)` job shows, at most 8 runs; (3) write each run URL here; (4) look at each `actual.ppm` before making it a `.d3d11.` golden; (5) tick the behaviour step when the job is green.
- 2026-12-16 — behaviour, second part (batch). **CI run 1 of 8**, on `68137e0`: https://github.com/UmBender/draw/actions/runs/49724833943. The checkout, the build and the runner work; the suite takes 66 s; only `launch-close` passes. Three harness defects, fixed here but **not yet seen on Windows**:
  - Stray text (`99hello9`, a `v` after `Ctrl+V`): `TranslateMessage` queues the char of a posted key behind the key-ups already posted. Now a 20 ms pause follows each key down.
  - `several chars for one key press`: typed text had no key press of its own. Each char now comes inside an `F24` press. `held key pressed again`: the repeat needs bit 30 of `lparam`, which `send_simulated` does not set, so the script posts it (`-Repeat`).
  - 479324 pixels differ in every screenshot: the capture showed another window on a black desktop, never `draw.exe`. UNATTENDED CHOICE: `PrintWindow` instead of the screen (ADR-T214-2).
  - To look at a `.ppm`: the stash `T214-ppm-to-png` has a throwaway test that writes `actual.png` next to each one (`git show "stash@{0}^3:tests/scratch_t214.rs"`; change the run id in it, never commit it).
  - Left: read run 2 (`gh run list --branch task/T214-windows-e2e-green`), then points 2 to 5 above.
- 2026-12-16 — behaviour, third part (batch). **CI run 2 of 8**, on `3db1ab4`: https://github.com/UmBender/draw/actions/runs/49725891662. The input fixes work: every `expected.snap` and every log check passes. Failed: the 8 cases that look at pixels (7 screenshots, and the export against the window).
  - `PrintWindow` gives the same picture as the screen did: no Direct3D frame, only black and one white box. Its edges in `window-resize` (648, 488) are those of the 640×480 outer frame, so it is the GDI surface of `draw.exe` itself, not another window. This corrects the reading of run 1 in ADR-T214-2.
  - Guess: the job runs in a session without a compositor, where no capture can see a flip-model swap chain. `scripts/e2e.ps1` now prints the session, the window station and the state of the compositor, and `actual.ppm.txt` says whether the window is cloaked. Run 3 shows the guess is wrong.
- 2026-12-16 — **CI run 3 of 8**, on `566df2f`: https://github.com/UmBender/draw/actions/runs/49726896599. Same 8 failures. The desktop is fine: session 2, `WinSta0`, composition on, `DwmFlush` succeeds, the window is visible and not cloaked. The capture is right and the window really is blank.
- 2026-12-16 — BLOCKED (batch): **`draw.exe` never presents a frame, so its window is blank on Windows**. This is a bug of the app, outside *Files owned*.
  - Cases: `creation-tools`, `export-view`, `menus-palette`, `menus-sheet`, `selection-move-undo`, `text-formula`, `toolbar-clicks`, `window-resize`. The other cases that run pass; they do not look at pixels.
  - Evidence, from the code: `D3d11Gpu::present()` (`crates/draw-gfx/src/gpu/d3d11.rs`) holds the only `Present` call, and only `crates/draw-gfx/tests/d3d11_gpu.rs` calls it. On X11 and Wayland the platform swaps the buffers; `Win32Platform::next_frame` does not, and `start` in `src/main.rs` gives the app the bare `D3d11Gpu`.
  - Two more calls are missing in the same place: `D3d11Gpu::set_window_size` (the swap chain keeps its first size) and `Win32Platform::set_frame_latency_handle` (no frame pacing).
  - Recommended fix, in a task of its own: wire these three calls for Windows in `src/main.rs` and `src/shell/` (on Linux, `src/shell/gpu_native.rs` passes the window size on), with a test that the frame loop presents. The frame must be presented before `Hooks::after_swap` answers the sync. I have not tried it.
  - Not known until then: whether `PrintWindow` captures the Direct3D frames, and which cases need a `.d3d11.` golden.
  - To resume: merge that fix into `main`, bring it into this branch, start `nightly.yml` (run 4 of 8), then do points 3 to 5 of the first behaviour entry. To look at a `.ppm`, use the stash `T214-ppm-to-png-2`; the older `T214-ppm-to-png` can be dropped.
- 2026-12-16 — behaviour, fourth part (batch): unblocked, the branch of T218 is merged here. **CI run 4 of 8**, on `4576ba5`: https://github.com/UmBender/draw/actions/runs/49802126813. `PrintWindow` captures the Direct3D frames, `export-view` passes, and only the 7 screenshots fail, each by a few edge pixels. The clippy findings are fixed (clean on Linux).
  - New `.d3d11.` goldens, **for the owner to look at**: `creation-tools` (303 pixels differ), `menus-palette` (1006), `menus-sheet` (510), `selection-move-undo`, `text-formula`, `toolbar-clicks` and `window-resize` (197 each). Each capture and its diff was looked at: every shape, colour and position is right. The differences are on the rounded corners of the interface and, in the two menus, on some edges of letters.
  - UNATTENDED CHOICE: the letter edges count as anti-aliasing. In `menus-palette` the largest difference is 57 of 255 and the mean is 0.06. The other cases were not measured.
  - Left: run 5 on the commit with the goldens (`gh run list --branch task/T214-windows-e2e-green`; if there is none, push and start `nightly.yml`). The fuzz job outlasts the Windows one by minutes; the log comes only when the whole run ends. When `end-to-end (Windows)` is green, write the URL here and tick the behaviour step. Then quality and docs.
- 2026-12-16 — behaviour finished (batch). **CI run 5 of 8 is green**, on `ee85762`: https://github.com/UmBender/draw/actions/runs/49804393444. In `end-to-end (Windows)` 14 cases pass and 2 are skipped with their reason; the suite takes 37 s. The other nightly jobs and the `CI` run of the same commit (https://github.com/UmBender/draw/actions/runs/49804394514) are green too (AC-5).
  - The `CI` run before it, on `4576ba5`, failed only in `coverage (ratchet)`, in `draw-sys --test x11_selection`. The next commit adds only goldens and this note, and passes: the failure is intermittent. Its cause was not looked for; the test is outside *Files owned*.
  - Next: quality step. A code change there needs a new run of `nightly.yml` (6 of 8); a docs-only commit does not.
- 2026-12-16 — quality (batch): `scripts/check.sh` passes, Windows clippy included. The harness was read again and no code changed: the clippy findings were already fixed in `4576ba5`. Run 5 stays the run for AC-5.
  - It passed on the second run. The first failed in `x11_platform_schedule_update_ends_the_wait` (`crates/draw-sys/tests/x11.rs`): a scheduled frame took 24.6 ms, and the test allows 8 ms. The test then passed alone and in the second full run. This branch changes no X11 code, so the likely cause is the load of the PC; that was not proven. The test is outside *Files owned*.
  - Next: docs step (`docs/features/End-to-end tests.md`, the ADR statuses, `status: review`).
- 2026-12-16 — docs (batch): `End-to-end tests.md` describes the Windows run. Both ADRs were already `accepted`. No tutorial: the task adds nothing to the app. Docs only, so run 5 stays the run for AC-5.
  - `scripts/check.sh` passes, on the second run. The first stopped in `draw-sys --test x11`: the process died of `SIGSEGV` while `x11_egl_fallback_swaps_on_the_window` ran. The test file then passed alone and in the second full run. **The cause is not known.** This branch changes no X11 code. With the late frame of the quality step and the `x11_selection` failure in CI, it is the third intermittent failure of the X11 tests of `draw-sys` in this task: worth a task of its own.
  - For the owner: look at the seven `expected.d3d11.ppm` goldens; run `./scripts/e2e.ps1` once on a real Windows machine if there is one (only the CI machine has run it).
  - For the integrator: the *Limits* of `docs/features/Windows.md` still say that comparing the pixels "is T214". That note is outside *Files owned*, so it was not changed.
  - Nothing passes `--e2e-frame` any more, on either system: whether the hook stays is for the owner (ADR-T214-1).
- 2026-12-16 — integrated into `main`.
