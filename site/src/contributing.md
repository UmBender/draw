# Contributing

```text
crates/draw-core/  pure logic: geometry, camera, shapes, document, undo history,
                   tools, snapping, keymap — unit-tested and fuzzed
crates/draw-gfx/   retained renderer and OpenGL ES 3.0 backend over `Gpu`
crates/draw-sys/   native Wayland and X11 window/input/GL backends
src/shell/         app loop, input translation, rendering, toolbar
tests/             fuzz harness (proptest), e2e suite and performance budgets
docs/              Obsidian vault: architecture, decisions, features, tutorials
```

The core consumes input events and exposes state; the shell only translates
input and draws. See [`docs/architecture/Architecture.md`](https://github.com/UmBender/draw/blob/main/docs/architecture/Architecture.md).

## Build from source

See [Install](install.md#build-from-source) for the Rust version and system
library headers.

## Quality gates

```sh
scripts/check.sh          # fmt, clippy -D warnings, tests, rustdoc
scripts/check.sh --fuzz   # plus 20 000 random input sequences
```

Performance budgets (hit-test, culling, stroke finish, snapping on a
10 000-shape document) run in release mode:

```sh
cargo test --release --test perf -- --ignored --nocapture --test-threads=1
```

## Workflow

Work follows the process in [`docs/process/Workflow.md`](https://github.com/UmBender/draw/blob/main/docs/process/Workflow.md):
one branch per task, specs and failing tests committed before the code, and
`scripts/check.sh` green before merging. Commit messages follow
[`docs/process/Commit Convention.md`](https://github.com/UmBender/draw/blob/main/docs/process/Commit%20Convention.md).

## Developer vault

[`docs/`](https://github.com/UmBender/draw/blob/main/docs/Home.md) is an
[Obsidian](https://obsidian.md) vault and the project's source of truth:

- [Task Board](https://github.com/UmBender/draw/blob/main/docs/tasks/Task%20Board.md) — every task, from bootstrap to release.
- [Decision Log](https://github.com/UmBender/draw/blob/main/docs/decisions/Decision%20Log.md) — append-only architecture decision records.
- [Feature Index](https://github.com/UmBender/draw/blob/main/docs/features/Feature%20Index.md) — one note per user-visible feature.
- [Learning Path](https://github.com/UmBender/draw/blob/main/docs/tutorials/Learning%20Path.md) — tutorials that rebuild the app step by step.
