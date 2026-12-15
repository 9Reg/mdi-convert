# STATE

**Phase:** 0.1.1 released (`mdi-convert-0.1.1-1fa159f727fd`, dist `70e9281`, 2026-12-13; 75/74/74 record lines); every kind decoded; all 509 local MDI files pass the media tests (2026-12-10).
Licence `MIT OR Apache-2.0` from 0.1.1 (9Reg, 2026-12-13: the same for mdi-convert, fpx-convert and spake2p);
0.1.0 was private. Third-party notices are a build step, Claude's to decide (spec 0003 §9, §12).

**`main`** holds the whole converter in Rust: the container, OLE2 and refusals; every raster coder (code 4,
34718 `BLCR`/`BLCT`, 34720); the PDF/A-2u writer (krilla 0.8.2 patched, `scripts/check-krilla.sh`) for picture
and vector pages; fonts (embedded, machine, bundled Liberation); the EMF drawing; marks (strokes, fills, notes'
RTF text, the picture's JPEG); the text layer; the report (§5) and `convert`; the command line (§4) with
write-beside on a NAS share; `render` (§4.2), one page to a PNG; the whole-file pre-pass; the licence record
(spec 0003); the release (spec 0002). Decoded, per kind: MDI-FORMAT; tests: spec 0001 §10.

## Next

0. **0.2.0:** `--describe` and report version 2 for RENEW's converter contract, merged (PR 3, 2026-12-14); the
   version is bumped on `mdi-77/release-0.2.0` (minor: a new `report_version`, spec 0002 §2). After its merge:
   build and publish the release (spec 0002 §2), then RENEW pulls it. 0.1.1's slow render test failed in debug
   builds (it passes in release); 0.2.0 ignores it in debug (`2e66f1e`).
1. Before a public release of the sources: the README's Sources section is the public list; `specs/SOURCES.md` is
authoritative (each source in `PROVENANCE.md` first).

## Waits on 9Reg

- Nothing.

## Rulings worth keeping (detail in spec 0001)

- Every MDI on 9Reg's disk must convert, none refused. The PDF is the goal: the best conversion, not tuning (2026-12-11).
- `render`'s time is bounded by its charge, ~0.5 ns a unit; tuning the weights and margins is Claude's to decide (2026-12-11).
- A refused file's report is empty; the pre-pass always runs; `render` does one page a run (2026-12-10).
- A killed process's temporary files are removed by RENEW (2026-12-10).
- With `--report` a kill between the two renames leaves the PDF (renamed first) whole beside the report's empty claim; spec 0001 §4.1 says so, and a test covers a fault after the first rename that finds another file at its name (Claude's call, 2026-12-15).
- Colour pages exact; text notes' text shown (2026-11-24); the input read whole (2026-12-03).
- The picture mark's 7,991 samples off is the bar (2026-12-05).

## Resume

Clone `mdi-convert` and `lumento-renew` beside `claude`, run `claude/install.sh`. `test-media/` is gitignored:
copy the 509 local MDI files in by hand, and the converter's keys (`test-media/mdi2tif/`, `test-media/vm-keys/`,
linked into `test-media/keys/<mdi name>.tif`), or the `--ignored` media tests skip.
Docker on a Mac: `export PATH=/Applications/Docker.app/Contents/Resources/bin:$PATH MDI_CPUS=6
MDI_TARGET_VOLUME=<a name of its own>`; run through `sh -c '...'` (zsh does not split variables):
`MDI_TEST_MEDIA=<repo>/test-media sh -c 'scripts/cargo.sh test --release --no-fail-fast --test <media test> --
--ignored --nocapture'`. `media_picture`'s `take_out_every_picture` wants a folder of one file: `--skip` it.
Builders: one `builder` a piece, in a worktree of its own, writing its notes as it goes; ~150K is one or two
pieces. Commit with `git -C <worktree>`, never after a heredoc in the same command.
