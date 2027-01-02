---
id: T298
title: Preflight accepts a Wayland start that cannot work
status: todo
wave: 0
branch: fix/T298-wayland-preflight
depends_on: []
adrs: []
feature: "[[Native Wayland]]"
tutorial: ""
tags: [task, bug]
---

# T298 Preflight accepts a Wayland start that cannot work

## Goal

Found while T286 compared [[Native Wayland]] with the code. In a Wayland session with a library
of role `wayland` missing, `preflight::check` in `src/shell/preflight.rs` passes when the X11
check passes, because the old window library then opened on X11. The own Wayland backend has no
such fallback: `run_wayland` in `src/main.rs` prints `draw: Wayland window: …` and exits. So the
message that names the packages to install is never shown.

Seen by reading the code, not by running it on such a machine.

## Spec

- **AC-1** — To be decided by the owner: either the preflight fails and names the missing
  packages and `--backend x11` (recommended: small, and it says what to do), or `main` opens X11
  when Wayland cannot start, as [[ADR-T46-1 Native Wayland by default and X11 deprecated]] says.

## Files owned

- `src/shell/preflight.rs`, `src/main.rs`, `docs/features/Native Wayland.md`

## Log
