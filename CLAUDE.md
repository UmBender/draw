# draw

Minimal, fast, keyboard-first scratch canvas for competitive programming (Rust, own window and GPU layers).

## Where things are

- `docs/` — Obsidian vault: tasks, decisions (ADRs), architecture, features, tutorials.
  Start at `docs/Home.md`.
- `crates/draw-core/` — pure logic, no window or GPU, fully tested and fuzzed.
- `crates/draw-types/`, `crates/draw-gfx/`, `crates/draw-sys/` — shared types, GPU
  backends, and the windows of Wayland, X11, Win32 and Android.
- `src/shell/` — the app: loop, input translation, rendering, toolbar, tablet interface.
- `scripts/check.sh` — all quality gates (fmt, clippy -D warnings, tests, docs).

## How to work

- Implement tasks with the `implement-task` skill (`/implement-task T04`).
  Process: `docs/process/Workflow.md`. Rust rules: `rust-skills` skill.
- Tests are written and committed **before** the code (SDD + TDD).
- One branch per task, one commit per workflow step.
- Architecture decisions are append-only ADRs (`docs/process/Decision Protocol.md`).
  Rollbacks are new ADRs plus `git revert` — never rewrite history.
- **Commits are authored by the user only: never add `Co-Authored-By` or mention any
  agent/AI in commits, PRs or docs.**
- Parallel work: `docs/process/Parallel Execution.md`. Only the integrator edits
  `Task Board`, `Decision Log`, `Feature Index`, `Learning Path`, `CHANGELOG.md`.
