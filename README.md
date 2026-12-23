# mdi-convert

Converts a Microsoft Office Document Imaging (`.mdi`) file into a PDF/A-2u
file. MDI is the scanned-document format of Microsoft Office Document
Imaging (MODI). Its format is undocumented; mdi-convert reads it with its own
decoders and needs neither Microsoft software nor any C library.

One file in, one file out, per invocation. A conversion keeps:

- **The pages.** A vector page (a zlib-wrapped EMF drawing) becomes a vector
  page; a picture page becomes its exact pixels, with no resampling.
- **The text.** A vector page's text is real, searchable PDF text. A picture
  page carries the words MODI read from it as an invisible text layer.
- **Marks and notes.** Marks drawn on a page are drawn over it in the PDF, and
  the text of a text note is shown.
- **Dates.** The PDF's creation date is the MDI's own (TIFF tag 306 of the
  first page); when the file has none, it is the moment of conversion, and
  the report says so. The modification date is the moment of conversion.

mdi-convert also writes a **report**: the evidence a caller needs to decide
whether to trust the PDF (what was drawn, what was skipped, the fonts used,
a hash of every picture page's pixels). It reports evidence, never a verdict.

**Refusals are never a guess.** A file with any page the decoders do not
fully understand is refused as a whole: no PDF is written and the exit code
says so. Examples: a compression code never seen in an MDI, a container whose
offsets or lengths do not fit the file, a picture stream that does not end
exactly where it should, a page whose size cannot be worked out from the
file's own resolution tags. A wrong page size or a half-decoded page would
look right and be wrong, so there is no default and no partial output. Every
refusal has a code; the list is in [spec 0001 §7](specs/0001-mdi-to-pdf.md).
Every byte of an MDI is treated as hostile: lengths and offsets are checked
and sizes capped before anything is allocated.

The behavioural spec is [specs/0001-mdi-to-pdf.md](specs/0001-mdi-to-pdf.md);
what is inside an MDI, as measured, is
[specs/MDI-FORMAT.md](specs/MDI-FORMAT.md). The binary is also
self-documenting: run it with `--help`.

## Status

The current version is 0.2.0. Releases are tags named
`mdi-convert-<version>-<12-digit commit>` on the `dist` branch, with binaries for:

- macOS, Apple silicon (arm64)
- Linux x86-64 (static musl)
- Linux arm64 (static musl)

mdi-convert is built to support the lumento apps
([lumento.one](https://lumento.one)), which run it as a subprocess. It is a
standalone tool: anything that can run a binary and read a file can use it.

## Usage

```
mdi-convert [--report <report.json>] [--font-dir <dir>]... [--creator <text>] [--as-earlier <earlier.pdf>] <input.mdi> <output.pdf>
mdi-convert render --page <n> --dpi <d> [--font-dir <dir>]... <input.mdi> <output.png>
mdi-convert --help
mdi-convert --version
mdi-convert --describe
```

**Convert.** Writes `<output.pdf>`, which must not exist: mdi-convert never
overwrites (exit 4). It writes a temporary file beside the output and renames
it into place, so at the final name there is only ever nothing or the whole
file.

- `--report <report.json>` also writes the report, under the same
  never-overwrite rule. Without it, no report is written.
- `--font-dir <dir>` adds a directory to search for fonts the document uses
  (repeatable). The report says, for each font, whether it was embedded in the
  MDI, found on the system, found in a `--font-dir`, or replaced by a bundled
  Liberation font.
- `--creator <text>` sets the PDF's Creator field. The Producer is always
  `mdi-convert <version>`.
- `--as-earlier <earlier.pdf>` takes the moment of conversion from a PDF an
  earlier run made, instead of from the clock. The same MDI, creator, fonts and
  version then give the same bytes, so an existing PDF can be proved to be this
  file's by comparing. A file that names no such moment is passed over silently
  and the clock is used.

**Render.** `mdi-convert render` draws one page (1-based) to a PNG at the
given dpi, from the same drawing the PDF is made from but through a separate
rasteriser. It exists so a caller can compare the PDF, drawn by an unrelated
renderer, against it: two renderers agreeing is the check.

**Describe.** `mdi-convert --describe` prints one JSON document saying what the
converter takes (MDI, by its magic bytes), what it makes (PDF) and which checks
a caller can run on its output, each with the report field it reads. It reads
no file. Its fields are in [spec 0001 §4.4](specs/0001-mdi-to-pdf.md).

Nothing is written to stdout or stderr on success. On failure stderr holds one
line, prefixed `mdi-convert: `, and it never contains page text.

### Exit codes

| Code | Meaning |
|---|---|
| 0 | Converted (or rendered) |
| 1 | Internal error (a bug): message on stderr, no PDF |
| 2 | Usage error |
| 3 | Refused: the file cannot be converted ([spec 0001 §7](specs/0001-mdi-to-pdf.md)) |
| 4 | An output path already exists |
| 5 | Cannot read the input or write the output (file system) |

### The report

A JSON file, UTF-8, with a `report_version` (2), the converter contract it
meets (`contract`: 1), the `tool` and its `version`. It holds the input's size
and SHA-256; the result (`converted` or `refused`, and for a refusal its code,
page and detail); the output's size, SHA-256 and page count (`output`); the dates and where
the creation date came from; and one entry per page. A page's entry gives its
kind (`vector`, `ptc`, `ptc-grey`, `blcr`, `blct` or `g4`), pixel size and dpi,
how its text layer was made, the records and marks that were left out, the
text the page holds, the fonts asked for and the fonts used, and, for a
picture page, a SHA-256 of its decoded samples that a caller can compare
exactly with the picture read back from the PDF. The report holds the
document's page text, so it is written only to the path the caller gives. Its
fields are listed in [spec 0001 §5](specs/0001-mdi-to-pdf.md).

## Building

The build runs in a Docker image with the pinned toolchain
(`rust-toolchain.toml`). `scripts/cargo.sh` runs cargo inside that image,
copying the sources in, or runs it directly where Rust is already installed:

```
scripts/cargo.sh build --release
scripts/cargo.sh test
```

The targets are `aarch64-apple-darwin`, `x86_64-unknown-linux-musl` and
`aarch64-unknown-linux-musl`, all cross-linked by Zig (`cargo zigbuild`) in the
image. The dependencies are Rust crates with no C code of their own; the Linux
binaries link musl statically, and the macOS binary links only the system's
libraries (libSystem, libiconv). `MDI_CPUS` sets how many of Docker's CPUs a build may use and
`MDI_TARGET_VOLUME` the name of the Docker volume that holds the build output.

Some tests read real MDI files; they are marked `--ignored` and look in the
directory named by `MDI_TEST_MEDIA`. Those files are not part of this
repository.

## Releases and the licence record

A release is built from a clean, committed `main` whose `Cargo.toml` version
has been bumped:

```
scripts/build-release.sh
```

This builds all three targets into `packaging/` (gitignored) and writes, for
each, the **licence record** that [spec 0003](specs/0003-licence-record.md)
defines: every component linked into the binary, its licence, the licence
texts and the source. The build refuses a dirty tree and any record that is
incomplete. The macOS binary is cross-built in the Linux image with Zig, which
signs it ad hoc (Apple silicon needs a signature to run it); an app that
embeds it signs it again with its own identity.

```
mdi-convert/<arch>/mdi-convert                    # <arch>: macos-arm64, linux-x86-64, linux-arm64
third-party/mdi-convert-<arch>/entries.tsv        # one line per component, 6 fields
third-party/mdi-convert-<arch>/licenses/          # every licence text
third-party/mdi-convert-<arch>/source/            # source of the third-party components
BUILD_INFO.txt                                    # version, commit, toolchain, hashes, link evidence
SHA256SUMS                                        # covers every other file
```

Nothing in the record carries a date: the same commit builds the same record.

### Publishing to the `dist` branch

A release is published as one commit of `packaging/` on the orphan `dist`
branch, which is never merged into `main`:

```
scripts/publish-dist.sh
```

The commit is tagged `mdi-convert-<version>-<12-digit commit>` and both are
pushed. The script refuses a test build, an incomplete record, and a
`packaging/` whose `SHA256SUMS` does not match. Publishing the same build
again changes nothing; a tag that exists with other content is refused;
nothing is ever deleted or rewritten. The `dist` branch has the layout shown
above.

Callers pull a pinned release from `dist` ([spec 0002](specs/0002-release.md));
they never build this repository's code.

## Sources

The MDI format is undocumented. It was learned from black-box measurement of
real files and from the public specifications, papers and patents listed in
[specs/SOURCES.md](specs/SOURCES.md), which is the authoritative list. The
dated log of how each source was used is
[specs/PROVENANCE.md](specs/PROVENANCE.md). The main ones:

- S1: Microsoft, Office 2003 VBA reference, ["Compression
  Property"](https://learn.microsoft.com/en-us/previous-versions/office/developer/office-2003/aa203267(v=office.11)),
  which names the MDI compression codes.
- S5: Microsoft Open Specifications blog, ["Details of three TIFF tag
  extensions that MODI may write"](https://learn.microsoft.com/pt-pt/archive/blogs/openspecification/details-of-three-tiff-tag-extensions-that-microsoft-office-document-imaging-modi-software-may-write-into-the-tiff-files-it-generates).
- S6: Microsoft, [`[MS-EMF]` Enhanced Metafile Format](https://learn.microsoft.com/openspecs/windows_protocols/ms-emf),
  the drawing records inside vector pages.
- S7: H. S. Malvar, ["Fast Progressive Image Coding without
  Wavelets"](https://www.microsoft.com/en-us/research/wp-content/uploads/2016/02/PTC.pdf),
  DCC 2000: the Progressive Transform Codec, compression code 34720.
- S8: H. S. Malvar, [SPIE 2004, the PTC follow-up](https://www.microsoft.com/en-us/research/wp-content/uploads/2016/02/Malvar_SPIE04.pdf).
- S9: [US patent 6,771,828](https://patents.google.com/patent/US6771828B1/en) (Malvar, Microsoft): PTC as patented.
- S10: Microsoft, [`[MS-RDPRFX]` RemoteFX Codec Extension](https://learn.microsoft.com/openspecs/windows_protocols/ms-rdprfx),
  the RLGR entropy coder that 34720's substreams follow.
- S11: ITU-T [Recommendation T.832](https://www.itu.int/rec/T-REC-T.832-201906-I) (JPEG XR),
  the lapped transform and its overlap filters.
- S13: [US patent 6,477,280 B1](https://patents.google.com/patent/US6477280B1/en) (Malvar, Microsoft), adaptive run-length / Golomb-Rice coding.
- S14: [US patent 6,987,468 B1](https://patents.google.com/patent/US6987468B1/en) (Malvar, Microsoft), the shape of the coder's k rule.
- S16: [US patent 7,580,585 B2](https://patents.google.com/patent/US7580585B2/en) (Malvar, Microsoft), backward-adaptive Golomb/Rice rules.
- S26: [US patent 6,832,005 B2](https://patents.google.com/patent/US6832005B2/en) (Malvar, Microsoft), adaptive coding of bi-level images; names the "BLC" coder.
- S27: [US patent 7,317,838 B2](https://patents.google.com/patent/US7317838B2/en) (Simard, Renshaw, Malvar, Microsoft), the layout of `BLCT` pages.
- S60: Microsoft, ["Ink Serialized Format
  Specification"](https://download.microsoft.com/download/0/B/E/0BE8BDD7-E5E8-422A-ABFD-4342ED7AD886/InkSerializedFormat(ISF)Specification.pdf),
  the ink marks drawn on pages.
- S62: ITU-T [Recommendation T.6](https://www.itu.int/rec/T-REC-T.6-198811-I/en), Group 4 facsimile coding (compression code 4).
- S63: Microsoft, [`[MS-CFB]` Compound File Binary File Format](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-cfb/53989ce4-7b05-4f8d-829b-d08d6148375b),
  the compound files inside two of the page tags.
- S70: W3C Member Submission, ["Embedded OpenType (EOT) File Format"](https://www.w3.org/submissions/EOT/),
  the layout of the fonts embedded in an MDI.

## Licence

mdi-convert is licensed under either of the [Apache License, Version 2.0](LICENSE-APACHE)
or the [MIT license](LICENSE-MIT), at your option (`MIT OR Apache-2.0`), from
0.1.1 on; earlier releases carried no licence. Unless you explicitly state
otherwise, any contribution intentionally submitted for inclusion in this work
by you, as defined in the Apache-2.0 license, shall be dual licensed as above,
without any additional terms or conditions.

The third-party components compiled into each binary are under their own
licences, named in `entries.tsv`, with their notices and licence texts in each
release's `third-party/` directory.
