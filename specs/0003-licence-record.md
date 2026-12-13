# 0003 — The release licence record

**Status:** Accepted (2026-12-12), built and run (mdi-71). Decided by: Claude, from fpx-convert's
pattern; mdi-convert's own licence `MIT OR Apache-2.0` (§9, 9Reg 2026-12-13; private until then), and the notices for
code the crates took from elsewhere carried as a build step (§7, §11; mdi-72).
Adapted from fpx-convert's spec 0002 (`../fpx-convert/specs/0002-release-licence-record.md`), which
solved this for two static musl targets. Claude's calls are marked *(Claude's call)*.

## 1. Why

RENEW ships the macOS binary inside its Mac app; lumento ONE ships the two Linux binaries on the NAS.
Each must name, per binary, everything compiled into it, under which licence, with the licence texts
and the source. mdi-convert is built in its own repo, so its release build produces that record, and
publishes it on the `dist` branch beside the binaries (spec 0002).

## 2. Output layout

One release (`scripts/build-release.sh`, then `scripts/licence-record.py` in the build image) writes,
per `<arch>` (`macos-arm64`, `linux-x86-64`, `linux-arm64`):

```
mdi-convert/<arch>/mdi-convert
third-party/mdi-convert-<arch>/entries.tsv
third-party/mdi-convert-<arch>/licenses/<one file per licence text>
third-party/mdi-convert-<arch>/source/<tarballs>
BUILD_INFO.txt
SHA256SUMS
```

`BUILD_INFO.txt` (one for all targets) names the version and commit, the exact rustc, cargo, zig and
cargo-zigbuild versions (each checked against its pin), each binary's SHA-256, and the link evidence
of §6. `SHA256SUMS` covers every other file, `BUILD_INFO.txt` included. Nothing carries a date: the
same commit builds the same record, with one limit: mdi-convert's own source archive is gzipped by
the host's `git archive`, whose gzip output differs between git versions, so its SHA-256 (field 5 of
its line) can differ between machines.

## 3. `entries.tsv`

As fpx-convert's: one line per component, six tab-separated fields, no header — component; version
with how it ships (`0.18.1 (statically linked)`); licence (SPDX expression); the architecture;
SHA-256 of the source; source. The source is a bare file name (in `source/`), `crate:<name>
<version>` (crates.io; field 5 is the `Cargo.lock` checksum), or `url:<exact upstream tarball>`
(field 5 is its SHA-256), or, for mdi-convert's own line while it is private (§9),
`private:<archive name>` (field 5 is the archive's SHA-256; the archive is not shipped).

## 4. Which components get a line

Everything the final link of that binary is given, including an input that ends up contributing 0
bytes (fpx-convert's rule, 9Reg 2026-10-15); plus the data compiled into the binary. Crates come from
`cargo tree` for the target, so a crate whose code is all inlined or dropped still gets its line
(more than the link strictly needs, never less).

1. **mdi-convert itself**: its licence (§9); source `mdi-convert-<version>-<12-digit sha>.tar.gz` (in
   `source/` unless private, §9), a
   `git archive` of the commit, made on the host (the image copy has no `.git`) and checked in the
   image to hold, byte for byte, the files the build read (`Cargo.toml`, `Cargo.lock`,
   `rust-toolchain.toml`, `src/`, `vendor/`), the tooling that made the build and the record
   (`scripts/`, `.devcontainer/`), `LICENSES/` and the root licence files, so a record made by scripts that
   differ from the commit it names is refused.
2. **Every crate of `cargo tree -e normal,no-proc-macro --target <triple>`**, licence from its
   `Cargo.toml` (`/` read as ` OR `), source `crate:`. The macOS list adds `rustix`, `errno` and
   `libc` (the `F_FULLFSYNC` fallback, spec 0001 §9) to the two musl lists, which are the same.
3. **krilla, patched.** `vendor/krilla` is krilla 0.8.2 plus `vendor/krilla-0.8.2.patch`
   (`scripts/check-krilla.sh`), so it is not the crates.io crate: its source is
   `krilla-0.8.2-patched.tar.gz` in `source/`, made deterministically from the tree as built, the
   patch, and upstream's licence files. The published crate ships no licence file at its root; its
   `LICENSE_MIT`, `LICENSE_APACHE` and `NOTICE.md` are taken from its repository at the commit the
   crate was published from (`.cargo_vcs_info.json`, = tag `krilla-v0.8.2`), committed in
   `vendor/krilla-licence/` and pinned by SHA-256 in the script.
4. **krilla's ICC profiles** (four, `include_bytes!`, from saucecontrol/Compact-ICC-Profiles):
   `CC0-1.0`, text `vendor/krilla/icc/LICENSE`, source the krilla tarball.
5. **The Liberation fonts** (spec 0001 §3a): `OFL-1.1`, text `vendor/liberation-fonts/LICENSE`,
   source `url:` the 2.1.5 archive `scripts/check-liberation.sh` pins. BUILD_INFO counts the faces.

   For 4 and 5, the record reads every `include_bytes!` / `include_str!` in `src/` and
   `vendor/krilla/src/`. One rule says a named file does not ship: test code (a file named
   `tests.rs`, one under a `tests/` directory, or the body of an inline `#[cfg(test)] mod` at column 0,
   cut by its own braces) is skipped *(Claude's call)*; code after such a module is still read. Every other named file must be a Liberation face or a
   krilla ICC profile (anything else stops the build: it has no line), and must be found byte for
   byte in each binary; one that is not (stored compressed, say) stops the build.
6. **Rust's standard library as linked**, as fpx-convert: vendored crates.io crates as crate lines
   (checksums from the toolchain's `library/Cargo.lock`), the in-tree crates one "Rust standard
   library" line, an in-tree crate of another licence (`compiler_builtins`) its own; source `url:`
   the pinned `rustc-<version>-src.tar.xz`.
7. **The C runtime the link used.** Linux: zig's bundled musl 1.2.5 (`libc.a`, `crt*.o`), LLVM
   libunwind 18.1.6 and zig's compiler-rt, each with `url:` its upstream tarball. macOS: zig's
   compiler-rt only (libc and unwinding come from libSystem, §5).

A component that cannot be pinned to an exact version, licence and source stops the build.

## 5. The macOS binary and the system libraries

zig 0.13 links Mach-O with its own linker (not lld). The binary loads exactly
`/usr/lib/libSystem.B.dylib`, `/usr/lib/libiconv.2.dylib` and `/usr/lib/libcharset.1.dylib`, with no
rpath; the link reads only text stubs for them (zig's `libSystem.tbd`, cargo-zigbuild's
`libiconv.tbd`/`libcharset.tbd`, which hold no code). These are part of macOS: **named in
BUILD_INFO, not shipped, no line** *(Claude's call: the record lists what the binary carries; a
system library it loads at run time is the platform's)*. Any other load command, or an rpath, stops
the build.

## 6. Proving what the final link used

1. Each target is built in a fresh target directory with rustc's `-C save-temps` (keeps the objects
   the link reads) and `ZIG_VERBOSE_LINK=1` (prints the link command). Neither changes the code:
   both Linux binaries are byte-identical to a plain build; the macOS binary differs only in the 16
   bytes of its ad hoc signature's identifier, which is the link's output name
   `mdi_convert-<hash>`, cargo's metadata hash, moved by RUSTFLAGS (measured 2026-12-12). Accepted
   *(Claude's call)*: the shipped binary is the one the record's replay proves, and the calling app
   re-signs it with its own identity (spec 0002 §2), which replaces the identifier.
2. **Linux:** the `ld.lld` command is replayed with `-Map=`; the output must be byte-identical to the
   shipped binary, which ties the map to the real link. The map's per-input byte counts go to
   BUILD_INFO. `readelf -d` must show no dynamic section.
3. **macOS:** zig's linker refuses `-map`, so bytes per input are not counted. The link is replayed
   through `zig cc` with the same inputs (zig adds compiler-rt itself), then the same
   `rust-objcopy --strip-all` rustc ran, in the same container, to the same file name (the ad hoc
   signature's identifier is the file name); zig's printed link line must equal the build's but for
   `-o`, and the output must be byte-identical. A second replay with zig's `libcompiler_rt.a`
   replaced by an empty archive must be byte-identical too, and the archive still empty after it:
   that is the proof compiler-rt contributes 0 bytes. What this proves is that every input zig
   *prints* is covered. An input zig's Mach-O linker added internally without printing it would be in
   the build and in the replay alike, so byte-identity cannot show it; none is known for zig 0.13.
4. Every input on the link line must be one the record covers: an rlib of the crate list or the
   sysroot, mdi-convert's own objects, rustc's `symbols.o`, zig's musl, libunwind and compiler-rt
   (Linux), the three system libraries (macOS), each `-l` resolving to zig's or cargo-zigbuild's text
   stub (a `.dylib` or `.a` of that name in a search directory stops the build). Anything else stops
   the build, any `-l` on Linux included (a library by name that contributed 0 bytes would get no
   line).
5. zig's compiler-rt must contribute 0 bytes (map on Linux, the emptied replay on macOS), as in
   fpx-convert: the day it does not, someone looks at what came in.
6. The linked musl's `__libc_version` must equal the version recorded.
7. rustc, cargo (rustc's release number), zig and cargo-zigbuild must equal their pins; the
   upstream URLs and SHA-256s in the script are tied to them.

## 7. Code its crate's licence does not state

**The scan (fix round, 2026-12-12).** Every file of the 46 shipped packages (the three targets'
`cargo tree` lists together, krilla's patched tree and mdi-convert included; Rust's standard library
not, its `COPYRIGHT-library.html` ships) was searched, case-insensitive, for "taken from", "adapted
from", "based on", "port of", "derived from" and "copied from". Of 662 hits, those that name where
code came from are below; the rest are licence texts, changelogs, codes of conduct, tests, examples,
benches, or ordinary English ("derived from a pointer", "based on the size"). mdi-convert's own
`src/` names no foreign origin. The earlier scan (notes §2) had looked only for "port of / based on"
and copyright lines, and the notes said krilla's resvg code was not in `vendor/krilla/src`: it is.
A later review (mdi-72) found the six phrases miss ports that cite their source as "FT: <url>" or
"See <url>" (FreeType's, in read-fonts and skrifa, §11): a re-scan also searches those, and for
"freetype" and "harfbuzz" by name.

**Linked** is measured from the two musl link maps (lld `-Map`, input sections kept after
`--gc-sections`, x86-64 / arm64): *kept* = sections whose mangled name holds the crate and the
function or module; *none kept* = no section of its own on either target, so either dropped or
inlined into a caller, which the map cannot tell apart. macOS has no map (§6.3) and is built from
the same rlibs.

| crate | where | origin the source names | musl map |
|---|---|---|---|
| krilla 0.8.2 | `src/content.rs:1316`, `content_draw_path` (called at 275, 289, 307, 363: every path fill and stroke) | resvg, "Taken from resvg"; krilla's `NOTICE.md` (shipped): "available under the MPL license" | kept (2 / 1); see §11 |
| krilla 0.8.2 | `src/util.rs` (`Prehashed` 44, `SliceExt` 98, `GroupByKey` 114, `SipHashable` 136), CID-keyed font writing and PDF metadata writing (`src/text/cid.rs`, `src/serialize.rs`; no "taken from" comment, so the six-phrase scan missed them) | typst, Apache-2.0: named in krilla's `NOTICE.md` (shipped) | not measured |
| krilla 0.8.2 | `src/text/glyph/bitmap.rs:37`, `draw_glyph` | vello, "Adapted from vello" (named in `NOTICE.md`) | none kept |
| subsetter 0.2.6 | `src/cff/` (`argstack.rs:7`, `cid_font.rs:12`, `dict/mod.rs:5`, `dict/font_dict.rs:15`, `dict/private_dict.rs:12`, `dict/top_dict.rs:13`, `index.rs:7`, `mod.rs:345`, `number.rs:60, 291`, `sid_font.rs:15`), `src/hmtx.rs:11`, `src/name.rs:98` | ttf-parser; the crate's own `NOTICE` (shipped) names these parts and carries ttf-parser's MIT text | kept (cff 131 / 118, hmtx 1 / 1, name 6 / 6) |
| subsetter 0.2.6 | `src/cff/charstring.rs:14` | fonttools, "Adapted from" | kept (7 / 7) |
| write-fonts 0.48.1 | `src/graph/splitting.rs:3` (module), `src/graph.rs:1062` `try_splitting_subtables` | HarfBuzz's hb-repacker | kept (32 / 32, 1 / 1) |
| write-fonts 0.48.1 | `src/graph.rs:607` `assign_spaces_hb`, `:812` `try_isolating_subgraphs`, `src/graph/splitting/mark2base.rs:246` | HarfBuzz's hb-repacker | none kept |
| write-fonts 0.48.1 | `src/tables/glyf/simple.rs:87` `compute_point_deltas` | rust-font-tools (Simon Cozens) | kept (1 / 1) |
| write-fonts 0.48.1 | `src/round.rs:9-10` `ot_round`; `src/tables/gvar/iup.rs:159` | rust-font-tools, in turn fonttools; fonttools | none kept |
| write-fonts 0.48.1 | `src/util.rs:5` `MultiZip`; `src/hex_diff.rs:3` | a Stack Overflow answer (55292215); pretty_assertions | none kept |
| tiny-skia 0.12.0 | `src/wide/*.rs:6` (six files) | Lokathor/wide, the comment says "(Zlib)" | kept (13 / 13) |
| tiny-skia-path 0.12.0 | `src/stroker.rs:7` | Skia's `SkStroke.cpp` (tiny-skia's `LICENSE` carries Google's line) | kept (24 / 23) |
| tiny-skia 0.12.0 | `src/path64/mod.rs:133` `cbrt_5d` | Kahan's cbrt | none kept |
| miniz_oxide 0.9.1 | `src/deflate/stored.rs:32` `compress_stored` | miniz (the crate is a port of miniz) | kept (1 / 1) |
| zune-jpeg 0.5.15 | `src/mcu.rs:576` | stb_image ("derived from stb"), see below | kept (mcu 8 / 7) |
| kurbo 0.13.1 | `src/svg.rs:18` (lyon); `src/cubicbez.rs:277, 324, 809` (fonttools cu2qu); `src/moments.rs:47` (fontTools momentsPen); `src/quadbez.rs:274` (a blog, "with permission"); `src/common.rs:746` (pomax's coefficient tables); `README.md:59` (lyon_geom) | as listed | none kept |
| read-fonts 0.39.2 | `src/collections/int_set/sparse_bit_set.rs:60` (the W3C IFT spec's algorithm); `src/tables/glyf.rs:427` `resolve_coords_len` (ttf-parser) | as listed | none kept |
| hashbrown 0.17.2 | `src/control/group/generic.rs:107` `match_tag` (Stanford bit hacks); `src/lib.rs:1` (a port of Google's SwissTable) | as listed | `match_tag` none kept; the crate is linked |
| indexmap 2.14.2, smallvec 1.16.6 | `src/util.rs:78`, `src/lib.rs:258`; `src/lib.rs:2558` `SetLenOnDrop` | Rust's standard library | none kept |
| ryu 1.0.23 | `src/lib.rs:16` | Ulf Adams' ryu, see below | linked |
| skrifa 0.42.1, read-fonts 0.39.2 | FreeType, §11 | FreeType | kept, §11 |
| rustix 1.1.6, errno 0.3.15, libc 0.2.191 (macOS only) | rustix `src/path/arg.rs:963, 1024`, `src/backend/libc/io/syscalls.rs:194`, `src/weak.rs:1`, `src/fs/seek_from.rs:1` (Rust's std; its shipped `COPYRIGHT` says so), `src/types.rs:3` (libc); errno `src/unix.rs:3` (Rust's std); libc `src/macros.rs:1084` (bytemuck), `src/types.rs:35`, `src/primitives.rs:4` (Rust) | as listed | no map on macOS; the three crates are on its link line |

Not compiled for any shipped target: libc's `src/unix/linux_like/mod.rs:1727` (`_IOC`, "adapted
from" the Linux kernel's `rust/kernel/ioctl.rs`), its uclibc and QNX files (libc ships only on
macOS), rustix's `maybe_polyfill/no_std` (built with `std`).

Before this scan: tiny-skia's Skia port carries Google's line in its own `LICENSE`; ryu's port is
under the licence the crate declares; zune-jpeg's stb_image-derived table is public domain or MIT,
nothing added *(Claude's call)*. krilla's `NOTICE.md` and subsetter's `NOTICE` are shipped with
their crates' licence files. No feature guard like fpx-convert's jpeg-encoder one: the scan covered
whole crates, whatever the features *(Claude's call)*.

**What the record carries** *(Claude's call; notices are a build step, 9Reg 2026-11-22)*. The safe
reading of every row compiled for a shipped target ("kept", "linked", "not measured" and "none kept":
the map cannot tell dropped from inlined): each origin's licence text with its copyright line, unless
already shipped. `ORIGINS` in `scripts/licence-record.py` gives each one line per crate it is in,
component `<origin> (in <crate>)`, version `as in <crate> <version>`, the origin's licence, the
crate's source; its texts are the upstream files, fetched at a tag or commit and pinned by SHA-256
(as §4.3), and a NOTICE written here (which code, whose, the URL), in `vendor/notices/<origin>/`,
shipped as `licenses/<origin>-<file>`. A crate named there linked at another version stops the build.
Lines: FreeType (skrifa, read-fonts, §11), resvg `MPL-2.0` and vello (krilla), ttf-parser
(read-fonts), fonttools (write-fonts, kurbo), HarfBuzz `MIT-Modern-Variant`, rust-font-tools
`Apache-2.0` and Stack Overflow 55292215 `CC-BY-SA-4.0` (write-fonts), wide `Zlib` (tiny-skia), lyon
(kurbo), Abseil SwissTable `Apache-2.0` (hashbrown 0.17.2, and std's 0.17.1), Ryu (C) (ryu).
Already shipped: ttf-parser and fonttools in subsetter (its `NOTICE`); Skia in tiny-skia (its
`LICENSE`); miniz in miniz_oxide (its `LICENSE` holds miniz's lines); typst in krilla (the same
Apache-2.0 text as krilla's, no copyright line in typst's `LICENSE`, and typst's `NOTICE` covers none
of the parts krilla took; krilla's `NOTICE.md` names them); bytemuck in libc (bytemuck's own line);
Rust's std (its `COPYRIGHT-library.html`); libc in rustix (libc's line). Nothing owed: the Stanford
bit hacks ("in the public domain"), Kahan's cbrt (one constant, through Skia), the W3C IFT algorithm (the spec gives its decoding as prose steps, not code, so a port copies no
expression; the page is under W3C's permissive document licence),
kurbo's malczak blog code ("with permission", no licence), pomax's tables ("you don't even have to
credit me"; numbers); not compiled: pretty_assertions (`#[cfg(test)] mod hex_diff`). Every URL, pin
and read date is in the NOTICE files; texts read 2026-12-13.

## 8. Licence texts

`licenses/` holds each crate's own licence files (`LICEN*`, `COPYING*`, `COPYRIGHT*`, `NOTICE*`,
`UNLICENSE*` at its root), named `<crate>-<version>-<file>` and checked per crate and version (one
version's text never stands in for another's); krilla's upstream three; the ICC `LICENSE`; the
Liberation `LICENSE`; Rust's `COPYRIGHT-library.html` and MIT and Apache-2.0 texts; musl's
`COPYRIGHT`, libunwind's `LICENSE.TXT`, zig's `LICENSE` plus LLVM's for compiler-rt; and
mdi-convert's own. **The build stops if any line's licence has no text** among that component's
files (an `OR` needs one alternative, `AND`/`WITH` every part; an unknown identifier stops it). Each
identifier has phrases its text must hold and phrases it must not, so that MIT is not met by BSL-1.0's
or Unicode-3.0's text, 0BSD not by ISC's, the AGPL not by GPL-3.0's. A licence exception
(`LLVM-exception`) is legal only after `WITH`, and only after the licence it is written for; the
legacy `/` mixed with `AND`, `WITH` or parentheses is refused. `licence-record.py --self-test` runs
these cases (in the image).

## 9. mdi-convert's own licence

**Set: `MIT OR Apache-2.0`, from 0.1.1 (9Reg, 2026-12-13),** the same as spake2p and fpx-convert:
`license` in `Cargo.toml`, `LICENSE-MIT` and `LICENSE-APACHE` at the root, `LICENSES/` deleted. A
release takes the declared path below. Releases up to 0.1.0 were private (9Reg, 2026-11-22); the
private path stays in the script for a build whose `Cargo.toml` has no `license`.

While `Cargo.toml` has no
`license`, a release is a real release: mdi-convert's line carries `LicenseRef-mdi-convert-private`,
its text is `LICENSES/LicenseRef-mdi-convert-private.txt` (checked to hold exactly "mdi-convert. All
rights reserved. No licence to this software is granted." and "This covers mdi-convert's own code
only; the third-party components named in entries.tsv are under their own licences."), shipped as
`licenses/mdi-convert-LicenseRef-mdi-convert-private.txt`, and its own source archive is not put in
`source/`: field 6 is `private:<archive name>`, field 5 that archive's SHA-256 (§3). Every other
component ships as before. Setting `license` in `Cargo.toml`, with a licence file at the root
(`scripts/cargo.sh` copies the root licence files into the image), switches to the declared path:
that expression, that file, and the archive in `source/`. To set a licence: add `license` and the root
file, and delete `LICENSES/LicenseRef-mdi-convert-private.txt` (whose text says no licence is granted).
`LICENSES/` is then neither required nor shipped nor in the source archive, and the build stops if
the private text is still there beside a `license`. (Proven: a scratch clone with `license` set, a
root file and `LICENSES/` deleted passes the record step; notes, "Fix round".) The private text covers
mdi-convert's own code only; the third-party components are under their own licences (its second
sentence, and BUILD_INFO's private paragraph).

For a test build only, `MDI_LICENSE_FOR_TEST=<expression>` and `MDI_LICENSE_FILE_FOR_TEST=<its text>`
stand in; BUILD_INFO then says **TEST BUILD**, and `scripts/publish-dist.sh` refuses it.

## 10. Publishing

`scripts/publish-dist.sh` (spec 0002 §2) publishes `packaging/` only if BUILD_INFO is not a TEST
BUILD, every target has its `entries.tsv`, `SHA256SUMS` checks and covers `BUILD_INFO.txt`, and
every mdi-convert line carries the licence `Cargo.toml` declares at the commit, or, when it declares
none, `LicenseRef-mdi-convert-private` with no mdi-convert archive in `source/` (so a test build with
its marker removed is still refused). It reads `license` with `tomllib` (single or double quotes), and
refuses a `packaging/` holding any file `SHA256SUMS` does not list (itself excepted) or any listed file
whose hash differs.

## 11. Measurements and findings (2026-12-12)

Full release build in the image, no test variables (the private release of §9; notes, "Proof runs"
and "Fix round"): **75 lines for macos-arm64, 74 for each Linux target** (macOS adds rustix, errno and
libc, and has no musl or libunwind line; 15 of each count are the `ORIGINS` lines of §7). Own line
`LicenseRef-mdi-convert-private`, source `private:<archive name>`, nothing of mdi-convert in `source/`;
every line has its text; the replays byte-identical as before. Refusals proven: a test build, a
missing record (at publish), `license` set without a root file, an unknown linker input, a licence
named without its text. With no licence the build is no longer refused: it is the private release.
*(mdi-71, 2026-12-12, kept as history: with the test licence, 60 lines for macos-arm64, 59 for each
Linux target, before the notices.)*

**skrifa's FreeType-derived code is linked; the record carries the FTL** *(Claude's call; notices are
a build step, 9Reg 2026-11-22)*. skrifa 0.42.1 and read-fonts 0.39.2
(Google's fontations, krilla's font reader) declare `MIT OR Apache-2.0` and ship only those two texts,
but parts of skrifa say they are "Based on" or a "Direct port of" FreeType sources (FreeType is
dual-licensed: its `LICENSE.TXT` offers "The FreeType License, found in the file `docs/FTL.TXT`" or "The
GNU General Public License version 2, found in `docs/GPLv2.TXT` (any later version can be used also) for programs which already use the GPL. Note that the FTL is
incompatible with GPLv2 due to its advertisement clause.", read at a mirror of FreeType's repository, https://skia.googlesource.com/third_party/freetype2/+/670d0b2121d7c3f91137c0da2d0deab199684691/LICENSE.TXT;
freetype.org's licence page names "version 2" without "or later", https://freetype.org/license.html.
The FTL asks of a binary that its documentation say "the software is based in part of the work of
the FreeType Team" and suggests "Portions of this software are copyright © <year> The FreeType
Project (www.freetype.org). All rights reserved.", https://fuchsia.googlesource.com/third_party/freetype2/+/main/docs/FTL.TXT.
fontations ships no NOTICE and no word on FreeType's licence was found in its repository, README or
issues; its README says skrifa's purpose is "to replace FreeType in Google applications",
https://github.com/googlefonts/fontations/blob/main/skrifa/README.md; all read
2026-12-12): the TrueType bytecode interpreter (`outline/glyf/hint`, from `ttinterp.c`,
`ftcalc.c`), the autohinter (`outline/autohint`, from `autofit`), and the CFF hinter
(`outline/cff/hint.rs`, from `psaux/pshints.c`). The musl link maps keep all three: on x86-64 about
61 KB of `glyf::hint`, 87 KB of `autohint` and 338 KB of `cff::hint` (lower bounds; some is inlined
elsewhere). The macOS binary is built from the same rlibs. Whether mdi-convert ever runs that code
(krilla draws outlines unhinted, as far as read) was not measured. The question is whether the
record must carry FreeType's licence for those parts (as fpx-convert would have had to for
libjpeg-turbo's). Taken the safe way: lines "FreeType (in skrifa)" and "FreeType (in read-fonts)"
(read-fonts 0.39.2: the PostScript/CFF charstring interpreter and number parser, `src/ps/`, from
`psaux/psintrp.c`, `cff/cffparse.c`, `base/ftcalc.c`; the TrueType bytecode decoder and opcode table,
`src/tables/glyf/bytecode/`, from `ttinterp.c`; variation handling, `src/tables/variations.rs`, from
`ttgxvar.c`; its files cite FreeType as "FT: <url>" or "See <url>", which the six-phrase scan of §7
would not catch; §7 now adds them to the scan), licence `FTL`, text FTL.TXT
from FreeType's own repository at tag VER-2-13-3 (commit 42608f77, whose sources say 1996-2024),
https://gitlab.freedesktop.org/freetype/freetype/-/raw/42608f77f20749dd6ddc9e0536788eaad70ea4b5/docs/FTL.TXT
(read 2026-12-13), and `freetype-NOTICE` holding the credit "Portions of this software are copyright ©
2024 The FreeType Project (www.freetype.org). All rights reserved.", which the build checks.

**krilla's `content_draw_path` is "Taken from resvg"; the record carries MPL-2.0** *(Claude's call;
notices are a build step, 9Reg 2026-11-22)*. krilla 0.8.2's
`src/content.rs:1315-1316` opens `content_draw_path` with `// Taken from resvg`; it is called at
`content.rs:275, 289, 307, 363`, the path fill, stroke and draw that mdi-convert's vector marks go
through, and the musl link maps keep it. It is about 40 lines, mostly a quadratic-to-cubic
conversion. krilla's `NOTICE.md`, which the record ships, says the contents of `content_draw_path`
are taken from resvg, "available under the MPL license". krilla declares `MIT OR Apache-2.0`, and the
record carries those two texts and no MPL-2.0 text. MPL-2.0 (text: https://www.mozilla.org/en-US/MPL/2.0/, sections 3.1 and 3.2) is a per-file licence: shipping covered
code in executable form asks that its source be available to the recipients and that they be told of
the MPL. The file is covered, not only the function (§1.10(b)), and mdi-convert's patch modifies it, so the
file as compiled is the one to offer; RENEW's users get `licenses/` and not `source/`, so the file
itself ships there. resvg was MPL-2.0 until its 0.45.0 (2025-02-26), whose CHANGELOG says "the license of this project
changed from `MPL-2.0` to `Apache-2.0 OR MIT`", after every contributor was asked to relicense past and
future contributions (resvg issue #838, opened 2024-10-29, declared complete 2024-11-11); the issue
says the change "does not (and cannot) remove the licenses for previous releases and commits", so
resvg 0.44.0 and earlier stay MPL-2.0 (https://raw.githubusercontent.com/linebender/resvg/main/CHANGELOG.md,
https://github.com/linebender/resvg/issues/838). krilla's `NOTICE.md` still says MPL at its
`krilla-v0.8.2` tag and on `main` (https://raw.githubusercontent.com/LaurenzV/krilla/krilla-v0.8.2/NOTICE.md,
https://github.com/LaurenzV/krilla/blob/main/NOTICE.md);
which resvg version the method came from was not found (all read 2026-12-12). In #838 resvg's original
author (RazrFalcon) and krilla's author (LaurenzV) both agreed on 2024-10-29; who wrote the method in
resvg was not checked. Taken the safe way: a line "resvg (in krilla)", licence `MPL-2.0`, source
krilla's tarball; text resvg's `LICENSE.txt` at tag v0.44.0, the last MPL release,
https://raw.githubusercontent.com/linebender/resvg/ebb3984ef00afd9dc0b493a38f5b163baa41c4d5/LICENSE.txt
(read 2026-12-13); `resvg-NOTICE` says the covered file is `src/content.rs`, modified by mdi-convert's
patch (it adds an import and `draw_stencil`; `content_draw_path` itself is unchanged from krilla 0.8.2
on crates.io), and that the source of the file as compiled ships beside the notice as
`licenses/resvg-krilla-content.rs`: the patched `vendor/krilla/src/content.rs`, taken from the tree
that was built, listed in `SHA256SUMS`, and checked byte for byte against that tree and against the
member of `krilla-0.8.2-patched.tar.gz` (which also holds the patch).

## 12. Decided by Claude

- fpx-convert's calls carry over unchanged: one "Rust standard library" line; the conservative `AND`
  readings of `compiler_builtins`, libunwind (`Apache-2.0 WITH LLVM-exception AND (NCSA OR MIT)`)
  and zig's compiler-rt (`MIT AND Apache-2.0 WITH LLVM-exception`); 12-digit short SHAs.
- The macOS system libraries named, not shipped (§5).
- No feature guard (§7); zune-jpeg's stb_image table needs no notice (§7).
- The macOS binary's signature identifier, moved by `-Csave-temps`, accepted (§6.1).
- The ICC profiles and the Liberation faces named in the source must be found byte for byte in each
  binary, or the build stops (§4).
- krilla's licence texts from its repository at the published commit, committed and pinned (§4.3),
  since the published crate has none.
- Third-party notices (§7, §11): one line per origin and crate, pinned upstream texts plus a NOTICE
  written here; the FTL (not the GPL) for FreeType; MPL-2.0 for resvg's code; std's hashbrown given
  the Abseil line too; CC BY-SA 4.0's text from Creative Commons' cc-legal-tools-data repository.
- The private case (§9): the text in `LICENSES/` (the REUSE layout for a `LicenseRef-` text), checked
  byte for byte; mdi-convert's line names its archive as `private:<name>` with its SHA-256, so the
  record still pins the exact source without publishing it; `MDI_LICENSE_FILE_FOR_TEST` without
  `MDI_LICENSE_FOR_TEST` is refused; `publish-dist.sh` also refuses a private build with an
  mdi-convert archive in `source/`.
- The covered file of resvg's MPL-2.0 ships in `licenses/` (`resvg-krilla-content.rs`), since RENEW
  takes `licenses/` and `entries.tsv` and never `source/`; the build checks it byte for byte (§11).
- krilla's patched files that are typst-derived (`src/serialize.rs`, `src/text/cid.rs`): Apache-2.0
  §4(b) wants change notices in modified files when source is distributed. The binary ships no source;
  the patched-krilla archive in `source/` holds `krilla-0.8.2.patch` (every change, by file and hunk),
  which is the change notice; nothing further is added to those files.
- `LICENSES/` is optional once `Cargo.toml` has a `license`; the private text must then be deleted (§9).
