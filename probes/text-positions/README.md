# Tag 37681: the positions of 37679's words

Question (2026-11-24): can the OCR words of tag 37679 be placed on a scanned page? **Yes: 3368 of 3370 pages decode to the last byte.**
Sources: the bytes of 448 of 9Reg's files, and published specifications (S5: "other objects (images, tables, hyphens)"). Method as in
`specs/PROVENANCE.md`. Numbers only: nothing here prints page text, names or pixels. The layout and the rules are in `SPEC-TEXT.md`.

| File | What |
|---|---|
| `pages.py <list> <cache>` | reads every page's 37679, 37681 and tags into a cache (holds page text: scratchpad only) |
| `decode.py` | the whole layout, every length checked; `layer()` gives word, box, line |
| `consume.py <cache>` | the end test and the counts |
| `geometry.py <cache>` | boxes against page, lines, order; hyphenation records |
| `score.h`, `ink34720.c`, `inkbi.c`, `ink.py`, `inkshow.py`, `inkpass.py` | boxes against the decoded pixels (34720: `../ptc-34720/ptcfull.h`; 34718 and 4: `refusals.c` of `../census`, branch mdi-30/raster-census) |
| `vec.py <list> <cache>` | vector pages: boxes against EXTTEXTOUTW reference points |
| `SPEC-TEXT.md` | proposed text for MDI-FORMAT §4 and 0001 §3b |

## How it came apart

1. The outer 20 bytes and the zlib stream are the census's. The inflated body is not packed: for the printer's version its length is exactly
   2 C + 9 W + 12 L + 25 (C characters, W words, L lines) on 696 of 696 pages, which gives the columns.
2. The boxes are columns of (gap, size), the gap counted from the **end of the previous box**: the lines' bounds then equal the header's bounds on 696
   of 696; with the gap counted from the previous start, or from 0, on 3.
3. OCR pages (version 01010003) have K zone boxes first. K is not in the tag (no u8, u16 or u32 within 64 bytes of any section's start follows it on
   more than 106 of 1733 pages). It is found by the bounds, uniquely, on 2615 of 2641 pages, and equals the **number of CR in 37679** on all of them;
   with that rule the other 26 (bounds at another dpi than the boxes) read to the end too.
4. The tail: hyphenated words, font measures, pictures, tables, cells, 16 bytes a word. Its structure is settled (counts and repeated numbers
   agree, exact end); the meaning of the 28-byte font records and of the last two u32 of each word's 16 bytes is not, and is not needed.

## Evidence

- **Consumption** (`consume.py`): 3368 of 3370 (34720 2092 of 2092, 34718 62 of 62, code 4 38 of 38, 34719 1176 of 1178). Words, lines and characters equal
  37679's on all 3370. The 2 others: one vector file, version 01010003 with the printer's font table (size 12) and a 17-byte tail of zeros.
- **Bounds**: zones == lines on 3337 of 3337 pages with words; words == lines on all 2161 raster and 482 OCR vector pages; on the printer's 694 vector pages 283
  (411 differ: some words lie outside their line's box; a vector page gets no layer).
- **Geometry** (`geometry.py`), raster: 739,329 words, 2 outside the page (1 page), 6 empty boxes. Line box = the union of its words on 140,659 of 140,775 lines; a word
  starts after the one before it on the line ends, 17 exceptions of 383,778 (rotation 0); text runs left to right in box space **whatever the rotation field says**.
- **Matrix**: 74 pages, 10,603 words: outside the page 1,879 without it, 0 with it.
- **Ink** (`ink.py`; dark = under 128; control = the boxes turned half round on the same page): below.
- **Vector**: 292,336 words on 1,044 pages with EXTTEXTOUTW: 50,679 have a record's reference point on their left edge (3 px), 2,284 with boxes 37 px off. Of 85,260 records,
  74,336 (87%) start at a word box, 35,177 (41%) when moved 37, 137 px. Extents of the mapping are ignored, so this is a floor. Same units: page pixels.

### Ink, 34718 and code 4 (95 pages)

Dark fraction in words 0.23 to 0.42, in the gaps between words 0.004 to 0.023; in turned words 0.04 to 0.19. Words darker than twice the gaps on 95 of 95 pages. The first
inked column from outside the left edge is exactly x0 on 95 to 99% of words, the last is **x1 itself** on 94 to 99%, likewise top and bottom (6 sparse code 4 pages: 67
to 70%, with 24 words without ink). So a box is the ink's bounding box, all edges inclusive.

### Ink, 34720 (2092 pages, 2061 with words; all decoded)

| Pages | Words | Dark in words | In gaps | In turned words |
|---|---|---|---|---|
| rotation 0 | 439,419 | 0.241 | 0.029 | 0.092 |
| rotation 180 | 224,681 | 0.229 | 0.013 | 0.076 |
| rotation 270 | 10,816 | 0.265 | 0.012 | 0.072 |
| rotation 90 (dark backgrounds) | 11,474 | 0.336 | 0.303 | 0.234 |
| matrix, rotation 0 | 9,179 | 0.246 (without the matrix 0.074) | 0.028 | 0.080 |
| matrix, rotation 180 | 415 | 0.076 (0.012) | 0.010 | 0.017 |
| matrix, rotation 270 | 1,009 | 0.058 (0.021) | 0.006 | 0.011 |

A fixed threshold misses light text and dark grounds (the 270 matrix page with 757 words goes from 0.001 to 0.307 at its own threshold), so the 215 pages that
failed either test below were run again with `OTSU=1`. Test A: words more than twice as dark as the gaps. Test B: over half of all edges have their first ink
within 2 pixels. Either run counts (`inkpass.py`): **A and B 1897, A only 41, B only 77, neither 46, of 2061**. On rotation 0, 85% of left edges and 86% of right edges
have their first ink within 1 pixel (the render's threshold on a lossy, soft page; the bilevel pages above are exact).

**The 46 are not explained**, 29 of them have over 40 words, the largest are list indexes 364 (pages 2, 3), 154 (22, 26), 139 (18), 258 (18). Their stream ends exactly and their
bounds agree like the others'. Guess, not checked: text on pictures or white on colour, which a single threshold cannot show.

## Open

- The two fields named in 4 above; the confidence bytes (0 to 100 on the printer's pages; on OCR pages up to 255, not monotone with the mean); the mean confidence's name is a reading of dword 26.
- The hyphenated word's character numbers: they count 37679 without CR and LF, exact or one over on 3944 of 5291; the rest differ by a
  few characters. The second box's width fits its share of the characters (within a quarter) on 3690 of 4589. The layer puts the whole word in the first box.
- The text's `10`, `11`, `12` characters: 62, dropped.
- 46 of 2061 code 34720 pages pass no ink test (above).
- BLCT pages (3) and two 34718 pages were not scored for ink (this wrapper stopped on them; the census decoder takes all 65 pages of 34718 with exit 0).
