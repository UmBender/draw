---
tags: [process]
---

# Quality Gates

All gates run with one command:

```sh
scripts/check.sh          # fmt check, clippy -D warnings (Linux and Windows target), tests, compile-fail tests of draw-types, docs
scripts/check.sh --fuzz   # same + long fuzz run (PROPTEST_CASES=20000)
```

On Windows, `scripts/check.ps1 [-Fuzz]` runs the same gates minus the
Linux-only ones (see [[#Windows]]).

| Gate | Command | Must |
|------|---------|------|
| Format | `cargo fmt --all -- --check` | no diff |
| Lint | `cargo clippy --all-targets -- -D warnings` | zero warnings (lint levels in `Cargo.toml` `[lints]`, see [[ADR-0010 Clippy lint policy]]) |
| Lint for Windows | `cargo clippy --target x86_64-pc-windows-msvc --workspace --all-targets -- -D warnings` (gate `clippy-windows`; skipped with the `rustup target add x86_64-pc-windows-msvc` line when the target is missing) | zero warnings: the Windows code type-checks from Linux ([[ADR-T187-7 Windows gates from Linux and on a Windows CI job]]) |
| Tests | `cargo test --workspace --all-targets --no-fail-fast` (runs every test program, so one red run lists every failing one; a failure still fails the script and stops the later gates) | all pass, including property tests; `tests/no_dyn.rs` fails on `dyn` outside the allow-list of [[ADR-T131-1 No dyn outside an allow-list]] |
| PDF feature | `cargo clippy -p draw --features pdf --all-targets -- -D warnings` (gate `clippy-pdf`) and `cargo test -p draw --features pdf --lib -- pdf` (gate `tests-pdf`) | zero warnings, all pass; a test that needs the PDFium library prints `skipped:` when it is not in `target/pdfium/`, where `bash scripts/pdfium.sh` puts it ([[ADR-T233-1 PDFium draws the PDF pages of the desktop behind a feature]]) |
| Docs | `cargo doc --no-deps` with `RUSTDOCFLAGS=-D warnings` | no broken intra-doc links |
| Fuzz | `PROPTEST_CASES=20000 cargo test --release --test fuzz` | no failure (see [[ADR-0009 Fuzzing with proptest]]) |
| Coverage | `bash scripts/coverage.sh` (needs `cargo-llvm-cov`; separate from `check.sh`, the `coverage` job of `ci.yml`) | line coverage of each `src/` module within 0.5 points of its value in `coverage-baseline.toml`; a rise is recorded with `scripts/coverage.sh --update` (T130) |
| E2E | `scripts/e2e.sh [--backend wayland\|x11\|all]` (Wayland needs `sway`, `wtype`, `grim`; X11 needs `Xvfb`, `xdotool`, ImageMagick `import`; separate from `check.sh`, nightly in CI) | every case passes on the backends run (see [[End-to-end tests]]) |
| Release | `scripts/release.sh X.Y.Z` | `check.sh --fuzz`, then e2e on Wayland and on X11, then `package.sh`; any failing step stops before packaging. `package.sh` called directly says it is not the release path. `--dry-run` prints the steps. |

## Limits

Every `cargo` step of `scripts/check.sh` leaves the desktop usable
([[ADR-T77-1 Test gates run in capped low-priority scopes]]). The values
are named at the top of the script.

| Limit | Value | Applied with |
|-------|-------|--------------|
| Build jobs | 1 in `check.sh` and `coverage.sh`, 3 in `e2e.sh` | `CARGO_BUILD_JOBS` |
| Test threads | 3 | `RUST_TEST_THREADS` |
| Memory | 1.5 GB (`1536M`) in `check.sh`, 1 GB in `e2e.sh`, no swap | `MemoryMax`, `MemorySwapMax` on a `systemd-run --user --scope` |
| CPU | 3 CPUs | `CPUQuota` on the scope |
| Priority | lowest | `nice`, `ionice` idle class, `CPUWeight=1`, `IOWeight=1` |

- A step that goes over the memory limit is stopped and `check.sh` fails
  with `<step> went over the 1536M memory limit`. Raise `MEMORY_MAX` only if
  the step really needs it.
- Without a usable `systemd-run --user` (CI runners), `check.sh` prints
  that the memory cap is not enforced and keeps the rest.
- A target dir never goes on `/tmp` here: it is a tmpfs, so its files
  count as memory.

## CI

GitHub Actions runs the same gates on every push and pull request
([[T73 Continuous integration on GitHub]]):

| Workflow | When | Jobs |
|----------|------|------|
| `.github/workflows/ci.yml` | push (any branch), pull request to `main` | `gates`: `scripts/check.sh` on stable, with the Windows target installed; `windows`: `scripts/check.ps1` on `windows-latest`; `coverage`: `bash scripts/coverage.sh`; `msrv`: `cargo check --all-targets --locked` on `rust-version` |
| `.github/workflows/nightly.yml` | daily 04:17 UTC, or *Run workflow* by hand | `fuzz`: `scripts/check.sh --fuzz`, uploads `tests/fuzz.proptest-regressions` on failure; `soak`: ignored soak tests; `e2e`: `scripts/e2e.sh`, uploads `target/e2e/` on failure; `perf`: ignored perf tests, report only |

- CI calls `scripts/check.sh`, so a new gate is added there, once.
- `rust-version` follows the latest stable
  ([[ADR-T73-1 Track the latest stable Rust]]); the msrv job, the
  packaging image and the README must agree with it (`tests/ci.rs`).
- A red nightly `fuzz` job leaves an artifact `fuzz-regressions`: add
  its new lines to `tests/fuzz.proptest-regressions` and fix the bug as
  a regression ([[Workflow#Bug fixes: regression step]]).
- Actions are pinned to commit SHAs (tag in a comment) and the token is
  read-only. To update an action, replace the SHA with the new tag's
  commit (`git ls-remote --tags https://github.com/<owner>/<repo>`).

## Windows

Windows tests run only on the `windows` CI job: a Windows task pushes its
branch for its red and green states (T187,
[[ADR-T187-7 Windows gates from Linux and on a Windows CI job]]).

- `scripts/check.ps1` runs `format`, `clippy`, `tests`, `docs` (and
  `fuzz` with `-Fuzz`) with the commands of `check.sh`; `tests/ci.rs`
  fails when the lists differ. Left out: `clippy-windows` (clippy on
  Windows already lints Windows), `compile-fail` (a bash script over
  Linux-only code) and the `systemd-run` caps ([[ADR-T187-6 Linux-only scope of the Linux decisions]]).
- The `scripts/check.ps1` step of the `windows` job has
  `timeout-minutes: 20` (the job keeps 60), so a hung test ends the run
  after 20 minutes. Runs that finished took 3 to 5 minutes (`tests/ci.rs`
  pins the limit).
- Linux-only code and tests carry `cfg(target_os = "linux")`; a test file
  that is Linux-only starts with `#![cfg(target_os = "linux")]`. The
  source guards (`unsafe_levels`, `unsafe_refs`, `no_dyn`) run on Linux
  only: the sources are the same.
- `.gitattributes` keeps LF on every text file and marks `png`, `ppm`,
  `ttf` and `otf` binary, so the goldens read the same on Windows.
- A path Windows cannot write (the `*` in the T152 note's name) is left
  out of the `windows` job's sparse checkout.

## Definition of Done (per task)

- [ ] Every `AC-n` in the spec has at least one passing test.
- [ ] Every bug fixed has a `regression_<ID>_<slug>` test (snapshot-based
      once T74 is done) committed red before the fix (see
      [[Workflow#Bug fixes: regression step]]).
- [ ] `scripts/check.sh` is green on the branch head.
- [ ] Coverage ratchet holds: no `src/` module fell, and a rise updated `coverage-baseline.toml` (`bash scripts/coverage.sh`, run by CI).
- [ ] Only files in *Files owned* were touched.
- [ ] Feature note + tutorial note written; learning-path position stated.
- [ ] New architecture choices recorded as ADRs.
- [ ] Commit history follows [[Commit Convention]] (one commit per step).
- [ ] Task note status is `review`.

## Code rules

Follow the `rust-skills` skill. Most relevant categories for this project:
`own-`, `err-`, `mem-`, `api-`, `num-` (floats/NaN!), `type-`, `pat-`,
`name-`, `test-`, `doc-`, `perf-`, `proj-`, `lint-`, `anti-`. Not relevant:
`async-`, `conc-`, `serde-`, `unsafe-` (`unsafe` only where [[ADR-T132-1 Workspace of five crates with unsafe levels]] lists it, checked by `tests/unsafe_levels.rs`; dependencies are checked by `tests/deps.rs`).
