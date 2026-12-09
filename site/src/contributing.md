# Contributing

## Build from source

Install Rust and the development headers listed under
[Build from source](install.md#build-from-source), then:

```sh
git clone https://github.com/UmBender/draw.git
cd draw
cargo build
cargo run --release
```

## Layout

```text
crates/draw-core/  pure logic: geometry, camera, shapes, document, undo history,
                   tools, snapping, keymap (unit-tested and fuzzed)
crates/draw-gfx/   retained renderer and OpenGL ES 3.0 backend over `Gpu`
crates/draw-sys/   native Wayland and X11 window/input/GL backends
src/shell/         app loop, input translation, rendering, toolbar
tests/             fuzz harness (proptest), e2e suite and performance budgets
docs/              Obsidian vault: architecture, decisions, features, tutorials
site/              this documentation site (mdBook)
```

## Quality gates

```sh
scripts/check.sh          # fmt, clippy -D warnings, tests, rustdoc
scripts/check.sh --fuzz   # plus 20 000 random input sequences
```

## Task workflow

One branch per task. The spec and the failing tests are committed before the
code, each step is one commit, and `scripts/check.sh` is green before
merging.

Everything else (tasks, architecture decisions, process, tutorials) is in the
developer vault: start at
[`docs/Home.md`](https://github.com/UmBender/draw/blob/main/docs/Home.md).
