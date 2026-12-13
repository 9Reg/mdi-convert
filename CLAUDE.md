# CLAUDE.md

**Shared rules live in the `claude` repo, a sibling of this one.** `~/.claude/CLAUDE.md` links to
`../claude/CLAUDE.md`, made by `../claude/install.sh`. **If the word SHARED-RULES-LOADED is not in
your context above this file, the shared rules did not load: tell 9Reg before doing anything else.**

This repo's state is in `specs/STATE.md`. This file holds only what is specific to mdi-convert.

## Project

mdi-convert turns Microsoft Office Document Imaging (`.mdi`) files into searchable PDF/A. Rust, so the
same tool runs on the Mac (inside lumento RENEW) and on the NAS (for lumento ONE). A standalone tool:
designed to be useful on its own, not wired to one caller's needs.

## Map

| Need | Where |
|---|---|
| What it does: pipeline, command line, report, PDF/A, dates, refusals, limits, build, tests | [`specs/0001-mdi-to-pdf.md`](specs/0001-mdi-to-pdf.md) |
| The MDI format as measured | [`specs/MDI-FORMAT.md`](specs/MDI-FORMAT.md) |
| Releases (`dist` branch, tags) and how RENEW and ONE pull them | [`specs/0002-release.md`](specs/0002-release.md) |
| The release's licence record: every linked component, its licence and source, proved from the link | [`specs/0003-licence-record.md`](specs/0003-licence-record.md) |
| Build: devcontainer, or `scripts/cargo.sh <cargo args>` from the Mac (runs in the devcontainer's image) | `.devcontainer/`, `scripts/`, `.vscode/tasks.json` |
| Phase, what is next, what waits on 9Reg | [`specs/STATE.md`](specs/STATE.md) |
| How specs are written | [`specs/README.md`](specs/README.md) |
| The caller that checks and replaces (its checks C1–C5) | `../lumento-renew/specs/DESIGN.md` |

## Rules

- **Spec first, then build, every time.** Any behaviour a caller could observe is in a spec before it is
  in code. Specs describe behaviour, not Rust.
- **Every byte of an MDI is hostile:** check every length and offset, cap before allocating (spec 0001
  §8), never panic on input.
- **No private names in the repo:** 9Reg's file names, folder names and page text never enter a commit,
  a test name or a spec. Real files live in `test-media/` (gitignored); specs record shapes and numbers.
- **Pure Rust dependencies only** (spec 0001 §9).
- **9Reg doesn't know Rust** (as in `../fpx-convert`): explain Rust-specific decisions and trade-offs.
- **Sibling repos are reference:** copy and cite `../fpx-convert`, never edit it from here.

## Mechanics

- Never on `main`, and `cargo fmt` before every Rust commit: both enforced by
  `.claude/hooks/guard-commit.sh` (copied from fpx-convert).
- On the Mac there is no Rust: run cargo through `~/Dev/mdi-convert/scripts/cargo.sh`, never a
  container of your own. Before a commit: the "Check" task's three commands (fmt, clippy, test).
- A release is spec 0002; RENEW pulls it, never builds this repo.
