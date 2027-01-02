---
title: Pipeline 3 audit and proposal
task: "[[T284 Independent evaluation in the batch]]"
date: 2027-01-01
status: decided
tags: [proposal]
---

# Pipeline 3 audit and proposal

The owner asked for this audit on 2027-01-01, and for its tasks to be created and run. Each
decision has an ADR that can be reverted.

## What draw needs

A canvas that opens at once and never loses a drawing, on Wayland, X11, Windows and Android,
with pen and touch, from one code base with almost no dependencies. Others rely on it: people's
files, and `study`, which compiles it as a library. So the order of care is files, platforms,
the library API, input latency, and then the speed of development.

## What is already strong

A pure core with fuzzing and snapshots, unsafe code confined and run under Miri and sanitizers,
real compositors in the end-to-end tests, versioned files with fixtures, a flight recorder and
a crash log. None of this changes.

## Holes

| # | Hole | Evidence | Task |
|---|------|----------|------|
| 1 | The first file each session reads is wrong | `CLAUDE.md` describes macroquad and `src/core/` | T286 |
| 2 | Living documents rot in silence | 77 of 284 paths broken, in 44 of 105 documents; `Architecture.md` describes miniquad | T286 |
| 3 | A gate that only CI runs turns `main` red after the merge | coverage failed in 7 of the 13 red CI runs since 2026-12-16 | T285 |
| 4 | Coverage fails when it *rises* | `coverage.sh` | T285 |
| 5 | Nobody is told that `main` is red | CI red since 2026-12-31 and nightly on 2027-01-01 | panel of the owner |
| 6 | The author approves the work | the runner only ran `check.sh`; no sandbox, no test audit | T284 |
| 7 | The process asks for the comments | 6,081 Arrange/Act/Assert markers, 2,243 lines with ids | T288 to T291 |
| 8 | Files too large to read | `app.rs` 5,009 and `editor.rs` 3,632 lines without tests; 27 over 1,000 | T292 to T295 |
| 9 | Breaking `study` goes unnoticed | pinned 107 commits behind, no check | T287 |
| 10 | The README offers downloads that do not exist | no GitHub release; 791 commits since 2.0.2 | T296 |
| 11 | A release cannot finish | the Windows workflow throws without signing secrets | T296 |
| 12 | Limits made for an old laptop | one build job, 1.5 GB | T284 |
| 13 | Coverage does not say if a test is strong; no advisory check | no mutation, no `cargo deny` | T297 |

## The new pipeline

1. **Spec** with criteria that name their tests, checked against the compatibility contract.
2. **Failing tests, then code**, in a sandbox.
3. **`task` stage** of the manifest: format, lints for Linux and Windows, tests, documents,
   comments, sizes.
4. **Independent evaluation**: every criterion run by a session that did not write it.
5. **`integration` stage** on `main`: coverage, both compositors, Android, `study`. `done`
   needs green evidence for that exact commit.
6. **CI** repeats it on clean machines and on Windows.
7. **`nightly`**: fuzz, soak, sanitizers, mutants, advisories, published addresses.
8. **`release` stage**: a draft from a tag, never a surprise.

Every control names the failure that justified it. One that catches nothing for two months is
removed or defended.

## Order

Gates first, then documents, then the compatibility contract, and only then the code: comments,
tests out, splits. Distribution and mutants last. Each step makes the next one safer.

## Sources

- [Anthropic: harness design for long-running apps](https://www.anthropic.com/engineering/harness-design-long-running-apps)
- [OpenAI: harness engineering](https://openai.com/index/harness-engineering/)
- [Self-evaluation in long loops (arXiv 2607.25152)](https://arxiv.org/abs/2607.25152)
- [Do AI-generated tests verify anything? (arXiv 2612.22284)](https://arxiv.org/html/2612.22284v1)
- [Redundant comments in generated code (arXiv 2605.13280)](https://arxiv.org/pdf/2605.13280)
- [Architecture claims in agent context files (arXiv 2611.29916)](https://arxiv.org/pdf/2611.29916)
- [State of harness engineering 2026](https://marmelab.com/blog/2026/09/24/the-state-of-ai-harness-engineering-2026.html)
