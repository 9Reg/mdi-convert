# Notes: code 34718

Key polarity: Pillow's G4 decode, TIFF Photometric 0, no FillOrder tag; black = 1 here. 27 34718 pages by the
IFD (sample-mdi-34718+34720-4 holds 4, not counted in MDI-FORMAT §11's 23). Two RGB keys (file 3 pages 8 and 14) were
thresholded at 128 and are in the totals below; their first 15 and 28 bands are exact, so the marks sit lower on the page
and are not in those bands of the 34718 stream.

## Step 1. Outer shape: settled
Strip bytes 0-39 as MDI-FORMAT §12. Bytes 30-31 vary between pages (5 values seen), tied to nothing found (working: uninitialised);
the decoder does not use them. Payload from byte 40 is bands of 60 rows, top to bottom, each starting on a byte.
`loc.py`: the 122 flag bits predicted from the key were found, byte-aligned and in order, in 1,069 of 1,075 bands that have a uniform
row (the 6 misses: 4 on the two RGB pages, file 3 p2's last band of 27 rows,
and 1 in sample-mdi-34718-1; not looked at). A match is 15 bytes, so a chance match is not a worry.

## Step 2. Coder: settled as a model, from S26, on band 0
Per context: k = k' >> 4, k' starts 16. Word '0' = 2^k right predictions, k' += [3 3 4 5 6 8...]; word '1' + k bits r (MSB first)
= r right predictions then one wrong, k' -= [0 3 6 6 8 10 12...], not below 0. Each context has its own counter and reads a word
when it runs out (S26's counter-per-context text; a single global run fails). Counters are dropped at each band start; k' and the predictor
persist across bands (blank and uniform rows touch neither). Template: 10 pixels, 3 + 5 + 2
(row -2: x-1..x+1; row -1: x-2..x+2; row 0: x-2, x-1), outside = white; S26's example has 11 (3 + 5 + 3).
Predictor Q: 0..7, white when Q >= 4, +1 on white, -1 on black. Its start value is by the number of black pixels in the context:
0..10 -> 7 7 6 5 5 4 3 3 2 1 0 (from `qi3.py`; the values for 0 and 10 are not pinned, 8 and 9 only weakly).
x = 0 of an active row is coded like any other pixel, although the flags give its colour.

## Step 3. Scores (free-running, `blc.c`)
No constants were fitted on held-out pages separately: the table in step 2 came from band 0 of all pages, so nothing here is held
out except bands after the first. Band 0 (or first coded band): 14 of 27 pages exact, 25 of 27 under 5 wrong pixels.
Coded bands (blank ones not counted) before the first band with over 200 wrong pixels: 157 exact, 120 with 1-200 wrong (875 px in all).
Every page loses sync somewhere: `score.txt`, summed up below. No page is exact, and no page reaches its end byte.
In bands with at most 4 wrong pixels all 147 wrong pixels are white in the decode and black in the key, and the decode goes on
correctly past each one (if they were wrong context pixels the rest of the band would be garbage). At the first bad
band of 7 pages (file 3 p1, 11, 12, 15, 17, 19, 20) the missing pixel is the last black pixel of a long horizontal run (file 3 p19: the last but one), and the row below starts
its own black run in exactly that column: a one-pixel step of a near-horizontal line. Pages whose lines step the other way mostly pass band 0 (file 3 p6, p7, p8, p13, p14, p18;
p9 has one such pixel). Not explained: the converter may add the pixel after decoding, or the stream may carry it in something not decoded.

First bad band per page (band, mode, wrong px): reference b20 17; s-1-p0 b0 152; s-1-p1 b2 m0 13680; s-2-p1 b1 m0 217; file 3 p1 b0 1, p2 b11 6, p4 b2 1,
p5 b0 1, p6 b5 2, p7 b4 2, p8 b15 691 (RGB), p9 b0 1, p10 b0 3, p11 b0 1, p12 b0 1, p13 b4 1, p14 b28 (RGB), p15 b0 1, p16 b0 3, p17 b0 1,
p18 b5 3, p19 b0 1, p20 b0 1; file 4 p3 b4, p4 b4 m0 6, p9 b1 2, p10 b0 3690.
Desync bands (over 200 px): reference b30 m0, p1 b33, p7 b22, p18 b21, p5 b21, p12 b21, p11 b20, p2 b24, p10 b14, p13 b14, p19 b14, p16 b14, p9 b15, p15 b11,
p20 b12, p17 b10, p6 b8, p4 b5, s-4-p4 b5 m0, s-4-p9 b15, s-4-p3 b4, s-1-p0 b1.

Controls, as (pages with first coded band exact, pages with it under 5 px wrong), of 27; base 14, 25:
global run 0,1; template n-row 1 px 0,0 / 3 px 0,1; outside black 0,0; outside = edge pixel 9,20; k' start 32 0,1 / 0 0,0; G 8 0,1;
Up+1 at k 0..5: 1,1 / 0,1 / 0,0 / 0,0 / 0,0 / 0,0; Dn+1 at k 0..6: 1,1 / 1,1 / 3,3 / 1,1 / 1,1 / 1,1 / 1,1;
predictor max 8: 1,2, 6: 2,2; flat start 4: 1,1, 6: 1,1; x = 0 taken from the flags 2,2. Counters kept across bands: band 0 unchanged (14, 25) but
all bands 14 exact against 157; k' and predictor reset each band: 0 exact. Max run 2^14 not tested.

## Ruled out
Global run; reset per band; a single predictor start value; 11-pixel template; an offset table (bands follow each other). Arithmetic and MMR coders were not
tried: the model above already reads every band 0.

### Open after step 3 (for the next agent)
1. The missing black pixel (147 of 147 white-in-decode): find the exact rule. Inputs: `seg.py`, `row.py` at file 3 p20 row 20 col 1968,
   p1 r26 c2234, p12 r14 c2234, p17 r12 c1862, p11 r16 c1894, p15 r18 c2266, p19 r20 c2234, p13 b4 r54 c390, p4 b2 r12 c120, p9 r8 c2202. If it is a step filter it also explains the
   "bad px" in the 120 near-exact bands; check the count of candidate positions that stay white.
2. Desync: the first bad band with a large count per page (list above). Suspects, untested: the predictor start table for the contexts not pinned
   (8-10 black pixels), k' cap (KMAX 14 in `blc.c` is not measured), wrong rows from 1 feeding context, mode '00' bands (no flags; desync seen at s-1-p1 b2,
   reference b30, s-4-p4 b5; only 4 reached intact, mode '11' never seen before desync).
3. s-4-p10 b0 and s-1-p0 b0 fail from row 53 c236 and row 4 c1482; there the start values of the contexts with both bits are first suspects.
4. Not checked: white uniform rows inside a mode-01 band touching the predictor (no), whether an all-black band is '100', the 37677-37681 tags, the two RGB pages' marks.

## Step 4 (2026-11-24, coordinating session): the desync is gone; the missing black pixels are the converter's
Replaces step 3's open items 1 and 2 (and the "k' cap not measured" suspect). The defaults of `blc.c` are now these rules.
- **k' is capped at 224 (14 x 16), not 239 (settled).** `CAP` swept 216..246: coded bands before desync 157 exact at 239, 684 at 224 (222: 122, 226: 176).
- **A mode-01 band always carries 60 + 60 flag bits, also the short last band; only its real rows have pixels (settled).** With flags for the real rows only, 25 of 27
  pages end on their last byte; with 60, 27 of 27 (a last band of 18 or 27 rows; a mode-00 last band has no flags and its real rows only).
- **End test: 27 of 27 test-media pages end on exactly their last byte.** Mode `11` does not occur. Address and undefined-behaviour sanitizers report nothing on them.
- **Controls on that test (`ctlend.py`, pages of 27):** predictor start moved by 1 for counts 2..8: 0; count 1: 9; count 9: 3 and 1; counts 0 and 10: 27, so 7 and 6, 0 and 1 are not told apart there;
  cap 208, 222, 223, 239, 240: 0, 225 and 226: 1; k0 2: 0; predictor max 6: 0; outside = edge pixel: 20.
- **The missing black pixels are the converter's drawing, not the decode (settled on seven pages of file 3, 368 pixels).** All 368 are white in the decode, black in the key, at even x and even y; with the
  position mod 4 and the 5 x 5 neighbourhood every one is explained and no same-pattern pixel stays white (many patterns occur once, so the 3 x 3 figures carry the weight: 290 of 368 in pure patterns, one corner pattern 22 of 22 at
  (y 2, x 2) mod 4). An ordered dither of a smoothed image has this shape; its exact rule was not worked out and the decoder does not need it: a pixel the decoder got wrong
  would be a wrong context and lose sync, and these pages end exactly. By page: 20 of 27 have only even / even pixels, 3 more nearly (reference-34718-1 p1 68 of 69, sample-mdi-34718+34720-4 p4 60 of 63,
  -3 p2 766 of 767); the RGB pages p8 and p14 hold the marks (a quarter at even / even, as a drawn area would).
- **Less sure:** sample-mdi-34718+34720-1 p1 (halftone-like: 25,309 white -> black, 21,922 even / even, 368 black -> white) and sample-mdi-34718-1 p0 (216 and 6). Both end on their
  last byte; with 5 x 5 and mod 4, 106 of 11,490 repeated flips sit in mixed patterns (a wider window is the likely reason, not shown).
- **Held out (`held34718.py`, files on the share whose content is not in test-media; counts only):** 14 files, 38 pages: 33 end exactly. The 5 others: one file of 3 pages has the marker
  **`BLCT`**, not `BLCR` (400 dpi, 3307 x 4676 and 4676 x 3307; byte 30 is 6, payload starts `96 00 06 00`): another variant, not decoded. The other two are BLCR pages 1 and 3 (of seven) of a
  400 dpi file, 3386 x 4394, that lose sync early (about band 11 to 14); its other five pages end exactly. Ruled out on these two: rows padded to a multiple of 8, 16 or 32 (breaks pages whose widths are 2550,
  2539, 2520, 3386: the row is the image width as it is), predictor starts for counts 0 and 10, outside = edge or flag, steps past the tables (up at k > 5, down at k > 6).
- The strip bytes 16-17 are 0 on most pages, 6 on 2 and 0xc78 on 1 (share): uninitialised or unused, not used here.

### Open after step 4 (for the next agent)
1. Two BLCR pages (held-out, 3386 x 4394) lose sync in an early band: no key yet (a converter run in the VM makes one). Suspects: a band kind not met (all black `100`, mode `11`), a state only very dense or very white 400 dpi pages reach.
2. `BLCT`: the second variant, one file of 3 pages. Header and payload not mapped.
3. The converter's dither rule (not needed for the decoder).

## Step 5 (2026-11-24): the two failing BLCR pages, then `BLCT`
Two more files: sample-mdi-34718+34720-5 (7 pages of 34718, the 400 dpi file of step 4's held-out test) and -6 (the 3 `BLCT` pages). Their keys are Microsoft's converter's, as before.

### 5.1 Rows are padded on the right, and the padding moves the predictors (settled)
- Pages 1 and 3 of file 5 are the only BLCR pages of the 34 whose ink touches the right edge of a row whose width is not a multiple of 8 (3386 = 8 x 423 + 2). Page 1: first ink there row 728, first wrong pixel row 730;
  page 3: first ink row 738, first wrong pixel row 739. (sample-mdi-34718+34720-4 p4 has edge ink too, width 2496 = 32 x 78: no padding, and it ended exactly before.)
- Letting the edge contexts free on page 3 and judging by the key (`edge.c`): row 739 x 3384 allows one context only, 0x01c: pixel 3386 of row 738 is black. Row 740 the same: pads of rows 738 and 739 black. Page 1 allows no
  choice at all past row 730 x 1353; there the context (0x043, predictor 4) wants predictor 3, and 0x043 is what a pad pixel at row 729 x 3386 would have: so pads update the predictors.
- **Rule: a row of coded pixels is continued to a multiple of 8 pixels with copies of its last pixel. The pads are context for the next two rows, and each one updates the predictor of its own context, but takes no counter step and no bit.**
  A one-colour row's pads have its colour and touch no predictor. Beyond the pads the outside is white.
- **34 of 34 BLCR pages end on their last byte.** Controls (`ctlend.py`, pages of 34): no padding 32, to 4 pixels 33, **to 8, 16, 32: 34 each (not told apart)**, to 128: 32; pads white 32, black 27, the predictor's guess 32, the pixel two to
  the left 32; pads without the predictor update 32. Step 4's controls stand; new: start value 1 for count 10: 33 of 34 (so 0 is right, on one page); counts 0 = 6 or 7 still not told apart.
- Key against decode, the 7 pages (14.9 M pixels each): white -> black 91 to 413 a page, 1,479 of 1,524 at even x and y; black -> white 0 to 5 a page (17): the converter's, as step 4.
- Held out again (`held34718.py`, after file 5 and 6 left the held-out set): **12 files, 28 pages, 28 end exactly**, modes 00 01 10 11 = 707, 678, 235, 0. Not checked there: whether any page tells padding to 8 from 16 or 32.

### 5.2 `BLCT`: the container, and two of its three layers (one file, 3 pages: working unless said)
`blct.py` splits a page and prints the numbers below; `resi.py` scores the residue. Offsets count from strip byte 24, where `96 00 BLCT` starts; its height and width are as in `BLCR`.

| From byte 24 | Content | Page 0, 1, 2 |
|---|---|---|
| 16 | `96 00`, `06 00` | |
| 20-35 | 16 bytes, equal on all pages (a document id) | |
| 36, 40 | page number; 0 | 0 1 2 |
| 44, 48- | 5; then five section offsets (the first is 0x44) | |

Every section is four letters, a u32 length of what follows, then content; **all 15 lengths fit their offsets exactly** (`BITV`'s counts the bit bytes only, after one more u32).

| Section | Content | Measured |
|---|---|---|
| `BITV` | u32 N, then N raw bits (MSB first), one per mark on the page: 1 = its own shape, 0 = a pointer | N 528, 855, 609; ones 325, 322, 316 |
| `PTRS` | u32 count of zeros of `BITV` (203, 533, 293: equal), u8 flag; flag 1 only: u32 = the ones (322, 316); then zlib blocks, each u32 raw size, u32 packed size, data; the blocks end on the section's end | raw sizes 203; 533 and 416; 293 and 408. First block values 0-56, 57-190, 58-241 |
| `RESI` | `96 00 BLCR`, 2 bytes, height, width, bands: a whole-page BLC image | ends exactly, 3 of 3 |
| `PAGE` | u8 1, then the same: an atlas, the shapes side by side, flush with the top row | ends exactly, 3 of 3: 9998 x 84, 7010 x 94, 6130 x 94 |
| `POSI` | u16 x, u16 y (149,154; 4479,74; 4471,35); u32 N; u32 L; u32 N; N raw bits; four `BPGR` streams | ones in the bits = L = 98, 217, 173 (exactly) |

- **`RESI` is everything but the shapes (settled on 3 pages):** all its 510,093 / 1,240,615 / 1,179,920 black pixels are black in the key, none white; moved one column 33,148 / 165,749 / 155,683 are not, one row 15,840 / 146,406 / 140,987.
  The key has 218,702 / 165,443 / 112,806 black pixels more: the placed shapes (and the converter's dither, if any).
- **Atlas (settled on 3 pages):** the last row holds single black pixels, one at the last column of each shape (the next to last row is white; the last marker is at width - 1; every marker column is otherwise blank; no other
  column is blank). So a shape's box is the columns between markers. 325, 300, 300 shapes, 8 to 96 wide with the marker column. Page 0: 325 = the ones of `BITV`. Pages 1 and 2 have 22 and 16 ones more than shapes. BLC needs no new
  rule for `RESI` and `PAGE` (widths 9998, 7010 and 6130 are all not multiples of 8).
- **Lead (not tested):** pages 1 and 2, the second `PTRS` block (416, 408 bytes for 322, 316 ones) opens 00 01 02 03 cd 04 05 06 (page 1) and ff 00 1d 00 41 (page 2): atlas indices with an escape for two-byte ones or repeats;
  the first block's values start where another page's end (0-56, then 57 up): a document-wide shape table.
- **`BPGR` (header settled, coding open):** u16 20 (header size), u16 110, `BPGR`, u32 2, u32 B, u32 count, data. Streams per page: count N, N, L - 1, L - 1 (so x, y steps inside a line, x, y steps to a new line: lead).
  (B, bytes): page 0 (6, 348) (7, 208) (11, 142) (11, 97); page 1 (10, 666) (6, 234) (13, 372) (8, 192); page 2 (10, 469) (5, 164) (13, 298) (9, 157). B is 5 to 13: the number of bit planes is the first guess; the name reads as bit plane
  Golomb-Rice, which is the coder S7, S9 and S14 publish (§10's RLGR is its later form). Sizes and starts are in `blct.py`'s output; byte offsets in `POSI`, page 0: 90, 458, 686, 848.
- Not run: `exp.py` and `key.py` with file 5 and 6 added to their lists (the same code, as one script in scratch, made the raw files used here).
- Not checked: whether a glyph is placed by its top left; `96 00 06 00`'s 6; what the `PTRS` flag and the byte-30 values 0x104 and 7 (`PAGE`), 0x12 and 0x0c (`RESI`) mean; nothing is tested on other BLCT files (only these 3 pages exist).

### Open after step 5 (for the next agent)
1. `BPGR`: decode the four streams of `POSI`; page 0 first (528 marks, single-byte pointers, 325 = atlas shapes). The key minus `RESI` gives the target: the placed shapes' true boxes (locate each atlas shape in it, in order of `BITV`, starting at (149,154)).
   Start with the 97-value streams (142 and 97 bytes, 11 planes) and the L ones of the line bits. End test: the stream's last byte.
2. Pages 1 and 2: the second `PTRS` block and which shape a pointer names (a document-wide table across pages: 22 and 16 ones have no shape in their own atlas).
3. Padding to 8 against 16 or 32 (needs a page with ink at the right edge and width 8 mod 16 or 16 mod 32); start value for count 0 (7 or 6).
4. The converter's black -> white pixels (17 on file 5; not needed).

## Step 6 (2026-11-24): the shape pointers are solved; `BPGR` is not
Sources: S27 (layout, lead), S13 and S7 (bit-plane coder, lead). One file, 3 pages, so "settled" means exact on all three.

### 6.1 Where the shapes are (settled)
- **The document has one shape table, `96 00 DICT`, in the file's tag 37680** (first page only), a compound file (OLE2): one of its streams (read through its FAT by `dict_cfb.py`; the
  stream name is `prop2` here, match the content, not the name) holds: 0 `96 00`, 2 `DICT`, 6 two bytes (like 30-31, not used), 8-23 the same 16 bytes as the pages' strip bytes 24+20..35 (a document id:
  equal), 24 u32 32 (offset of the table), 28 u32 4001 (its length: 32 + 4001 = the stream's 4,033 bytes), 32 u16 3 (= pages of the document that use it, or a version: open), 34 u16 1, 36 a BLC image
  (`96 00 BLCR`, 2 bytes, height 67, width 3866) that ends on its last byte. It is an atlas like `PAGE`: 242 shapes, last marker at width - 1.
- **`BITV`: 1 = a shape of the page's own atlas (`PAGE`), 0 = a shape of `DICT`.**
- **`PTRS`**: block 1 = the `DICT` index of each 0 mark, in mark order (values 0-56, 57-190, 58-241: never above 241 = 242 shapes - 1). Flag 0: the k-th 1 mark is atlas shape k. Flag 1: block 2 = the atlas index of each 1 mark.
  Values are one byte below 255; 255 escapes to 255 + a big-endian u16. Parsed so, block 2 gives exactly 322 and 316 values, and they use every index 0..299 of the 300 shapes and nothing else (both pages): the 22 and 16
  "missing" shapes are shapes used twice. Whether block 1 has the same escape is working (no value >= 255 seen).
- **Every mark has a key component of its shape's exact box:** 528 of 528, 855 of 855, 609 of 609 marks (`blct_match.py`; components of key minus `RESI`: 528, 853, 608 above 8 pixels); with multiplicity 527, 851, 607. Control: `DICT` index
  off by one 468, 820, 564; atlas index off by one is not a control (the same set of shapes), 527, 850, 607. Exactly equal pixels at the best place: 471, 780, 541 marks; a handful differ by 1-13 pixels, 29, 25, 20 by 20 or more
  (not looked at; lossy clustering against the converter's drawing, or a wrong place).
- A shape's box is tight: no atlas shape has a blank top row or a blank left column.

### 6.2 The true positions (working: `blct_dp.py`)
- `POSI`'s first two u16 are the first mark's left x and **bottom row** (page 0: 149, 154: the component is at x 149, rows 141-154; pages 1 and 2 likewise: (4479, 74), (4471, 35)). S27 says bottom edges too.
- `POSI`'s line bits: 1 = this mark starts a new line; the marks of a line run left to right with bottoms within about 2 rows on text. Lines are in about ascending bottom row, not strictly.
  Placing by dynamic program is clean on page 0 marks 0-249 and 413-527; a block of many identical small marks (250-412) is ambiguous. Page 0's lines start at (x, bottom)
  149,154 0,178 1131,477 142,2000 1561,2036 1118,2037 1666,2037 1511,2037 141,2044 143,2085 298,2086 1117,2104 140,2128 494,2128 525,2128 1117,2152 140,2163 141,2199 141,2274 236,2353 ...
- In-line gaps (left - previous right): 2 14 14 3 1 4 1 16 0 2 24 1 3 3 1 2 3 5 3 5 4 1 13 4 3 | 6 | 8 4 | ... on page 0.

### 6.3 `BPGR` (open)
- Each stream's data starts with a byte equal to B (12 of 12), then bits MSB first (the tails are zero padded; half the streams end in a zero byte).
- **Lead, strong: the top bit plane comes first, coded '1' + run, and the run word is 3 bits (k = 3) at the start:** the three line-y streams open 1010, 1001, 1010: run 2, 1, 2, and the first line step of y with the
  top bit set is index 2 (1523 of 2048), 1 (195 of 256), 2 (462 of 512). (Chance: my estimate, not measured.) The x line streams open 1001 (page 0), 1000, 1000: page 0 run 1 is the x step +1131 (index 1); pages 1 and 2
  say index 0 has a value >= 4096, which the x differences do not (+14, -20): so x is not a plain difference to the previous line's first mark on those pages, or page 0 is a coincidence. As a difference with no sign bit,
  page 0 continues 0 1 (index 3 = 1419), 00, 10 (index 7 = -1370) if k falls to 0 after the first 1 and rises again: fits, not proved.
- **Sign lead:** read with one sign bit after the run, the first token of the x streams is + (page 0, index 1: step +1131; next token index 3, +: step +1419), + (page 1, index 0: step +14), - (page 2, index 0: step -20): every sign is
  right, but +14 and -20 cannot have the top bit of B = 13, so either the value of index 0 on pages 1 and 2 is something else, or mark 1 of those pages is misplaced (its best place differs by 56 and 135 pixels), or the signs agree by chance.
  Page 0's third token then reads index 6, +; the true one is index 7, - (1666,1511 to 141): the unexplained point.
- Partial on page 1's y stream, bits 13 on: `100` `110` read as k = 1 tokens give index 0 (87) and 3 (74) of plane 6, as the truth has; the next two (70 at index 5, 74 at index 7) do not follow. Not more than a lead.
- Not found: S13's coder. `bf` search, 26,064 settings (scale 4, 8, 16; start k 2, 3; up, down, up at k = 0; reset at each plane; sign inline or none; refinement bits before, after or in place), judged by the end test on the 12 streams:
  best 4 within 16 bits of the end (k0 2, up 3/4, down 2, up at 0 1/2, all scaled; reset, signed, refinement before), 11 stray runs there, so not a solution. How many a chance setting scores was not measured.
  A wider C search (`bpgr.c`, cap of k, k = 0 rule) was stopped by the time limit before any result. `bpgr_fit.c` (top two planes of four line streams against the true steps): best score is negative, scale 4 and 8, part of the grid only.
  Runs carried over from one plane to the next (kp not reset): best 3 in the part that ran (scale 4), not finished.
- Next for the fitter: fix the truth first (the block 250-412 of page 0, marks 1 of pages 1 and 2: place them by hand from the key), because every fit above is judged on it; then fit plane by plane on page 1 y (bits printed in 6.3's leads, B 8, 216 values),
  which has the cleanest truth; then x, which may be in another reference than the previous line's first mark. Untried: S26's BLC-like k' steps (scale 16, different step per k), a k written in the stream, values in blocks, the N-long
  streams' order (all marks, or the marks that do not start a line first: page 0's first gap above 31 is mark 52, the 42nd such mark).
- Not done in step 6: the full reconstruction and its wrong-pixel counts, what `PTRS`' flag chooses beyond the list, band mode `11` and all-black bands, the padding unit.

## Step 7 (2026-11-24): `BPGR` is solved; the three `BLCT` pages are drawn
Rule from 9Reg that day: scripts print only counts, positions, sizes and bit patterns of `POSI`; nothing of a page or shape is viewed.

### 7.1 What opened it
- True positions: `blct_place.c` lists every place where a mark's shape lies wholly in the key's black (the converter only adds black). Marks 1 of pages 1 and 2 (the x puzzle of 6.3) have one place each, where step 6 had put them.
  So the truth was right and the reading was wrong. (The placements of step 6 not among these lists are only marks with more than 400 places, and page 0's block.)
- **The x line stream holds absolute x, not steps:** `bpgr_lcs.py` looks for the refinement bits of one bit plane as a run inside the stream (longest common run; by chance 15 to 22 bits). Absolute x: 145 of 145 (page 1) and 166 of 166 (page 2)
  bits in a row between lines placed wrongly by step 6, in planes 0 to 8, 26 of 26 on page 0 up to the block without truth. x steps: 21 at most. B says it too: the widest x needs 11, 13, 13 bits, the widest y step 11, 8, 9.
- Every refinement run starts on a byte, and what lies between two runs is the coded part (first-significance bits): so each section was cut out with both ends and its true values known. On those, the published coder (S13) read with the sign before
  the run bits, then a search of its numbers: **158,144 settings, one best (47 of 53 top-plane ones in order; it and its multiples by 2 and 4), the next 37 (a finer multiple of nearly the same numbers)**; the 6 missing are lines of page 0's ambiguous block. No stream's end was used for the choice.

### 7.2 The coder (settled: 12 of 12 streams end on their last byte; `bpgr_dec.py`)
MDI-FORMAT §12 has the rules. Against S13: the same bit-plane scheme, run-length code and scale (4), Dn 5, Uq 2, start k 2; different: Up 3 (S13's typical 4), refinement bits before the coded part (S13 after), the sign between the `1` and the run
(S13 at the end), a byte pad after each coded part.
Controls, streams of 12 that end on their last byte: L 3, 5, 8: 0; Up 2, 4: 0; Dn 3, 4: 0, 6: 1; Uq 0: 1, 1, 3: 0; step down at k = 0 of 1: 0, of 5: 1; start k 1: 1, 3: 0; floor -1, -2, 1 instead of 0: 0; counter kept from plane to plane: 0;
sign after the run 4, no sign 0; coded part first 0; pad after both parts 1, after the refinement only 0, only at the end 1; cap on k 4, 5, 6, 7: 1, 3, 7, 8; **cap 8 and up 12 each: not told apart (no run needs more).** Random data of the same lengths: 0 of 240.

### 7.3 What the values mean (settled: `blct_draw.py`)
- x of the line's first mark = header x (line 0), then the third stream (absolute); inside a line x = previous left + previous width + first stream (the gap). The first stream is 0 at all 488 line starts.
- Baseline Y = header y, then plus the fourth stream at each line; bottom = Y + second stream, line starts too (66, 174, 137 of 98, 217, 173 are 0): S27's "average vertical value" of a line. In step 6's frame the marks were measured from the line's first mark, which is why y did not fit.
- All 763 marks with a single place in 7.1 (295, 210, 258) stand exactly there (`blct_draw.py` counts them when `place0..2.txt` are there). Control, bottom = Y - dy: 151, 144, 143.
- **Drawn (`RESI` or-ed with the shapes) against the key, wrong pixels:** page 0: 25, all black in the key only, all at even x and y (the converter's dither); page 1: 393 (385 even, 8 not); page 2: 476 (466 even, 8 not, 2 black in the decode only).
  Key black 728,795 / 1,406,058 / 1,292,726. The 16 key-only pixels are single pixels at odd x; 15 are in no shape's box, and 1 touches the two decode-only ones (all three in mark 58 of page 2, one of three marks whose shape fits nowhere in the key exactly).
  Step 5's `BLCR` pages have the same: 45 of 1,524 not even, 17 black in the decode only, so this is taken as the converter's drawing, not the stream's (working).
- Controls, wrong pixels on page 0 / 1 / 2: no marks 218,702 / 165,443 / 112,806; marks one right 49,137 / 61,546 / 42,944; one down 45,271 / 47,305 / 34,032; y as the top edge 380,023 / 307,589 / 207,899; dy negated 73,663 / 74,682 / 48,206;
  no dy 49,202 / 50,842 / 30,716; width plus 1: 178,070 / 96,044 / 63,578; first line step plus 1: 45,193 / 47,191 / 33,994.
- No mark falls outside its page (0 of 1,992).

### 7.4 Other loose ends
- **Band modes (`blc_modes.py`, 34 pages and the 7 images inside `BLCT`):** `00` 453, `01` 1,458, `10` 381, `11` 0. All 381 `10` bands are the byte `a0`; `80` was never seen. Reading: first bit = the band is one colour, second = it has the row flags;
  so `11` contradicts itself and an encoder has no use for it, and the bit after `10` is the colour with the same sense as the row flags (1 = white), making `80` all black. Neither is checked by a page. A cheap check exists: change one `a0` of a page
  to `80`, or to `c0` or `e0`, run Microsoft's converter on it (black box) and see what it draws or refuses; not done (it needs the VM).
- **Padding unit**: 8, 16 and 32 end 34 of 34 pages and 7 of 7 inner images; 1 (none) ends 32 and 7 (no ink at their right edges, so they say nothing).
- **`PTRS` flag**: 0 when the marks use the page's own shapes once each in order (page 0), 1 when some are used again (pages 1 and 2: 22 and 16 more uses than shapes), so the list is needed: consistent on three pages, the only ones.
- **Strip bytes 16-17**: `ff ff` on all 37 pages of test-media (34 `BLCR`, 3 `BLCT`), part of the constant 0-23. The list "0, 6 or 0xc78" came with step 4's held-out pages on the share and cannot be repeated here; bytes 30-31 are `06 00` on the 3 `BLCT` pages and varied on the others
  (00 c0, 00 00, 3a 00, d4 77, 67 2e, 80 0a): most likely those two bytes were meant (read from 24 instead of 0, or 14 off). The spec's row is corrected to what is measured.

### Open after step 7
1. `11` and `80` bands, the padding unit, the start value for count 0: each needs a page that shows it, or the converter on a made page (7.4).
2. Values the streams never show: B = 0, a plane coded with k above 7, dx not 0 at a line start (added anyway, as the arithmetic of the stream does), a `BPGR` with u32 other than 2.
3. `DICT`'s u16 3 and the meaning of `96 00 06 00`'s 6; one file, three pages: a second `BLCT` file would test all of it.
