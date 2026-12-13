# Raster census (34720 and 34718): does the documented decode ever refuse?

Question (9Reg, 2026-11-24): over every MDI on the share, does each raster page's stream decode to its exact last byte?
Files: `census.c` (the end test of both coders, no key), `census.py` (walker and driver, `python3 -I`, stdlib), `equal.py` (proof that
the C port equals `../ptc-34720/coder.py`). Counts only; real paths live in a scratch work folder, never in the repo.

## Run
    cc -O2 -o census census.c
    CENSUS_BIN=$PWD/census python3 -I census.py walk <work> <root>...   # lists MDI files (skips #recycle, @eaDir, #snapshot, dot-folders, ._ files; .tif/.tiff only with the MDI magic)
    CENSUS_BIN=$PWD/census python3 -I census.py scan <work> -j 6        # resumable; one result file per MDI
    python3 -I census.py report <work> [--roots 0]                       # totals; failing pages as file index, page, strip SHA-256 prefix, tile, position
    python3 -I census.py collect <work> <dest>                           # copies files with a failing page to <dest>/sample-census-N.mdi
    python3 -I equal.py ./census <mdi>...                                # C against coder.py, every substream
    python3 -I -B followup.py <work> grey|b18|g4                         # grey 34720 pages, 34718 header byte pairs, code 4 profiles and EOFB

## What is checked
34720 per substream (Y, U, V): decode ends inside the data, under 8 bits left, all 0, last nonzero at count - 1 (DC-only: running DC sum nonzero), count <= 256 m;
per page: header fields (every byte position and every whole field), tile walk exact, substreams tile the tile, tile width rule, bands: exactly 2 ceil(H/32), offsets (from the end of the table) from 0 nondecreasing inside the data, every band's tiles ending exactly on its end;
extremes: longest unary run, largest magnitude, largest k, kr, kp, krp, negative zeros. 34718: BLCR bands to the exact last byte (modes 00, 01, 10 0, 10 1, 11,
non-zero pad bits), header bytes; BLCT: five sections, lengths, PTRS zlib, RESI and PAGE as BLC images to the exact end. Code 4 and the rest: tag profile only
(Photometric, FillOrder, T6Options, RowsPerStrip against height, strips, SamplesPerPixel, BitsPerSample, tile tags), tag sets per compression.

## Equality with coder.py (test-media, 20 files, and the 32 public photos)
C decode against `coder.decode` (values by FNV-1a, end bit): **704,131 of 704,131** substreams of test-media (25 files now; with the band rule changed, 2026-11-24; the earlier 20 files gave 402,083 of 402,083) and **556,023 of 556,023** of the 32 public photos agree.

## Results so far (the 9Reg share is not done: see below)
| Set | Pages | Result |
|---|---|---|
| test-media: 34720 | 75 | 75 of 75 end exactly; 182,106 tiles, 15,706 bands; longest unary 244, largest magnitude 438, k up to 10, kr up to 10, krp 80, negative zeros 0, max count 4096 (Y) / 1024 (chroma) |
| test-media: 34718 BLCR | 34 | 34 of 34 end exactly; bands 1399 mode 01, 351 mode 00, 344 mode 10 1; 10 0 and 11 never |
| test-media: 34718 BLCT | 3 | sections, zlib, RESI and PAGE end exactly on 3 of 3 |
| public photos (34720) | 32 | 32 of 32 end exactly; 204,966 tiles; longest unary 58, largest magnitude 88; resolution field 0xec4 (96 dpi) is new, every other header value as documented |
Header facts (test-media): 34720 u32@8 0x14, @24 1, @76 8, @48 = @52 one of three, components 3 (one grey page 1), tile width 256; bands = 2 ceil(H/32) on all 75.
34718: bytes 0-25 constant, token BLCR or BLCT, bytes 16-17 `ff ff` on all 37, bytes 30-31 varying (2e67 on 27 pages).

## The share (2026-11-24, from an earlier list of the 312 files with raster pages, so no folder walk)
312 files, 2217 pages: 2113 of 34720, 65 of 34718, 38 of code 4, 1 of 34719 (the 34720, 34718 and code 4 totals equal MDI-FORMAT 8). One strip per page everywhere.
File index = line order of `test-media/raster-mdi-list.tsv`, **0-based** (checked: file 125 has 48 pages of 34720, file 192 is the first with 34718 pages).
The earlier run's `census.c` took the band count from "offsets nondecreasing and inside the file", which read tile bytes as offsets on 3 pages. Now it is the documented
rule only, and the page fails if the offsets do not walk (`band_offsets_bad`, `band_tiles_leftover`). Rerun of the whole scan with the one program (`-j 2`):
- **34720: 2113 of 2113 pages end exactly** (every substream: inside the data, under 8 bits left, all 0, last nonzero at count - 1). The 3 earlier failures (file 125 page 21, 151 page 12, 236 page 1)
  pass, alone and in the full scan. Bands: 2 ceil(H/32) on all 2113 (493,446 bands); 5,615,464 tiles; tile substreams 3 on 5,579,224 (colour) and 1 on 36,240 (grey);
  longest unary 354, largest magnitude 605, max k 10, kr 10, kp 146, krp 80, no negative zero, max count 4096 (Y) and 1024 (chroma).
  Substreams: 5,122,018 Y full + 493,446 Y edge; U 3,288,285 + 317,384; V 2,800,454 + 270,853; 4,481,472 empty (count 0, no data); none refused.
- Header values: 48 = 52 only the three known (0xd567 1192, 0x4cd36 763, 0x8ed91 158); components 3 (2096 pages) or 1 (17 pages, 8-bit grey); tile width 256 on all;
  resolution field 0 on 256 pages.
- **34718: 62 BLCR and 3 BLCT pages: BLCR 62 of 62 end exactly, BLCT 3 of 3** (sections, zlib, RESI and PAGE). The 3 pages the report lists differ only in header bytes 14-15 (below).
- Code 4: 38 pages, see below.
- The report names no pages as failing except those 3 34718 pages (`bytes 0-23 differ`), which are the header finding, not a decode failure.

### Grey 34720 pages (`followup.py grey`)
17 pages, in files 18 (pages 0, 3, 4, 7), 30 (1), 31 (1), 33 (3, 11, 12), 34 (2), 46 (2), 57 (7), 264 (1, 2, 10), 265 (0, 2). On every one: u16@80 = u16@82 = 1, SamplesPerPixel 1,
BitsPerSample 8, Photometric 1 (BlackIsZero), **one substream per tile on every tile** (36,240 tiles), tile width 256, and the
whole page ends exactly (exit 0, no failure). Sizes: H 3498 on 16, H 1649 on 1; W 2496 to 2516. So MDI-FORMAT 10's (1,1) rule (components 1, 1 = grey, one substream) covers all 17.
The one substream is the Y substream (m = tile width / 16, never halved).

### 34718 header bytes (`followup.py b18`, all 65 strips)
Settled: **the varying field is bytes 14-15, not 30-31 alone, and MDI-FORMAT 12's "0-23 constant" is wrong at 14-15.** Value per byte pair over all 65 strips (little-endian u16 shown as bytes):
| Bytes | Content |
|---|---|
| 0-13, 16-23 | constant: 18 00 00 00 02 00 00 00 00 00 00 ff ff ff, then ff ff ff ff 00 00 00 00 (65 of 65) |
| 14-15 | `00 00` on 62, `06 00` on 2, `78 0c` on 1 (u16 0xc78 = 3192) |
| 16-17 | `ff ff` on 65 of 65 |
| 24-25 | `96 00` on 65 |
| 26-29 | `BLCR` 62, `BLCT` 3 |
| 30-31 | 10 distinct values: `67 2e` 42, `00 00` 6, `3a 00` 5, `06 00` 4 (all 3 BLCT and 1 BLCR), `80 7c` 3, and 1 each of `00 c0`, `d4 77`, `13 00`, `80 0a`, `51 45` |
| 32-33, 36-37 | height and width low words (9 and 12 distinct), 34-35 and 38-39 are `00 00` |
Combinations (token, 14-15, 30-31) over 65: BLCR/0000/672e 41, BLCR/0000/0000 5, BLCR/0000/3a00 5, BLCT/0000/0600 3, BLCR/0000/807c 3, BLCR/0600/1300 1, BLCR/0600/672e 1,
BLCR/780c/0000 1, and 1 each of BLCR/0000 with 00c0, d477, 800a, 0600, 5145 (the table above counts 06 00 at 30-31 on 4 pages). Bytes 14-15 and 30-31 are independent; the decoder reads neither.

### Code 4 (`followup.py g4`, 38 pages in files with raster pages)
Every page: one strip, Compression 4, **Photometric 0 (WhiteIsZero)**, **no FillOrder tag (266) and no T6Options tag (293)**, SamplesPerPixel 1, BitsPerSample 1, **RowsPerStrip = ImageLength on all 38**
(ImageLength 2480 on 22, 3507 on 14, 3469 on 1, 3300 on 1), NewSubfileType 0, ResolutionUnit 2 (inch), XResolution = YResolution = 300/1, no PlanarConfiguration, no Predictor.
Two tag profiles: 37 pages with tags 254 256 257 258 259 262 272 273 277 278 279 282 283 296 305 306 315 330 37679 37681 (5 also 37680); 1 page without 272 and 315 (3300 rows).
272, 305, 306, 315 are ASCII (text, not read); 330 is one LONG (SubIFDs: its value is a file offset, not read); 37679-37681 are type 7 (UNDEFINED, private; not read).
G4 data: **EOFB (000000000001 twice) is present at the end of all 38 strips** and the strip has **no byte after it**: only 0 to 7 zero pad bits (pad bits after EOFB: 0 on 8, 1 on 4, 2 on 4, 3 on 4, 4 on 5, 5 on 3, 6 on 6, 7 on 4; 0 of 38 with a nonzero tail bit or a whole byte after).
Not run: the G4 decode itself (this census checks tags and the end only).

## Spec changes needed (specs/ was not edited)
1. MDI-FORMAT 10: bands are 2 ceil(H / 32) (the table of band offsets), not "of 16 rows" counted as ceil(H/16); on 2113 pages of the share and 75 of 75 test pages this rule walks exactly. State the offsets are from the end of the table, first 0.
2. MDI-FORMAT 10: add the 17 grey pages (1,1: one substream per tile, the Y substream, m not halved), measured on the share, and the counts 2113 of 34720 ending exactly, 5,615,464 tiles; the 48 = 52 counts are 1192 / 763 / 158.
3. MDI-FORMAT 12 table: bytes 14-15 vary (00 00 on 62, 06 00 on 2, 78 0c on 1); 0-13 and 16-23 constant; bytes 30-31 vary (10 values on 65 pages) and neither is read.
4. MDI-FORMAT 12: BLCR 62 and BLCT 3 of 65 pages of the share, all end exactly; the all-black band `10 0` occurs 6 times in BLCR bands of the share (MDI-FORMAT 12 says never seen); all 62 pages still end exactly.
5. MDI-FORMAT 4/8 or a code 4 note: the 38 pages are plain G4 strips, Photometric 0, no FillOrder or T6Options tag, RowsPerStrip = height, 300 dpi, EOFB at the end, no trailing bytes after the zero pad bits.

## The walk that did not finish
`walk` over /Volumes/SHARE did not finish. At 4 to 32 parallel listings the SMB share slows to tens of seconds a folder and threads stay in
uninterruptible I/O wait; at 4 listings about 1 folder a second (17,683 folders: several hours), and each run stalled partway. Open: a walk with 1 to 2 listings,
checkpointed per folder, or the earlier darkscan work folder if it still holds the file list; the scan itself (445 files) is not the bottleneck.

## Code 4 pages against the converter: the 127,440 differing pixels (2026-11-24)
Question: is any of them a decode fault? 11 pages (3 of `sample-mdi-4+34720-1`, 8 of `-2`), 95,670,960 pixels: 123,821 key black / page white at even x and y, 3,532 key black elsewhere, 87 key white / page black
(rerun: the same three numbers, with the key's own code 4 strips decoded by `refusals.c` instead of unpacked by macOS).

    cc -O2 -o refusals refusals.c; cc -O2 -o g4diff g4diff.c
    REFUSALS_BIN=$PWD/refusals G4DIFF_BIN=$PWD/g4diff python3 -I -B g4diff.py <scratch> <test-media> [fault 20]      # the decoded pages in <scratch> are private

**Verdict: the decode is right, all of them are the converter's drawing.** The decode half does not use the key.

| Evidence | Number |
|---|---|
| **No marks at all**: tag 37686 is on none of the 11 pages (nor on any page of the two files), so no pixel lies in any mark; the reading "a highlighter dithered" of an earlier note is wrong | 0 of 11 |
| **Coded again**: the decoded page, put through T.6's coding procedure, gives the MDI strip byte for byte | 11 of 11 (14,098 to 520,834 bytes); the converter's own strips 11 of 11 too |
| Control: one V0 code misread as VR1 in mid-page, the decode going on (220 tries, 166 made) | 88 refused, **78 reach EOFB with wrong pixels**; coded again, 0 of the 78 equal the strip. The end code alone is therefore not proof; this is |
| Shape of such a fault | wrong rows always consecutive (78 of 78), median 14 px on 13 rows, largest 2,158 px on 81 rows |
| Shape of the differing pixels | longest run along a row 5 px, along a column 3 px; 2 to 152 on the fullest column, 4 to 176 on the fullest row; none on a page's edge; every shift by a pixel is far worse |
| Codes: the MDI strips use no mode or run code that the converter's strips do not (9 modes, 182 run codes in each); the decoder reads the latter as macOS does (the counts above) | 0 |
| **The key is the page through a 4 x 4 ordered threshold**: for each pattern of the 25 pixels round a pixel there is one t with key black where Bayer rank (y mod 4, x mod 4) < t | 462,093 pixels have a pattern that holds a differing pixel: **287 off**; 8 random orders 67,895 to 109,409; with 49 pixels 9 of 250,182 (random 23,720 to 43,755); no position used 112,524 |
| The same held out (a pixel foretold from the other pages only) | 25 pixels: even/even 92,744 right, 105 wrong; **the 3,532: 1,646 right, 31 wrong**, the rest on no other page or not deciding; turned and mirrored patterns as one: 2,375 right, 25 wrong. 49 pixels: 31,249 and 132 right, **0 wrong** |
| A plain position dependence | pattern `110/001/001` turns black on 100% at (0,0) and (2,2) (4,459 of 4,459; 4,348 of 4,348), 88% and 70% at (0,2) and (2,0), never elsewhere |

Added pixels by Bayer rank 0 to 15: even/even 35146 35390 28654 24631 (ranks 0-3); the 3,532: 1354 1118 909 22 (ranks 4-7), 84 43 1 1 (8-11), 0 above: fewer as the rank rises. **The 87:** rank 7 on 1, ranks 8-15 on 7 10 8 18 16 8 9 10, never under 7: the top half of the order, as a black pixel of about half tone must be. By the number of its 4 neighbours the key also changes, a page-black pixel at ranks 7-15 turns white on 0 of 3,890,892 (none), 1 of 279,680 (one),
42 of 11,491 (two), 42 of 861 (three), 2 of 2 (four): they sit between pixels the converter added, as a half-tone patch does. They lie in small patches of fine screen, whose 25-pixel patterns occur on one page only, so this class is **not**
foretold by other pages (0 of 87 decided): shown by the coding-again test to be no decode fault, shown by position and neighbours to be the converter's, not predicted by a rule. 34718 pages have the same (blc-34718 NOTES, step 4: 4 x 4 positions and 5 x 5 patterns).
Open, not needed by a decoder: the smoothing before the threshold (a white pixel inside a diagonal stair is made grey; corners are not).
For the spec: with 11 of 11 pages coded back to their strip, code 4 is decoded; but "ends on EOFB" let 78 of 166 faults through, so the reason a decoder's end test is enough is its tables, not the test.

## Refusals against the share
Question: does any refusal of the specs (MDI-FORMAT §5, §10, §12, §14; spec 0001 §3, §8, the cause table) hit a real file? `refusals.c` (counters, decoders, the code 4 coder) and `refusals.py` (container, tags, sums, BLCT, driver).

    cc -O2 -o refusals refusals.c
    REFUSALS_BIN=$PWD/refusals python3 -I -B refusals.py scan <work> <list> [--only A-B] [--fresh]
    python3 -I -B refusals.py report <work> [--files]

- `<list>`: one path a line, or tab-separated with the path last; no header line. File index = line from 0; nothing else names a file. It prints and stores counts, sizes and offsets only; `<work>/res/<index>.json` is one result a file.
- **Exit codes** of `scan`: 0 every file of the range has a result; 3 some could not be opened or read (no result written, so a rerun takes them up); 4 one read took over 60 s (a stuck mount; a rerun goes on).
- **Resumable:** a file with a result is skipped; `--fresh` redoes it. One file at a time; on a local disk run several with different `--only` ranges into one `<work>`.
- `report`: first the refusal table (per refusal, the files that meet it and every counter not 0), then all counters. `--files`: the table alone. A page the C program fails is listed at the end by file index, page and code.
- **Controls** (one field changed in a copy of a sample, each trips its own line, the unchanged copy none): 278 under the height, strip over the header, strip named twice, 262, a tag twice, type of 256, resolution denominator 0, unit 3, a chain cycle,
  two strips, a 37679 value named by two pages, the magic, one byte of a code 4 strip. 13 of 13. **The 34720 and 34718 counters have no such control here.**

### Result (2026-11-24): the 448 files of the share's MDI list, all read (local copies, about 1 minute)
Pages 3513: 2113 of 34720, 65 of 34718 (62 BLCR, 3 BLCT), 38 of code 4, 1297 of 34719 (container and tags only). Files by kinds: 283 only 34720, 136 only 34719, 19 34718 + 34720, 8 code 4 + 34720, 1 only 34718, 1 34719 + 34720.
28 local sample files give the same table of zeros. **Files and pages refused: 0 of 448, 0 of 3513**, for every refusal below.

| Refusal | Pages, files that meet it | Counted over |
|---|---|---|
| `bad-container`: magic; IFD cut short, past the end, cycle; value or SubIFD outside | 0, 0 | 448 files, 3513 pages |
| next IFD offset not above this one | 0, 0 | 3065 links |
| not exactly one strip; strip outside the file | 0, 0 | 3513 pages |
| a strip overlaps a strip, an IFD or the header, or is named twice (and no other overlap either: tag values, SubIFDs, their values and strips) | 0, 0 | 40,135 ranges |
| tag 259 not one of four; 258, 277, 262 not the kind's row | 0, 0 | 3513 pages |
| tag 278 under the height (equal on 3513; absent 0; over 0) | 0, 0 | 3513 pages |
| a tag a decoder reads, twice or of another type or count | 0, 0 | 52,626 tags |
| `page-size`: 282, 283 no resolution; 296 not 2; dpi outside 50..2400; a side outside 3..14,400 pt | 0, 0 | 2216 raster pages |
| `too-large`: side over 20,000 px, 120,000,000 px a page, strip over 256 MiB; 20,000,000,000 px or 2 GiB a file; 37679 + 37681 + 37686 over the file's size | 0, 0 | 2216 pages, 448 files |
| `ptc-layout`: header constant, band, tile, substream, tile width rule, W = 1 | 0, 0 | 2113 pages, 5,615,464 tiles |
| a count over 256 M (luma) or 128 M (chroma); both reach it exactly | 0, 0 | 12,292,440 nonempty substreams |
| `ptc-coder`: a `1` run reaching or passing the segment's end | 0, 0 | the same |
| a set pad bit at the seam | 0, 0 | 6,273,463 substreams with an HP segment |
| negative zero; unary over 4095 (largest 354); magnitude over 2^22 (largest 605); a read past the end; the end test | 0, 0 | the same |
| 34718: header constant; BLCR not ending on its last byte; BLCT structure, spare and pad bits | 0, 0 | 65 pages |
| `g4-coder`; tag 266 or 293 present; size | 0, 0 | 38 pages |

**Code 4: 38 of 38 pages (8 files) decode**, 110,427 rows, all end on EOFB and under 8 zero bits, **and all 38 code back to their strip byte for byte** (a test no wrong pixel passed, above). Sizes 3507 x 2480 (22), 2480 x 3507 (14), 2428 x 3469, 2550 x 3300;
104 white and 80 black code words in use, 2560 make-up 234 times, at most 2 make-up codes a run.
Largest: page side 6000 px, page 20,400,000 px (34720), strip 5,504,111 bytes, page side 1735 pt, smallest 275 pt; file 122,631,488 bytes, 461 pages, 23 IFD entries; one file's picture pages 744,574,445 px and 121,809,467 strip bytes;
37686 over one file 517,615 bytes (inflated size named, one page, up to 704,512), 37679 + 37681 + 37686 3,755,460 bytes. Smallest 34720 page 1148 wide, 1206 high.
Resolutions (282 = 283, n/1, 296 = 2 SHORT on all 2216): 34720 300 on 1568, 400 on 534, **200 on 9, 96 on 2**; 34718 300 on 55, 400 on 10; code 4 300 on 38. The 256 pages with a strip resolution of 0: tags 400 on 218, 300 on 38.
**Tag 37686 is on 72 pages, 16 files: 45 + 2 raster pages (10 files) and 25 vector pages in 6 files.** No value of 37679, 37681 or 37686 (3370, 3370, 72) is named by two pages.

### Each `[pending census 2]` line (mdi-33/decode-spec at f7f7a0a) and the count that answers it: spec changes needed
| Line | Report category | What to write |
|---|---|---|
| 0001:51, 0001:299 page size from 282, 283, 296 | `res_*`, `dpi_*`, `page_size` | 0 of 2216 raster pages refused; 296 = 2 and n/1 on all |
| 0001:297 chain order; overlap; 278; twice, type, count | `ifd_order`, `overlap`, `tag278`, `row_tags`, `dup_tags`, `tag_fault` | 0 of 3513 pages of 448 files |
| 0001:304 chroma count | `c34720` `count_over_full_*` | 0 of 12,292,440; the largest is exactly the full count |
| 0001:305, MDI-FORMAT:301, :321, :372 `1` run, seam | `c34720` `substreams_with_run1_*`, `seam_pad_bits_nonzero`, `segments_hp` | 0; 0 of 6,273,463 |
| 0001:312, MDI-FORMAT:630, :636 code 4 | `c4`, `g4_size` | 38 of 38 decode and code back; the four sizes above; delete "no probe has decoded a page" and the Open line; §11's key: 11 pages, the differences are the converter's (above) |
| 0001:325, :338, :339, MDI-FORMAT:181 largest page, strip, file | `max_geometry_*`, `max_misc`, `max_file_totals`, `caps`, `file_caps` | 6000 px, 20,400,000 px (the samples' 9504 and 60,217,344 are larger: the public photos); strip 5,504,111 bytes (was 4.6 MB); **file 122,631,488 bytes (the "51 MB" of the caps table), 461 pages (was 53)**, picture pages 744,574,445 px a file (was 460,960,080); resolution seen 96 to 400 (was 100). No cap refuses any. Bytes written: 4 GiB against 121.8 MB of strips x 7.8 = about 950 MB |
| MDI-FORMAT:16 chain increases | `ifd_order` | 3065 of 3065 links; the strip before its IFD on 3513 of 3513 |
| MDI-FORMAT:23 nothing overlaps, no strip twice | `overlap` | 0 of 448 files (40,135 ranges) |
| MDI-FORMAT:29 type, count, twice | `tag_fault`, `dup_tags`, `tag_order` | 0 of 3513 pages; entries in order on 3513 |
| MDI-FORMAT:41 tag 278 | `tag278` | equal on 3513 of 3513, absent on 0 |
| MDI-FORMAT:57 (256 pages with resolution 0); :172 its row; :173 | `hdr_res_zero` | 400 dpi on 218, 300 on 38 |
| MDI-FORMAT:150 strip overlap | `overlap` | 0 |
| MDI-FORMAT:172 (the list) | all of the above | delete the row |
| MDI-FORMAT:371 chroma count | `count_over_full_chroma` | 0; tested at 128 M now |

Also, not pending lines: `§1`'s "100, 300 or 400" dpi is 96, 200, 300 or 400; "34720 pages under 1649 high or 2177 wide: none" is not so on the share (1206 high, 1148 wide, end test passed, no key); marks in vector files exist (§6 "not surveyed": 25 pages in 6 files); §5 "The end test
catches a wrong reading of the coder" does not hold for code 4 alone (78 of 166 planted faults passed it).
Not answered here: refusals of 34719 pages (§2, vector census) and of the marks' content (§13).
