# 0002 — Releases and how callers pull them

**Status:** Accepted (2026-11-22). Decided by: Claude, from the fpx-convert pattern lumento ONE already
uses (`../fpx-convert/scripts/publish-dist.sh`); not objected to by 9Reg.

## 1. Who does what

- **mdi-convert releases out; callers pull a pinned release.** A caller never builds or edits this repo's
  code. A change here is made on a branch here, merged, released; then each caller pulls that release as
  its own change.
- Either 9Reg (VS Code: Terminal → Run Task) or Claude, when asked, runs the same scripts.

## 2. A release

1. On `main`, clean and equal to `origin/main`, with `version` in `Cargo.toml` bumped (semver: a change a
   caller must adapt to, such as a new `report_version`, is a minor bump while below 1.0).
2. **Build release** (`scripts/build-release.sh`): all three targets into
   `packaging/mdi-convert/<arch>/mdi-convert`, `<arch>` = `macos-arm64`, `linux-x86-64`, `linux-arm64`,
   each with its licence record in `packaging/third-party/mdi-convert-<arch>/` (entries, licence texts,
   sources; **spec 0003**); `packaging/BUILD_INFO.txt` (first line `mdi-convert <version>`, then the
   commit, the toolchain and the link evidence); `packaging/SHA256SUMS`. Refuses a dirty tree, and any
   build whose record is incomplete.
3. **Publish release** (`scripts/publish-dist.sh`, refuses a TEST BUILD or a missing record):
   `packaging/` as one commit on the orphan branch
   `dist`, tagged `mdi-convert-<version>-<12-digit commit>`, both pushed. Publishing the same build again
   changes nothing; a tag that exists with other content is refused. Nothing is ever deleted or
   rewritten.

The macOS binary is cross-built in the Linux image with Zig (no Apple SDK; Zig's linker signs it ad hoc,
which Apple silicon needs to run it). The calling app signs it again with its own identity when it
embeds it.

## 3. Pulling

- **RENEW:** `lumento-renew/scripts/update-mdi-convert.sh [tag]` (VS Code task "Update mdi-convert to the
  newest release"): the newest tag by date unless one is named; takes only the macOS binary,
  `BUILD_INFO.txt` and `SHA256SUMS`, checks the binary's SHA-256, writes `Vendor/mdi-convert/` and its
  `TAG`, and prints old → new. Committed in RENEW on a branch.
- **ONE:** pulls the Linux binaries from the same tags, as it pulls fpx-convert's.
