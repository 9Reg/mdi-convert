# Marks: where MODI keeps drawn annotations (2026-11-24)

Shapes and numbers only. All python3 -I -B stdlib, C without libraries. Blobs, key pages and `render` inputs are private and outside the repo.

| Probe | Does |
|---|---|
| `survey.py` | list of paths (one a line, or tab-separated with the path last) -> tags of every page, blobs of 37686; goes on after a stop; never walks a folder |
| `census.py`, `text.py`, `xmlshape.py` | counts over blobs: strokes and boxes; text nodes (control words, never text); XML elements |
| `ink.py`, `isf.py`, `packet.py` | tag 37686 to XML nodes; ISF container; packet arrays |
| `under.c`, `layer.py` + `keypage.py` + `layerdiff.py` | the page without marks, and the pixels that differ from the key (34720; 34718) |
| `marksin.py`, `render.c` | a page's marks drawn over it and compared with the key, every pixel |
| `verify.py` | every stroke of the six marked samples decoded again, counted by the spec's author: `python3 -I -B verify.py <test-media>` -> 30 pages, 617 of 617 strokes (228 highlighter, 389 pen), 1,851 arrays, 61,647 points, 9 text nodes, container as 13.1 on 30; arrays by table 2..7: 1085 397 176 92 64 37 |
| `fill.py` | a fill of some opacity against the key: box, formulas, control opacities |
| `picture.py` | a picture mark against the key: box, scaling (numpy and Pillow in Docker, `--network none`; the JPEG is taken out of the node into scratch) |
| `share.py` | `<Tahoma.ttf>` and blobs: node shape, boxes, ISF tag order, the largest of everything capped, the scaled notes' layout (counts and sizes) |
| `notefit.py` | do the notes' texts fit their boxes in Tahoma 9 pt: counts (fontTools; the font is macOS's own) |
| `cover.py` | byte map of an MDI |
| history: `bab.c` `arr.py` `ends.py` `alt.py` (table search, against `packet.py` as of 0fd3c42), `draw.py` (first render; `fit.py`, `edges.py` in git) `chars.py` `pick.py` | |

## Result

| What | Judge | Count |
|---|---|---|
| Strokes of the raster list that decode with every array ending on the next algorithm byte or the stroke's end, spare bits 0 | the bytes | **862 of 862**, no refusal |
| Strokes' boxes against the XML `BoundingRect` (points and half the tip) | 1/1000 inch | 447 within 0.5, 409 within 1, 6 within 2, none further |
| Highlighter pages, every pixel (14 pages 34720 of samples 2 and 4, 2 pages 34718 of sample-mdi-34718+34720-3) | converter's key | **15 of 16 pages exact**; 2,129,234 mark px, 5 wrong (all on sample-marks-4 page 9 from 0) |
| Pen pages, every pixel (6 pages pen only, 6 mixed) | converter's key | 80-90% of pen px exact (30,077 wrong on the 12 pages), the rest mostly one coverage step of 32; mean error 1.0-1.6 of 255 on the pen-only pages; 806 px off by more than 24 |
| Text nodes (9 on 2 keyed pages) | converter's key | **the converter draws no text**: 7 nodes with opacity 0 change no pixel; 2 with opacity 255 are a filled box and nothing else, exact (101,073 px, 0 wrong) |
| The page under the marks | converter's key | on the text-only and highlighter-only pages no pixel differs outside a mark |

The converter leaves a text node's text out (in this VM; MODI's own viewer is not tested). Whether the PDF shows it was 9Reg's, and he ruled it: yes (2026-11-24; spec 0001 §3c).

## Second set of keys (2026-11-24, same day): opacity 128, the picture, scaled text

`sample-marks-6` (the list's line 264: 43 text nodes and the picture on 2 pages) and `sample-marks-7` (line 281: the opacity-128 note). With these all 53 text nodes of the raster list are keyed. Pages from 0.

| What | Result |
|---|---|
| Opacity 128 (marks-7 page 2) | the box of 13.6 is exactly the differing pixels (1,031,765, none outside); the key is a function of the page's value in each channel (107, 98, 108 values). `fill.py`: r(c a) + r(p (255 - a)), the pen's formula, **0 of 3,095,295 samples wrong**; one rounding of the sum is the same here; opacity 127 1,468,276 wrong, 129 1,031,790; cut 1,309,771; >> 8 873,141 |
| Scaled text (marks-6 page 0: one of width 0.877, one of height 1.104; page 1: one of height 1.164; all opacity 0) | page 1: 0 px differ from the page beneath, page 0: none outside the picture's box. The converter draws nothing for text, scaled or not |
| Picture (marks-6 page 0) | 912 x 1216 JPEG, 4:4:4, orientation 1, box 438 x 558 px exact (edges as 13.6's; 244,403 of 244,404 px differ, none outside) |
| Its scaling (`picture.py`) | The kernel, fitted free (33 weights each way, alternating least squares), is a trapezoid: the overlap of the target pixel's area with each source pixel. Area average with one rounding 62.33% of px exact, max 1; x rounded to 8 bits first, then y 95.06% (y first 52.69%); with the step N / n cut to 1/65536 source pixel 98.65%; weights cut to 1/65536 99.34%; a cut source pixel's two weights summing to the full weight, as 13.7 has it, **99.69%: 766 of 733,212 samples wrong, all by 1** |

| The decoder (2026-12-04, `tests/media_picture.rs` writes zune-jpeg 0.5.15's RGB, `picture.py --rgb`) | The JPEG: baseline, 1 scan, 4:4:4 (our pre-scan and Pillow agree), YCbCr (zune), an Adobe APP14 with transform 1, an ICC profile of 3,144 bytes (applied by neither decoder), Exif orientation 1. zune against Pillow (libjpeg-turbo) on the picture itself: **28,251 of 3,326,976 samples differ, largest 3** (23,424 by 1, 4,801 by 2, 26 by 3; 22,124 higher, 6,127 lower; evenly over the three channels). Scaled by 13.7's rule against the key: **7,991 of 733,212 samples wrong (6,223 high, 1,768 low), 1 of them by 2**, 97.06% of px exact (Pillow's decode: 766, all by 1). Past the bar of "off by at most 1": **9Reg decides the bar** |

Not settled: the picture's last 766 samples (no pattern by row, column or channel; a decoder's rounding of the JPEG is the likeliest cause, untried: another JPEG decoder). Tried on them: 1/32 to 1/4096
weights, other roundings of the shift (up to 68 off either way) and of the inverse, accumulating the weight from the source side: all worse.

## Where the marks are

Byte map of 20 MDI files of test-media: no unexplained bytes. Tag 37686 is the only place of marks found. Tags 37677 and 37678 (2 pages of one file,
reference-34718-1) look like text and positions of another writer: not marks.

## The raster list, read in full (a floor)

312 files (all read), 2,217 pages: 2,113 of 34720, 65 of 34718, 38 of 4, 1 of 34719. Extra tags: 37677 and 37678 only, 2 pages of one file.
**47 pages in 10 files carry tag 37686** (45 of 34720, 2 of 34718); 916 nodes: 862 ink, 53 text, 1 picture. The earlier "44 pages in 8 files" was the list
up to about line 195. Vector-only files (34719) and the rest of the share are not in this list: every count here is a floor.

| Line of the list | Pages with marks | Ink | Text (opacity 0 / 128 / 255) | Picture | Sample |
|---|---|---|---|---|---|
| 113 | 1 | 10 | | | 3 |
| 161 | 4 | 82 | | | |
| 166 | 18 | 292 | | | 4 |
| 169 | 7 | 306 | | | 2 |
| 174 | 10 | 163 | | | |
| 181 | 1 | | 1 / 0 / 0 | | 5 |
| 184 | 2 | 9 | | | sample-mdi-34718+34720-3 |
| 195 | 1 | | 6 / 0 / 2 | | 1 |
| 264 | 2 | | 43 / 0 / 0 | 1 | 6 |
| 281 | 1 | | 0 / 1 / 0 | | 7 |

Ink kinds: yellow highlighter 340 (colorref 65535, width 3, height 175, tip 1, flags 20, ROP 9); red pen 352 (255), dark blue pen 61 (10040115 = RGB 51,51,153),
black pen 109 (no colorref) (pens: width 15, height 15, no tip, flags 20, ROP 13). One stroke, one transform, one attribute block per ISF, always; transforms
axis-aligned with whole-number shifts, 11 scales. Packet description `56` (pressure) in all; two metric blocks of the same numbers in two orders.
Tables seen: 2 (1,538 arrays), 3 (548), 4 (229), 5 (123), 6 (94), 7 (54). Algorithm byte 80 and 81 never; no other algorithm ever.
To run again over another list: `python3 -I -B survey.py <list> <private folder>`, then `census.py`, `text.py`, `xmlshape.py` on `<folder>/*t37686*`.

## ISF code tables: searched against published

S61 (Microsoft's dotnet/wpf `HuffCodec.cs`, only its table rows, their sizes, the index check, the few accessor lines between them and the signature line of one method read; no second file opened) prints eight tables; an array's
algorithm byte `10 iiiiii` names the table i. **The two tables found by search agree with it**: table 2 `0 1 1 1 2 4 8 14` (then `22 32`, not reached by any
stroke), table 3 `0 2 2 3 5 8 12` (then `16 24 32`; 16 is reached). The bases (1, then + 2^(bits-1)), the sign in the last bit, the byte alignment and the second
differences from (0,0) were measured before and were not taken from S61. Tables 4-7 come from S61, and 500 arrays judge them: all end to the byte. Not seen
in any file: tables 0 and 1, and the longest codes (over 14 bits in table 2, over 16 in 3, over 16 in 4, over 16 in 5 and 6, 8 in 7). A decoder may carry the
whole published tables.
The recall the earlier agent had of these tables (stated before the ruling) is in git (0fd3c42) and PROVENANCE.

## Section 13. Marks (final form for MDI-FORMAT; values in HIMETRIC = 1/100 mm unless said)

**13.1 Container.** Tag 37686 (UNDEFINED, at most one per page): LE u32 `2`, u32 unpacked size, u32 `1`, u32 `ffffffff`, u32 `0`, then one zlib stream that inflates to
exactly the named size: an OLE2 compound file holding one stream, `InkStream`: 8 bytes `00 40 00 00 00 00 00 50`, FILETIME (8 bytes), `01 20 01 00`, `78 56 34 12`,
u32 length of the XML, the XML, `00 00 00 ff ff`. The same in all 47 pages.

**13.2 XML.** `InkSegment` (`urn:schemas-microsoft-com:modi:richink`): `Version` 1, `LanguageID` 1033, `EmusPerHostUnit` 914.4 (one unit = 1/1000 inch), `SegmentWidth` and
`SegmentHeight` (the page in units), `SegmentLineHeight` 330, `Content` with one `HostedNode` per mark, drawn in document order. A node: `BoundingRect` (where it is on the
page), `HostedBoundingRect` (before the transform), `Guid` (the kind's: one for ink, one for text, one for picture, the same in all files), optional `ScalarTransform` Mat1..Mat9 (row order; x' = Mat1 x + Mat3,
y' = Mat5 y + Mat6, the rest 0 0 0 0 1), `HostedContent` with one of `InkStroke`, `Text`, `Image`, each `base64:` text. `BoundingRect` = the transform of `HostedBoundingRect`, to
the unit, in every text and picture node (14 shifts, 1 width and 2 height scalings of text, 1 picture scaled in both). No ink node has a transform; its two boxes differ
by 0-3 units, and neither is needed.

**13.3 Ink node.** One ISF stream (S60): version 0, length, then tags. Read: 29 size, 3 / 2 attributes, 5 packet description, 25 metrics, 16-18, 20, 21 transforms (packet
unit to HIMETRIC), 9 and 23 indexes, 30 ids, 10 stroke; 0 skipped. Attributes: 68 colorref (absent = 0), 69 width, 70 height, 71 tip (absent = ball, 1 = rectangle), 72 flags,
87 ROP. Stroke: count n, then arrays X, Y and one per property of the packet description (pressure, never drawn: flag 4). An array: algorithm byte `10 iiiiii` (i = 0..7), n codes, zero
bits to the byte. A code: q ones, a zero, bits[q] more bits; q = 0 is 0; else the last bit is the sign, the rest + base[q] the magnitude (base[1] = 1, base[q+1] = base[q] + 2^(bits[q]-1)).
The codes are second differences: the double running sum from (0,0). Tables by i (bits[0..]):

| i | bits |
|---|---|
| 0 | 0 1 2 4 6 8 12 16 24 32 |
| 1 | 0 1 1 2 4 8 12 16 24 32 |
| 2 | 0 1 1 1 2 4 8 14 22 32 |
| 3 | 0 2 2 3 5 8 12 16 24 32 |
| 4 | 0 3 4 5 8 12 16 24 32 |
| 5 | 0 4 6 8 12 16 24 32 |
| 6 | 0 6 8 12 16 24 32 |
| 7 | 0 7 8 12 16 24 32 |

A point in page pixels: (packet x transform) x dpi / 2540, float, no curve fitting, no thinning of points.

**13.4 Highlighter** (tip 1, ROP 9): tip sides w = max(1, width x dpi / 2540), h = max(1, height x dpi / 2540) pixels (the width is never over 1 here). For each point: left, right = floor(x -+ w/2 + 0.5),
top, bottom = floor(y -+ h/2 + 0.5 + e), e = 0.0064 (any value in 0.0062..0.0066 gives the same pixels on all 16 pages; 0.0058 costs 58 pixels, 0.0070 61, 0 costs 932 px; e is measured, its
reason is not known). Between successive points: the convex hull of the two whole-pixel rectangles, filled as GDI fills a polygon (a pixel is in when left <= x < right and
top <= y < bottom at its whole-number position). The union of a stroke's hulls: pixel = pixel AND colour, once per stroke.

**13.5 Pen** (no tip, ROP 13, flags 20): ball of diameter width. Antialiased: alpha = round(255 c / 32), c = samples of 8 x 4 a pixel; then, per channel, per stroke in document order,
round(colour x alpha / 255) + round(page x (255 - alpha) / 255), rounding half up. That compositing is exact: some alpha explains 99.9-100% of the pixels of the red and black pages, and the
alphas seen are the 32 steps (the others are where two strokes meet). Shape: each segment is a quadrilateral, each point a disc (12 points used), x and y + 0.5, vertices rounded **up** to
1/16 pixel, samples at multiples of 1/8 and 1/4 pixel, left and top edge in. Tried, pixels wrong on 4 pages of 44,154 mark px: vertices unrounded with the best shift 9,110; rounded to nearest 16,274; up 5,383
(equal to nearest with a shift of 1/32); tip scaled by 0.5% 6,533 and 6,658; 8 to 64 points of the disc 5,333-5,709. Pen points rounded to pixels: worse (34 against 18 mean error).

**13.6 Text node.** `base64:` of u32 header length 12, u32 fill COLORREF, u32 fill opacity 0..255 (0: 50 nodes, 255: 2, 128: 1), one RTF string, a zero byte. The converter draws the
fill only: the `BoundingRect` in pixels, edges rounded (floor(v + 0.5), right and bottom out), the colour at that opacity (0 = nothing, 255 and 128 exact). It draws no
text and no border. RTF of all 53 nodes: three groups deep at most, words (nodes x count) `rtf1 ansi ansicpg1252 deff0 deflang1031 fonttbl f0 fnil fcharset0 colortbl red0 green0 blue0 generator viewkind4
uc1 pard cf1 f0 fs18 lang par` and `\*`: one font, Tahoma, 9 points, black, no bold, italic, alignment or indent; 63 `par` in 53 nodes, 2 nodes with two `\'hh` bytes (code page 1252), no `\u`.
A renderer's subset is exactly these: one font at 9 points, line breaks at `par`, wrapped inside `HostedBoundingRect`, then the node's transform. Margins and line height have no
key. (What the RTF words mean is common knowledge; a decoder that implements it should register the RTF specification first.)

**13.7 Picture node.** One seen (line 264): `Image` = `base64:` + a whole Exif JPEG (starts ff d8 ff e0, ends ff d9, 506,642 bytes), no header; drawn in
`BoundingRect`. Its key is above; MDI-FORMAT §13.7 has the rule, and the first bytes are `ff d8 ff e0` (JFIF, then Exif), not e1 as first noted.

**13.8 Refused, named, never guessed:** another 37686 header or size; an `InkStream` with another prefix or tail; an unknown ISF tag or attribute; an algorithm byte other than 80-87; a prefix longer than the table;
bytes left after the last array; a transform with rotation; tip, ROP, flag or pen size values other than the two kinds above (a width above one pixel at tip 1 is not judged); a
node kind other than the three; a matrix with rotation or perspective. Caps: zlib output, XML length, nodes, points per stroke (n is bounded by the bits), values (31 bits).

## Open

- Highlighter, 5 px on sample-marks-4 page 9 from 0 (they survive e in 0.0062..0.0066). Reason of e.
- Pen outline: about 10-20% of pen pixels one or two coverage steps off (`render.c`, `ball`). Not tried: one outline polygon of a whole stroke with joins, as GDI+ widens a path,
  instead of a union of quadrilaterals and discs.
- The picture's last 766 samples, off by 1 (above); with zune-jpeg's decode 7,991, one by 2 (above): the bar is 9Reg's. Another Exif orientation, an enlarged picture: not seen.
- Vector files (34719): surveyed 2026-11-24 with the other 448 (72 pages in 16 files, 25 of them vector); counts in MDI-FORMAT §13. No key for a mark on a vector page here.
