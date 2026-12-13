# Provenance: how the MDI format was learned

This is the record of every source used to learn the MDI format and build mdi-convert's decoder:
what was used, when, what for, and what was withdrawn. It is kept as the work happens, entry by entry,
and is never edited after the fact except to add a correction, which is dated. If anyone asks how the
decoder was made, this file and the commits it names are the answer.

## The method (clean room)

The decoder is written only from:

1. **The bytes of MDI files**: 9Reg's own files, or files someone has published for anyone to use.
2. **Published documents**: specifications, papers and patents, listed with their links in [`SOURCES.md`](SOURCES.md).
3. **What Microsoft's own software outputs**, used only as a black box: give it a file, compare its
   output with ours. Its binaries are **never disassembled, decompiled or patched**, and never
   redistributed (its licence forbids all three; [`probes/wine-mdi2tif/`](../probes/wine-mdi2tif/README.md)).

It is never written from another party's decoder, code, binary or output, and never from an online
conversion service. One exception, ruled by 9Reg (2026-11-24, below): the ISF code tables in Microsoft's published .NET
ink code, for that use only. A source outside these three is recorded here, withdrawn, and every result that came
from it is either deleted or re-derived from allowed sources (2026-11-23, below).

Reading a file format to interoperate with it is lawful (see lumento-renew `specs/SCOPE.md` §Legal). MDI
is not encrypted, so no anti-circumvention rule applies.

## Privacy

9Reg's files are private documents. This record, the specs and the probes name them only by their
renamed form in the gitignored `test-media/` (`sample-…`, `reference-…`) and record shapes and numbers,
never names, folders or page content.

## Log

**2026-11-22: the vector code 34719.** Measured from the bytes of three of 9Reg's MDI files (first in
lumento-keep, `specs/drawer-rev3/FORMATS-B.md` §9.1; MDI-FORMAT §1–5). Microsoft's published `[MS-EMF]`
specification used to read the EMF records. Rendered with LibreOffice to check (MDI-FORMAT §7).

**2026-11-22: the collection count.** `lumento-renew/tools/count_tiff_mdi.py` read only the headers and
IFDs of 9Reg's files (MDI-FORMAT §8).

**2026-11-22: first answer key for 34720 (`reference-34720-1`).** One of 9Reg's own MDI files and a PDF
9Reg made of the same document himself on Windows in 2006 (PScript5 → Acrobat Distiller 5.0). The PDF
holds one lossy 150 dpi JPEG, so it supports correlation, not exact pixel checks. Allowed: his own
file, his own output from his own software.

**2026-11-23: raster samples.** The count tool's `--samples` copied 9Reg's MDI files holding codes
34718 and 34720 into `test-media/`, renamed (MDI-FORMAT §9).

**2026-11-23: an online converter's output, used and withdrawn.** 9Reg converted one of his own
non-personal MDI files (now `reference-34718-1.mdi`: one 34720 page and one 34718 page) with the
online service Zamzar, to get a lossless answer key. Commit `c79802e` (merged in PR #6) recorded it
as one. The same day, Zamzar's terms of service (s.19.4) were read: they forbid using what the service
gives you to compete with it, and mdi-convert does the same job. What happened, in order:

- The study agent of that session had extracted the PDF's two images and run probes that compared
  decoded values with their pixels.
- On withdrawal, the agent deleted the extracted images, the pixel dumps, the six probes that read
  them, and the notes built on their pixels. It then re-checked the band orientation (bands are
  stored bottom-up) against the 2006 JPEG alone (correlation 0.86 bottom-up against 0.01
  top-down).
- The PDF was moved out of `test-media/` and out of the repos. The MDI file stays: it is 9Reg's own.
- The results committed in `probes/ptc-34720/` and MDI-FORMAT §10 come from MDI bytes and the 2006
  JPEG only. The coder constants were fitted on a test that reads only the MDI's own bits (a stream must
  decode cleanly to its end), not on pixels.

From then on, no online conversion service is a source.

**2026-11-23: published sources for 34720.** The marker `PTC+MSHM` was found in a forum thread about
Xbox 360 screenshots (XeNTaX). It led to Microsoft Research's Progressive Transform Codec: Malvar,
"Fast Progressive Image Coding without Wavelets" (DCC 2000); Malvar, SPIE 2004; US patent 6,771,828.
The entropy coder was recognised by its likeness to RLGR as Microsoft publishes it in the RemoteFX
codec specification `[MS-RDPRFX]`. The papers were read and are not committed (they are not ours to copy); MDI-FORMAT's Sources
cite them.

**2026-11-23: public MDI files from archive.org.** Item `mdi_images_20240815` holds MDI files using
34720, each beside a TIFF. Three small pairs were downloaded. Their MDI header bytes gave two facts: the
tile width rule for narrow images and the 72 dpi resolution value. One probe (`pubtiles.py`) also read
one of the TIFFs for per-tile statistics; no recorded result depends on it. Who made those TIFFs, and on
what terms the item is published, is **[verify]** before any further use; until then, they are not used. (Read 2026-11-24: the item's metadata sets no licence and does not say who made the files; it says the photos come from Unsplash and that the set is for those who wish to work with MDI. The question stays open, SOURCES W2.)

**2026-11-23: Microsoft's MDI to TIFF File Converter.** Downloaded from Microsoft (URL and SHA-256 in
`probes/wine-mdi2tif/README.md`) and installed under Wine in a local Docker container, run as a black
box only. It starts and reads the files, then fails with "Cannot save the file." on every sample. **No
output from it has been used yet.**

**2026-11-23: second attempt with Microsoft's converter.** Still no output. What was looked at: the MSI's
tables, the DLLs' resources and data (searched for the two GUIDs Wine reported missing; no code was
disassembled), and Wine's own trace logs. The missing classes appear to belong to Windows' Tablet PC Ink
runtime, which Wine lacks; details in `probes/wine-mdi2tif/README.md`. No output used.

**2026-11-23: Microsoft's converter in a Windows VM: first output.** The same installer (same SHA-256),
installed in Windows 11 Pro for Arm (multi-edition ISO from Microsoft, Microsoft's generic key,
unactivated) in a local UTM VM, which has the Ink runtime (`probes/windows-vm-mdi2tif/`). Run over SSH
as a black box: MDI files in, TIFF files out; nothing else is read from it. Used only for testing. Run on
three samples first, then on all 15 MDI files in `test-media/`: one TIFF per MDI, every page, page sizes
equal to the MDI's, no errors in its log (MDI-FORMAT §11). Sanity check before any other use:
`reference-34720-1`'s page, downscaled to the 2006 JPEG's size, correlates 0.967 with it (mean
difference 1.9 of 255; upright). The TIFFs are kept in the gitignored `test-media/mdi2tif/` and are
never committed. From here on they are the exact pixel check for the 34720 and 34718 decoders.

**2026-11-23: ITU-T T.832 (JPEG XR), read for 34720's transform.** Recommendation ITU-T T.832 (06/2019),
the free PDF from itu.int (`T-REC-T.832-201906-I!!PDF-E`, SHA-256 `01e363a6…3170c`), kept in the session
scratch folder, not committed. Read for its published transform (PCT, POT), quantiser and
DC/LP/HP layout, to test whether 34720 shares that lineage. Only the text of the Recommendation is used;
no reference software (jxrlib or other) was looked at.

**2026-11-23: four Microsoft patents on the adaptive run-length / Golomb-Rice coder, read for 34720's
coder adaptation (step 7 of the probe study).** Each fetched once as the Google Patents HTML page (the
page's text, not its PDF link), kept in the session scratch folder, not committed:

- US 6,477,280 B1, Malvar, "Lossless adaptive encoding of finite alphabet data" (filed 1999, granted 2002).
  Fetched `https://patents.google.com/patent/US6477280B1/en`. Read: the description of the ARLGR coder
  (scaled parameter kp = L*k, increments Up/Uq and decrement Dn, typical L 4, Up 4, Dn 5, Uq 2). Relied
  on: only as confirmation that the k state is a scaled linear counter; no constant was taken from it.
- US 7,580,585 B2, Malvar, "Lossless adaptive Golomb/Rice encoding and decoding of integer data using
  backward-adaptive rules" (filed 2004, granted 2009). Fetched `https://patents.google.com/patent/US7580585B2/en`
  (found in the citations of 6,477,280). Read: its k-adaptation table (p = u >> k; p 0: K -= B3; p 1: no
  change; p > 1: K += p; L = 16). Relied on: as the published shape that the measured kr rule matches;
  the constants were fitted on MDI bytes and the key, not taken from it.
- US 6,987,468 B1, Malvar, "Lossless adaptive encoding and decoding of integer data" (filed 2004).
  Fetched `https://patents.google.com/patent/US6987468B1/en` (found in the citations of 7,580,585). Read:
  Tables 3 and 4 (mode parameter s: A1, B1, A2, B2; k: B3; working values L 16, A1 3, B1 3, A2 4, B2 6,
  B3 2). Relied on: as the published shape of the k rule (four linear constants at L = 16); constants
  fitted on MDI bytes, not taken from it.
- US 7,015,837 B1, Malvar, same title (filed 2004). Fetched `https://patents.google.com/patent/US7015837B1/en`.
  Fetched, text located (same tables as 6,987,468), not otherwise read; nothing relied on.

**2026-11-23: Malvar, "Adaptive Run-Length/Golomb-Rice Encoding of Quantized Generalized Gaussian Sources
with Unknown Statistics" (DCC 2006): fetch failed.** Tried
`https://www.microsoft.com/en-us/research/wp-content/uploads/2016/02/Malvar_DCC06.pdf` and
`https://www.microsoft.com/en-us/research/wp-content/uploads/2016/02/MalvarDCC06.pdf` (both HTTP 403, a
4 KB HTML error page each, no PDF), then searched for it on `html.duckduckgo.com` and `www.bing.com`
(title query; no result links). Nothing obtained, nothing relied on.

**2026-11-23 (step 13): Malvar, DCC 2000 (S7) re-read.** Re-fetched
`https://www.microsoft.com/en-us/research/wp-content/uploads/2016/02/PTC.pdf` (SHA-256 `d2095904...f52d`, equal to
S7's), text extracted in Docker (pypdf), not committed. Read: §2 and Table 1 (LBT scale factors a, b, c = sqrt 2, 3/4,
4/5 direct, reciprocals inverse). Relied on: nothing; recorded in the probe notes as a lead (the fitted per-position
factor at frequency 2 is 0.80). No constant taken from it.

**2026-11-24: three more of 9Reg's own MDI files.** Found by `darkscan.py` (headers and tile bytes read, originals only
opened for reading), copied to `test-media/` renamed, and converted with the same Microsoft converter in the same VM
(`probes/windows-vm-mdi2tif/convert.sh`, exit 0, one TIFF per MDI). Used as exact pixel keys (NOTES step 14).

**2026-11-24: the 34720 luma transform (render track 1).** Kernels measured by regression on MDI coefficients and the key TIFFs
only. Then read: S8 (local copy), Figure 3 and the text beside it, for the structure the measured kernels have (a lapped
biorthogonal transform: rotation on the odd coefficients, one scale factor, near-DCT); every constant is the measured one, not
S8's (it suggests 23/16 and an angle of pi/8). S9's text (local copy) was searched for transform constants: none used. No new document.

**2026-11-24: US 6,832,005 B2, Malvar, "Adaptive encoding and decoding of bi-level images", read for 34718.** Fetched once
as the Google Patents HTML page `https://patents.google.com/patent/US6832005B2/en` (SHA-256 `538f31ee...52f30`; local copy
`sources/S26-US6832005B2.html`). Read: the description (prediction table, run-length table, decoder). It calls its coder
"BLC", the name behind `BLCR` and `miCOMP_MODI_BLC` (S1). Relied on: as the model to test; every constant is judged on MDI
bytes and the converter's output (T1), with controls. The paper it belongs to (DCC 2001, "Fast adaptive encoder for bi-level
images") was tried at one microsoft.com/research page URL and five guessed PDF URLs: HTTP 404 for all, nothing obtained. The same patent's PDF (patentimages.storage.googleapis.com,
SHA-256 `e65e4d91...751f`) was downloaded for its drawings but not read; nothing relied on.

**2026-11-24: two more of 9Reg's own MDI files for 34718.** Copied to `test-media/` renamed
(`sample-mdi-34718+34720-5`, `-6`) and converted with the same Microsoft converter in the same VM, as the earlier ones.
Used as keys for the 400 dpi `BLCR` pages and the `BLCT` pages (NOTES of `probes/blc-34718/`, step 5).

**2026-11-24: the patent behind `BLCT`.** US 7,317,838 B2 (S27) fetched once as the Google Patents HTML page (SHA-256 `2c351427...7e46`;
local copy `sources/S27-US7317838B2.html`); description read. Relied on as a lead only: it names a global and a page dictionary, so the
global one was looked for and found in the file's own bytes. It names a bit-plane coder in another application and gives no constants.
Fetched the same day and nothing relied on: US 7,015,837 B1 (SHA-256 `7f11a062...`; searched for "bit plane"; it points to S13), US 7,164,797 B2,
7,120,297 B2, 7,376,266 B2 (searched for "golomb" and "bit-plane": nothing), and five guessed numbers that were other subjects (7,026,960,
7,068,192, 7,132,963, 2006/0106870) or already S14 (6,987,468). S13 (6,477,280) and S7 re-read from the local copies for the bit-plane coder.

**2026-11-24: the position streams of `BLCT` (`BPGR`).** No new source. S13 (bit planes, run-length code, adaptation by a scaled counter) read in full from the local copy and followed as the scheme; its
typical constants 4, 5, 2 and start k 2 turned out to be the file's, its Up 4 and its order of parts did not. S27 (read again) says gaps between clusters on a line and a line's average vertical value are coded: confirmed on the
bytes. Every rule is fixed by the MDI bytes against the converter's output (T1's key) and by the streams' ends (`probes/blc-34718/` NOTES step 7).

**2026-11-24: the vector census (`probes/vector-census/`, mdi-31).** Read, by curl with a generic user agent and nothing about
the user: S50 (`[MS-EMF]` 2.1.1, the record names; 119 types, 1 to 122, no 123), S51 (`[MS-EMF]` 2.1.10, the public comment
identifiers), and S5 again (the blog's property tables for the OLE2 in tag 37680, ids and types only). Relied on: S50 for the
names the census prints, S5 for the meaning of the property ids it lists. The layout of tag 37681 and of record 123 was
measured from MDI bytes only. The public files of S52 were read as bytes. No third-party decoder, code or output was used.

**2026-11-24: marks (tag 37686).** Microsoft's published "Ink Serialized Format Specification" (S60) read for the ink container; its
code tables are not printed there, so they were searched from the arrays of the two marked pages and checked against those files' own
boxes (`probes/marks/NOTES.md`). Relied on in commit 4641602, made before this line was written (the line should have come first). US patent 7,302,106 B2
(Microsoft, ink compression) was fetched and searched for code tables: none found, nothing relied on. The blog post S5 was re-read. The agent's
own memory of Microsoft's published ink code is stated in the NOTES, with what it shaped; nothing of that code was fetched.

**2026-11-24: an exception, ruled by 9Reg: Microsoft's published .NET ink code, for the ISF code tables only.** The ink inside tag 37686 is
Microsoft's Ink Serialized Format; its specification (S60) names the packet code tables without printing them. 9Reg, asked, ruled:
"yes, use the .net code as a named source" (github.com/dotnet/wpf, MIT licence, checked). Scope: the file that holds the ISF Huffman
tables (the bit-amount tables and their bases), read to fix tables 2 and 3 and to read the strokes the two measured tables refuse.
It does not extend to MODI's own code, to MODI's decoders, or to anyone else's. Recorded here before anything was fetched; the file gets its SOURCES row (URL
at a commit, date, SHA-256) before it is relied on. What was searched for and recalled before this ruling stays recorded as it was
(the marks entry above, `probes/marks/NOTES.md`).

**2026-11-24: the .NET file of that exception, fetched.** One file, `HuffCodec.cs` of dotnet/wpf at commit `9d00e55` (main's head that day), is S61.
Its hash and this line were committed before its text was read; what is read in it is the tables and the bases they give. The folder's list of
file names was seen (to find the path); no other file of it was opened, and `HuffModule.cs` was only asked whether it exists (its bytes discarded).

Also, from the agent's report: `git ls-remote` on the repository for that commit's hash, and one request to a wrong path (404, nothing obtained).

**2026-11-24: what the marks' drawing rules lean on.** The rules of MDI-FORMAT §13 were fitted to the keys' pixels, but what was tried first (a swept tip
with a GDI-style polygon fill, GDI+-style 8 x 4 antialiasing, the meaning of RTF control words) came from the agent's general knowledge of Windows drawing and RTF, not from
a registered source. No code was consulted. The judges are the keys' pixels (`probes/marks/NOTES.md`).

**2026-11-24: answer keys for the marks.** Microsoft's converter (T1), run on the five files `sample-marks-1..5` in the same Windows VM by the
coordinator (exit 0, 5 of 5), gave one TIFF each, in the gitignored `test-media/mdi2tif/`. Used as keys: the pixels a mark changes are
compared with ours (`probes/marks/NOTES.md`).

**2026-11-24: the public MDI files.** `test-media/wild/` holds 33 public files used as bytes: `bluerect.mdi` (a 34719 page; S52: Debian source package
shared-mime-info 2.2-1, `tests/mime-detection`) and 32 photos with 34720 pages (W2's archive.org item: its MDI bytes are used, in the census's
end test; its TIFFs still are not). No page content is recorded.

**2026-11-24: ITU-T T.6, read for code 4.** The Recommendation's page on itu.int (T.6 (11/88), in force) and its free English PDF (S62; SHA-256 `8ccbe2d2...a7767`), fetched
once by curl with a generic user agent, kept in the session scratch folder, not committed. Read in full (9 pages of text and tables). Relied on: the code tables, the pass,
horizontal and vertical modes, EOFB, the pad bits and the extension code, as MDI-FORMAT §14 cites them. No software was used.

**2026-11-24: three more answer keys, for what had none.** Three more of 9Reg's own MDI files, copied renamed to `test-media/` (`sample-marks-6`, `sample-marks-7`,
`sample-mdi-34718+34720-7`: the files that hold the picture mark and the scaled text, the fill of opacity 128, and the six `10 0` bands) and converted by Microsoft's converter (T1)
in the same Windows VM by the same route, as a black box: exit 0, 3 of 3. MDI SHA-256 `14721280...`, `f0a18b99...`, `a02b1950...`; TIFF `3bbf5b42...`, `e82aaa33...`, `a7181393...`
(in `test-media/mdi2tif/`, not committed). Numbers only are recorded.

**2026-11-24: what the second set of marks keys gave, and from where.** Opacity 128, the picture's box and scaling, and the all-black bands were measured on the keys' pixels alone. The candidate filters tried first (Pillow's, area
averaging, fixed-point weights, rounding in two steps) came from general knowledge, not from a registered source, and the free kernel fit was measured, not read. No code was consulted. The JPEG was decoded with Pillow (T3), the notes' widths with Tahoma's own
tables (T4). The text of text notes (spec 0001 §3c) is a ruling of 9Reg's and our layout, not a copy of any reader's: the converter draws none.

**2026-11-24: [MS-CFB], fetched for the OLE2 container.** The index page of Microsoft's `[MS-CFB]` on learn.microsoft.com (v13.0) and eight of its section pages (2.1 to 2.5, 2.6.1, 2.6.2, 2.7), and
its table of contents (for the links only), each fetched once by curl with a generic user agent (S63; local copies in the gitignored `sources/S63-MS-CFB/`, with their SHA-256 list). Used for MDI-FORMAT §15. The probes that
read compound files before this day (`probes/marks/ink.py`, `probes/blc-34718/dict_cfb.py`) had the layout from the agents' own memory of it, with no source recorded; §15 is
written from S63 and checked on the compound files of `test-media/`. No software was used.

**2026-11-24: [MS-EMF], the record names checked.** The PDF that the index page of `[MS-EMF]` (S6) links as current (v20240423, 282 pages) was fetched once by curl with a generic user agent (S64; local copy in the gitignored `sources/S64-MS-EMF/`, with the index page) and its text read for §2.1.1, `RecordType`. Every number and name of MDI-FORMAT §3 was compared with it by a script: all match; type 123 is not in the enumeration. No software was used.

**2026-11-24: the names of tags 37679, 37680, 37681 checked.** Microsoft's blog post (S5) was fetched again by curl with a generic user agent, for a local copy, and read: it names no tags, it says what each holds. ExifTool's documentation page of tag names, `TagNames/EXIF.html` (S65; documentation only, none of ExifTool's code), was fetched once and searched for the three: it names them MSDocumentText, MSPropertySetStorage and MSDocumentTextPosition. MDI-FORMAT §4 says exactly that. No software was used.

**2026-11-24: the RTF specification, for the meaning of the control words.** Microsoft's Download Center page for "Word 2007: Rich Text Format (RTF) Specification, version 1.9.1" no longer exists (404); an Internet Archive capture of it (2012, 2017) gave the file's URL, which is also 404 now. The file was fetched from the Internet Archive's capture of that URL (2017-09-28, raw, by curl with a generic user agent; S66; 1,029,353 bytes, the size the page listed; local copy in the gitignored `sources/S66-RTF-1.9.1/`). Its text was read from the .docx by a script (zip and XML only), and each control word of MDI-FORMAT §13.6 and spec 0001 §3c was looked up in it. The Internet Archive's CDX index was offline and was not used. No RTF software was used or read.

**2026-11-24: the JPEG decoder crate chosen.** For spec 0001's mark picture, the crates.io pages, READMEs and docs.rs pages of two pure-Rust JPEG decoders, `zune-jpeg` 0.5.15 and `jpeg-decoder` 0.3.2, were read (S67, S68), and their crate files, with `zune-core` 0.5.1, downloaded into new folders in the scratchpad (untrusted data: unpacked with tar, never built or run) and searched for `unsafe`, lint attributes, features and option names. A general JPEG library, not an MDI decoder: nothing about MDI was learned from either, and no crate code is copied. `zune-jpeg` is chosen; its pixels have not yet been compared with the key (spec 0001 §9, the bar).

**2026-11-24: three registered sources checked again.** S52: the Debian source package's original tarball (deb.debian.org; its hash matches Debian's `.dsc`) was fetched into its own folder and the one member `tests/mime-detection/bluerect.mdi` read by `tar` to a pipe: its SHA-256 equals the one recorded, so the URL is now in SOURCES. The Debian source browser and freedesktop's GitLab gave a proof-of-work page and were left alone. S12: the XeNTaX thread's URL is 404 today; the Internet Archive's capture of it (2023-10-13) has the title recorded and the post with "PTC+MSHM". W2: the item's metadata (archive.org/metadata) was read for its terms, see above.

**2026-11-24: text positions (tags 37679, 37681; `probes/text-positions/`).** The layout was measured from the bytes of 448 of 9Reg's MDI files; S5 was already registered and gave only what tag 37681 holds. The decoded pixels it is checked on are our own decoders' (34720, 34718, 4). No other software or source.

**2026-11-24: the vector pages (`probes/vector-decode/`, `vector-text/`, `vector-keys/`).** Record layouts: S64. The document's fonts in tag 37680: found by trying every one-byte mask, then S70 (registered) for the EOT layout. The letters: our own rule, checked against 37679 and against outlines of fonts shipped with macOS (T5, T4), read with fontTools and drawn with Pillow (T3).
Pixels: Microsoft's converter (T1), as a black box, on 20 more of 9Reg's MDI files (252 pages) besides the 55 of the samples. No third-party decoder, code or output beside these; no MDI source was read.

**2026-11-24: the state a page starts in, and font heights.** Four pages of Microsoft Learn fetched once each by curl (S71 to S74; URLs and SHA-256 in `SOURCES.md`) and read for the word "default" and, in S74, for the height, pitch and family values.
Ten more (gdi/: coordinate-spaces-and-transformations, device-contexts, about-device-contexts, memory-, display-, private-, common-display-device-contexts, graphic-objects, graphic-modes; winuser GetDC) and ten other wingdi functions were fetched the same way and gave no default; two guessed addresses (default attributes) do not exist. No page was found that lists all default attributes, so the rest of MDI-FORMAT §3.1's table is *(Claude's call)*, the well-known GDI defaults from memory.

**2026-11-24: what makes krilla fail (`probes/krilla-limits/`).** Nothing here is about the MDI format. krilla 0.8.2 (S69) read further; made-up data only.
`subsetter` 0.2.6 (S75): read from crates.io's file, SHA-256 in its row.
`pdf-writer` 0.15.0 (S76): read from cargo's copy; its file fetched later the same day, the SHA-256 equal to the checksum in the probe's `Cargo.lock`.
Debian's font packages (T6): test fonts, installed in a container.

**2026-11-24: local copies, and three points against [MS-EMF].** S71 to S74 fetched once more by curl with no identification; each gave the SHA-256 recorded before, and is now kept in `sources/`. S64's PDF fetched from its URL: its SHA-256 equals the row's.
Read in it: §2.1.25 (pen style 6: a drawing record that takes a bounding rectangle, so an ellipse too), §2.1.11 and §2.3.5.37 (one-byte units: as the spec had it). It does not give the direction of a DIB of negative height (the header is `[MS-WMF]`'s, not read), so MDI-FORMAT §3.3 no longer cites it for that.

**2026-11-24: symbol fonts, cmap and glyf.** Four documents fetched once each by curl with no identification (S77 to S80; SHA-256 in `SOURCES.md`). S79 and S80 give characters for codes of Symbol and Wingdings; nothing in them is about MDI, and no key checks them. Liberation's and macOS's cmaps were read by our own reader (`probes/limits-table/`, T5, T6). `probes/limits-table/check.py` on 0001 §8: 40 rows, 0 faults, sum 8081 MiB, render 2113 MiB.

**2026-11-25: the zlib crate.** `flate2` 1.1.11 with `default-features = false, features = ["rust_backend"]` (S81), fetched by cargo, its version pinned in `Cargo.lock`. Looked at in cargo's copy: features, licences (its five dependencies' too: MIT, Apache-2.0, Zlib or 0BSD, all permissive; `simd-adler32` MIT only), no C code. `miniz_oxide` and `adler2` forbid `unsafe`; `flate2` (outside the C backends it is 12 lines), `simd-adler32` and `crc32fast` have some, and flate2's `rust_backend` turns `simd-adler32` on. Nothing about MDI.

**2026-11-25: picture streams for the PDF.** Two documents fetched once each by curl with no identification (S82, S83; SHA-256 in `SOURCES.md`): PNG's row filters and their choice, and PDF's predictors. The filters, their choice and the tests' reader are our own code, written from them. In cargo's copy of `miniz_oxide` 0.9.1 (S81) the writing of a block was read, for the longest stream. Nothing about MDI.

**2026-11-25: the patched krilla checked from outside (`probes/krilla-patch/`).** Nothing here is about the MDI format. `vendor/krilla` (S69 with our patch) was run by a crate of its own, on made-up data only: veraPDF 1.30.4 (`verapdf/cli`) on 23 PDFs and 2 wrong ones, poppler 22.12.0 (`pdfimages`, `pdftoppm`, `pdfinfo`) to read them back, and a counting allocator. No new source was read; the files of S69 listed for the patch were already read.

**2026-11-25: krilla and its crates.** krilla 0.8.2 (S69, MIT OR Apache-2.0, forbids `unsafe`) copied to `vendor/krilla` with our patch; its source read for the patch. The crates it adds to `Cargo.lock` (S84) were looked at for licence, features, `build.rs`, `links` and `unsafe` (lines holding the word, comments left out; a count, not a review). **No C source and no `links` line in any. A `build.rs` only in `crc32fast`, `num-traits`, `proc-macro2`, `quote`.** MIT OR Apache-2.0 unless named:
- no `unsafe`: `base64` 0.22.1, `float-cmp` 0.9.0 (MIT), `kurbo` 0.13.1, `pdf-writer` 0.15.0, `polycool` 0.4.0, `read-fonts` 0.39.2, `rustc-hash` 2.1.3, `skrifa` 0.42.1, `subsetter` 0.2.6, `write-fonts` 0.48.1, `xmp-writer` 0.3.3, `equivalent` 1.0.3, `zerofrom` 0.1.8 (Unicode-3.0). `base64`, `pdf-writer`, `read-fonts` and `skrifa` forbid it, `subsetter` denies it; the others have none.
- some `unsafe` (lines): `arrayref` 0.3.9 (12; BSD-2-Clause), `arrayvec` 0.7.8 (52), `bitflags` 2.13.2 (2), `bumpalo` 3.20.4 (186), `bytemuck` 1.25.2 (323; Zlib OR Apache-2.0 OR MIT), `font-types` 0.11.3 (3), `hashbrown` 0.17.2 (449), `indexmap` 2.14.2 (12), `itoa` 1.0.19 (16), `log` 0.4.35 (6), `memchr` 2.8.3 (333; Unlicense OR MIT), `num-traits` 0.2.19 (1), `ryu` 1.0.23 (27; Apache-2.0 OR BSL-1.0), `siphasher` 1.0.4 (12), `smallvec` 1.16.6 (80), `stable_deref_trait` 1.2.1 (28), `strict-num` 0.1.1 (8; MIT), `tiny-skia-path` 0.12.0 (3; BSD-3-Clause), `yoke` 0.8.4 (90; Unicode-3.0).
- at build time only: `autocfg` 1.5.1, `bytemuck_derive` 1.12.1, `proc-macro2` 1.0.107, `quote` 1.0.47, `syn` 3.0.10, `synstructure` 0.14.0 (MIT), `unicode-ident` 1.0.27 ((MIT OR Apache-2.0) AND Unicode-3.0), `yoke-derive` 0.8.4 and `zerofrom-derive` 0.1.8 (Unicode-3.0).

Nothing about MDI.

**2026-11-25: text in Info and XMP.** For the document writer, `pdf-writer`'s `object.rs` and `xmp-writer`'s `types.rs` (S84) were read again, in cargo's copy: how a text string is written. Nothing about MDI.

**2026-11-25: the PDFs of picture pages checked from outside.** veraPDF 1.30.4 (`verapdf/cli`) and poppler 25.12.0 (from Alpine's packages) were run on the writer's PDFs of made-up files and of a sample of real files (`probes/pdf-check/`); `tests/media_pdf.rs` and `tests/pdf_memory.rs` were run. They are black boxes here: no source of theirs was read. The PDFs of real files stayed in memory of a container without a network; counts, sizes and passes came out. Nothing about MDI was learned or changed.

**2026-11-27: the font layer.** Nine documents fetched once each by curl with no identification (S85's eight pages of the OpenType specification, S86; SHA-256 in `SOURCES.md`; local copies in the gitignored `sources/S85-OpenType/`, with their SHA-256 list, and `sources/S86-ROMAN.TXT`, each checked against its row). S86's 223 lines were checked equal to Python's `mac_roman` codec for 0x80 to 0xFF. Nothing in them is about MDI; S70 (already listed) gives the EOT header.

**2026-12-03: the bundled substitutes.** Liberation Fonts 2.1.5 (S87): the GitHub API's record of the latest release (2.1.5, 2021-09-30) was read for the link, then the TrueType archive was fetched once by curl with a generic client name into an empty folder of its own (SHA-256 in `SOURCES.md`; local copy `sources/S87-liberation-fonts-ttf-2.1.5.tar.gz`). It holds the 12 faces as TrueType (`file`: 18 or 19 tables each), `LICENSE` (SIL OFL 1.1), `AUTHORS`, `README.md`, `ChangeLog`, `TODO`; the 12 faces, the licence and the authors were copied to `vendor/liberation-fonts/`, which `scripts/check-liberation.sh` compares with the archive. Each face's `cmap` directory was listed by our own few lines of Python (no font library): all 12 have (0,3) format 4, (1,0) format 6 and (3,1) format 4, as 0001 §3a says; `src/font/substitute.rs`'s tests read them again. They are fonts to draw with; nothing about MDI.

**2026-12-09: the report's digest.** FIPS 180-4 (S88), the SHA-256 algorithm, for `src/report/sha256.rs`: the constants and rounds written from the standard, tested against NIST's published example values (empty, `abc`, the 448-bit and 896-bit messages, one million `a`). Nothing was fetched; no other implementation was read. Nothing about MDI rests on it.

**2026-12-10: the flush crate.** For the flush ruling (R8; macOS `smbfs` refuses `F_FULLFSYNC`, measured by `probes/write-beside`), `rustix` 1.1.6 (S89) was looked up with `cargo info` in the build image and its crate file, with `libc` 0.2.191 and `errno` 0.3.15, fetched by cargo into the image's registry volume; their `Cargo.toml` files were read for licence, features and dependencies, `unsafe` counted, and `fs::fsync` read to see that on Apple it is libc's `fsync`. A system-call library, not an MDI decoder: nothing about MDI was learned from it, and no crate code is copied. Chosen by 9Reg's ruling of 2026-12-10 (fall back to `fsync(2)` on `ENOTSUP` only), macOS only (spec 0001 §9).

**2026-12-10: the rasteriser of `render`.** `tiny-skia` 0.12.0 (S90, BSD-3-Clause, as `tiny-skia-path`), with `default-features = false, features = ["std"]`, pinned `=0.12.0` so it shares krilla's `tiny-skia-path` 0.12.0 (`cargo tree -d -e normal`: no crate twice). The crate file was fetched once by curl into an empty folder; its SHA-256 equals `Cargo.lock`'s checksum. It adds one crate to `Cargo.lock`, itself: its dependencies `arrayref`, `arrayvec`, `bytemuck`, `cfg-if`, `log` and `tiny-skia-path` were there already (2026-11-25). No `build.rs`, no `links`, no C. **Its `unsafe`** (lines holding the word, comments left out; a count, not a review): 151, of which 133 are SSE, AVX, NEON and WASM intrinsics in `src/wide/`, each behind `cfg(feature = "simd", …)` and so not built here; the 18 built are 16 `unsafe impl bytemuck::{Zeroable, Pod}` on plain colour and lane types, one `const unsafe fn` (`Color::from_rgba_unchecked`) and one `LengthU32::new_unchecked(1)` of a constant. Off: `simd` (the intrinsics), `png-format` (the `png` crate; `render` writes its PNG itself, mdi-65 D5), `no-std-float`. Nothing about MDI.

**2026-12-10: the glyph outlines of `render`.** `skrifa` 0.42.1 (S91, MIT OR Apache-2.0), krilla's own copy (line 264 above: it forbids `unsafe`), made a direct dependency `=0.42.1` with `default-features = false, features = ["std"]`; krilla asks for its default features (`std`, `autohint_shaping`), so the build's features are unchanged, and `Cargo.lock` gains only the line naming it among mdi-convert's dependencies: no crate is added. The crate file was fetched once by curl into an empty folder; its SHA-256 equals `Cargo.lock`'s checksum. `#![forbid(unsafe_code)]` (`src/lib.rs:15`, the only line holding the word); no `build.rs`, no `links`, no C. Read for `render`: a glyf glyph of more than 65,535 points counting its 4 phantom points is refused (`DrawError::TooManyPoints`), so a glyph of 65,532 to 65,535 points, which the check of 0001 §3d lets by, is drawn by `render` as nothing; its scratch past 16 KiB is a `vec!` of the size `draw_memory_size` reports, so `render` reserves it itself and hands it in (`with_memory`). Nothing about MDI.

## Where the decoder stands against this record

*(Rewritten 2026-11-24; it said, as of 2026-11-23, that no decoder result depended on the converter's output yet.)*

As of 2026-11-24, what the decoder of each kind rests on. All of it is from the three allowed sources and the one
exception (The method, above); the steps are in the log and in each probe's `NOTES.md`.

| Kind | Rests on | Checked against |
|---|---|---|
| 34720 | MDI bytes; published papers and patents, for the structure (S8, S13, S14, S16, log above). Every constant is measured | Microsoft's converter, as a black box: 78 of 78 keyed pages, 0 wrong pixels; the streams' own ends (2113 of 2113 pages of the share) |
| 34718 `BLCR` | MDI bytes; US 6,832,005 (S26), as the model to test | the streams' own ends (41 sample pages, 28 held-out, 62 on the share); the converter's output, the all-black bands included |
| 34718 `BLCT` | MDI bytes; S13 as the scheme of the position streams, S27 as a lead | the streams' own ends (12 of 12); the converter's output on 3 pages |
| 34719 | MDI bytes; `[MS-EMF]` (S50, S51, S64) for records; S70 for the fonts of tag 37680; S71 to S74 for four defaults | Microsoft's converter, as a black box, on 307 pages of 24 files; the letters against 37679; LibreOffice's drawing of 54 pages, for looking only |
| 37679, 37681 | MDI bytes | 3368 of 3370 pages read to the last byte; 95 of 95 bilevel and 2015 of 2061 colour pages' ink |
| Code 4 | ITU-T T.6 (S62), a published standard; MDI tags and end codes | 38 of 38 pages decode, end on EOFB and, coded again by T.6, give their strip byte for byte; 11 against the converter's output, the 127,440 differing pixels its own drawing (`probes/census/README.md`) |
| Marks | MDI bytes; S60 for the ink container; S61 (the .NET exception) for the code tables, of which two were found by search first; the agent's own memory of Windows drawing and RTF, as stated in the log and `probes/marks/NOTES.md` | the strokes' own ends (1519 of 1519, all 72 pages of the 448 files); the files' own boxes; the converter's output on 28 pages of 5 files, on 2 of a sixth and on 3 of two more (fills, a picture, scaled text) |

Microsoft's published .NET ink code is the one exception, for the ISF code tables only. One file of it was read (S61, log above). On it rest
the tables 4 to 7 of MDI-FORMAT §13.3 (500 of the 2,586 arrays of the share), the unused tables 0 and 1, and the longest codes; tables 2 and 3
were found by search first and S61 agrees. Its use stays inside its scope. No third-party decoder, code or
binary is used anywhere, no third-party output but LibreOffice's drawing above, and the withdrawn source (2026-11-23) has no result left that rests on it.
