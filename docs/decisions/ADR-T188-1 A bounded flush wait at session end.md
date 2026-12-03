---
id: ADR-T188-1
title: A bounded flush wait at session end
status: accepted
kind: decision
date: 2026-12-02
task: T188
builds_on: [ADR-T187-4]
amends: [ADR-T187-4]
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr, windows]
---

# ADR-T188-1 A bounded flush wait at session end

## Context

[[ADR-T187-4 A window thread on Windows]] says the window thread never
waits on the app thread. At log-off or shutdown Windows sends
`WM_ENDSESSION` with `wParam = TRUE` and may end the process as soon as the
window procedure returns from it. If the window thread returns at once,
the app thread has no time to flush the open file, which the app does for
`SIGTERM` on Linux ([[T188 Win32 window thread and message loop]] AC-3).

## Decision

1. On `WM_ENDSESSION` with `wParam = TRUE` the window thread sends a quit
   to the app thread, then waits on a **flushed** event for at most
   **5 seconds** before it returns.
2. The app thread sets the flushed event when the platform is dropped
   (after the app has flushed and left its loop), before it stops and
   joins the window thread.
3. This is the only wait of the window thread on the app thread, and it
   is bounded: a stuck app thread delays the session end by 5 seconds, it
   never hangs it. Every other rule of ADR-T187-4 stays.

## Alternatives considered

- **Return at once** — the process may end before the file is saved.
- **Wait without a bound** — a stuck app thread would hold up the user's
  log-off until Windows shows its "this app is preventing shutdown" screen.
- **`ShutdownBlockReasonCreate`** — shows a reason to the user but still
  needs the same handshake; can be added later on top of this one.

## Consequences

- The app flushes at session end like it does for `SIGTERM`; T192 wires it
  in `main`.
- Tests post `WM_QUERYENDSESSION` and `WM_ENDSESSION` to their own window
  and check that dropping the platform releases the window thread quickly.

## Rollback plan

A rollback ADR and a revert of the wait in `win32/window.rs`; the window
thread then returns from `WM_ENDSESSION` at once.
