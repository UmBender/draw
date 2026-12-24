---
title: End-to-end tests
task: "[[T75 End-to-end test suite]]"
adrs: ["[[ADR-T75-1 Headless sway session for end-to-end tests]]", "[[ADR-T75-2 Wheel notches through the virtual pointer]]", "[[ADR-T214-1 Windows end-to-end runs capture the window and set the user folders aside]]", "[[ADR-T214-2 The Windows capture comes from the compositor, not the screen]]"]
tutorial: ""
shortcuts: []
tags: [feature, testing]
---

# End-to-end tests

## What it does

Runs the real `draw` binary and drives it from outside: on Linux with real
input in a private headless Wayland session, on Windows with messages
posted to the window of `draw.exe` on the desktop. This reaches the parts
the core tests cannot: the window and backend, `shell::input_map`, the
renderer and its caches, the toolbar, the log and a clean exit. On Linux,
nothing reaches the desktop: the session has its own runtime directory and
socket, and the harness refuses to start any tool otherwise.

## How to use

On Linux, needs `sway`, `wtype` and `grim`:

| Action | Command |
|--------|---------|
| Run every case | `scripts/e2e.sh` |
| Run one case | `scripts/e2e.sh text-formula` |
| Rewrite the goldens, then look at them | `scripts/e2e.sh --update` (or `DRAW_UPDATE_SNAPSHOTS=1 scripts/e2e.sh`) |

On Windows, `scripts/e2e.ps1` builds `draw.exe` in release mode and runs
`e2e_windows_every_case` (`tests/e2e_windows.rs`):

| Action | Command |
|--------|---------|
| Run every case | `./scripts/e2e.ps1` |
| Run one case | `./scripts/e2e.ps1 -Case text-formula` |
| Write the Direct3D goldens, then look at them | `./scripts/e2e.ps1 -Update` (or `$env:DRAW_UPDATE_SNAPSHOTS="1"; ./scripts/e2e.ps1`) |

Do not use draw on the same account during a Windows run: see
[[#On Windows]].

A failed case keeps `actual.snap`, `actual.ppm`, `diff.ppm` and the log
(`state/draw/draw.log` on Linux, `draw.log` on Windows) in
`target/e2e/<case>/`. The nightly workflow
(`.github/workflows/nightly.yml`) runs both the Linux suite and the
`e2e-windows` job on `windows-latest`, uploading `target/e2e/` on failure.
`scripts/release.sh` also gates releases on the `windows` job of
`.github/workflows/ci.yml` passing for `HEAD`.

## On Windows

The cases and the `expected.snap` goldens are the same as on Linux. The
runner is `tests/e2e_windows.rs`; what differs:

- **Input.** Keys, text and pointer are messages posted to the window. Only
  the auto-repeat of a held key and the window size go through
  `scripts/e2e.ps1 -Window <handle>`, which calls Win32 from PowerShell.
- **Window.** It is sized to 800×600 before the first step, like the
  Linux output, and kept on top at the top left corner of the screen.
- **Screenshots.** `PrintWindow` copies the window from the compositor, so
  another window above it does not matter, but the run needs a desktop
  session. Next to each `actual.ppm`, `actual.ppm.txt` says whether the
  window was visible. If every screenshot is blank, look for
  `first frame presented` in the log ([[Windows]]).
- **Your folders.** The app has no option for its state and files folders,
  so `%LOCALAPPDATA%\draw` and `draw` in your documents folder are renamed
  to `draw.e2e-saved` during the run and renamed back after it, also when a
  case fails. If the run itself is killed, the next one stops with an error
  that names the saved folder and deletes nothing. Delete the `draw` folder
  the killed run left next to it, then rename the saved one back to `draw`.
- **Skipped cases.** `WINDOWS_SKIPS` lists them with a reason each, and the
  run prints it: `launch-sigint` (Windows has no `SIGINT`) and
  `regression-T79-no-keymap` (a Wayland event). A new case that uses `sigint`
  or `end-keyboard` must be added there; a test on every OS checks it.

### Direct3D goldens

`expected.d3d11.ppm`, when a case has one, is used on Windows instead of
`expected.ppm` (`golden_path` in `tests/common/e2e.rs`). It exists only
because Direct3D and OpenGL smooth edges differently. A missing shape, a
wrong colour or a wrong position is a bug, never a reason for a golden.

`-Update` writes this file for each case whose screenshot does not match,
and nothing else: the shared goldens and the snapshots come from Linux. So
a new case gets its goldens on Linux first. Without a Windows machine,
take `actual.ppm` from the `e2e-windows-failures` artifact of the nightly
run, look at it and at `diff.ppm`, and commit it under the new name.

A change of the interface changes both files: update `expected.ppm` on
Linux, then the Direct3D golden, or the Windows job fails.

## Writing a case

A case is a directory `tests/e2e/<case>/` with an `input` file, one
directive per line:

| Directive | Meaning |
|-----------|---------|
| `scene <name>` | generated start state, instead of `start.snap` |
| `sections <name>...` | compare only these snapshot sections |
| `screenshot [pixels channel]` | also compare `expected.ppm` |
| `text <text>` | type literally; may not start with `-` |
| `clipboard <text>` | put text on the system clipboard, with `wl-copy` or else through the app's `--e2e-clipboard` hook; may not start with `-` |
| `key <keysym>` | one key, by XKB name (`Return`, `Escape`) |
| `chord <mod>... <keysym>` | key with modifiers, e.g. `chord ctrl shift z` |
| `hold <keysym> <ms>` | hold a key down |
| `wait <ms>` | let time go by without input |
| `end-keyboard` | end the active keyboard (may send `no_keymap`) |
| `move x y`, `press [button]`, `release [button]` | pointer |
| `click x y`, `drag x1 y1 x2 y2 [segments]` | left button |
| `wheel up`, `wheel down` | one wheel notch |
| `resize w h` | resize the output and wait for the window |
| `checkpoint <name>` | compare the state with `<name>.snap` here |
| `close`, `sigint` | how the case ends (default `close`) |

An optional `start.snap` holds the state to start from. Run
`scripts/e2e.sh --update <case>` and check the new `expected.snap` and
screenshot before committing them. Keep screenshots to cases where pixels
are the point: each one is 1.4 MB.

The comparison ignores a 26×26 box at the pointer's last position,
because whether a capture shows the mouse cursor depends on the compositor
version ([[ADR-T80-1 Screenshots ignore the box under the pointer]]). So a
case that needs the pixels there must move the pointer away first.

Each case ends clean: exit code 0 (or death by `SIGINT` for a `sigint`
case), no `crash.log`, and no `WARN` or `ERROR` line in `draw.log`.

The `export-view` case looks for the exported PNG in the documents folder
under the case's `HOME` (`home/Documents/draw/`), where the app writes it
([[T205 Files in the documents folder]]). A PNG left directly in `HOME` is
not accepted. On Windows it is the real documents folder, which must hold
exactly one PNG, and that PNG is compared with the captured window.

## Hooks in the app

Inert unless their flag is given (hidden from `--help`).

| Flag | Receives |
|------|----------|
| `--e2e-dump <file>` | the editor snapshot, at every sync |
| `--e2e-frame <file>` | the settled frame as a binary PPM (`P6`), written atomically before `--e2e-idle` |
| `--e2e-idle <file>` | the number of syncs answered, after the frame is on screen |

The harness sends `Ctrl+Shift+9` after each input step and waits for the
count, so it never sleeps for a fixed time. A hung app fails the case after
the timeout with its log attached.

## Not covered

Real pen tablet hardware, frame-time budgets, and X11-only behaviour. On
Windows, also the way from the keyboard and mouse drivers to the window
(the messages are posted) and from the compositor to the screen.
