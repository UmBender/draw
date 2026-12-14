---
id: T210
title: Detach from the terminal on launch
status: todo
wave: 91
branch: task/T210-detach-from-terminal
depends_on: []
adrs: []
feature: ""
tutorial: ""
tags: [task, cli, shell]
---

# T210 Detach from the terminal on launch

## Goal

Running `draw --detach <file.draw>` (or `draw --detach`) launches the window in a detached background process and returns the shell prompt immediately, so the user does not have to keep a terminal open or wrap the command with `setsid` / `& disown`.

## Spec

To refine in the spec step:

- **AC-1** — `draw` accepts `--detach` (no value); passing `--detach=<value>` is refused with an error like other value-less flags (`--frame-times`, `--skip-preflight`). *Test:* `tests/options.rs` (`detach_flag_sets_option`, `detach_flag_refuses_value`).
- **AC-2** — When `--detach` is set for a normal GUI launch on Unix (Linux), `draw` re-executes itself without `--detach` in a new session (`setsid`) with stdin/stdout/stderr redirected to `/dev/null` and exits `0` immediately so the terminal prompt returns and closing the terminal does not terminate `draw`. *Test:* `tests/options.rs` / `src/main.rs` integration test.
- **AC-3** — On Windows (where GUI subsystems or `CREATE_NEW_PROCESS_GROUP` / `DETACHED_PROCESS` apply), either detach cleanly or document the platform behaviour in `--help` and the spec.
- **AC-4** — Non-window commands (`--help`, `--version`, `--report`, `--trace-export`, `--from-md`) and invalid flags are handled before detaching, so errors and output still print to the terminal as usual. *Test:* `tests/options.rs`.
- **AC-5** — `--help` lists `--detach` with a short description. *Test:* `help_text` check in `tests/options.rs`.

## Out of scope

- Opening multiple `.draw` files in separate windows from a single `draw *.draw` invocation (each invocation still opens at most one file per `path_from_args`).
- Changing the default (non-detached) foreground behaviour when `--detach` is not passed.

## Files owned

- `src/shell/options.rs`
- `src/main.rs`
- `tests/options.rs`
- `README.md` (if CLI flags are listed there)
- this note

## Subtasks (one commit each)

- [ ] spec — `docs(T210): specify --detach flag`
- [ ] tests — `test(T210): add option and detach launch tests`
- [ ] models — `feat(T210): add detach field to Options`
- [ ] behaviour — `feat(T210): detach process on launch when --detach is passed`
- [ ] quality — `chore(T210): pass clippy and rustfmt`
- [ ] docs — `docs(T210): document --detach in help and docs`

## Learning path

Not a user-facing drawing tool; no tutorial needed.

## Log
