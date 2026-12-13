# Proposed text for the specs (from `README.md`; 3370 pages of 448 files)

## For MDI-FORMAT §4, in place of the 37679 and 37681 bullets

**37679: the page's text.** u16 `1`; u32 length; that many bytes of **UTF-8** (valid on 3370 of 3370; not ASCII on 3043), ending in one NUL that the length
counts, none inside (31 pages have length 0: no words). 0 to 2 further NULs after it pad the value (76 pages). The text's separators carry the layout:

| Character | Meaning | Count equals |
|---|---|---|
| runs of space, LF, CR | between words; everything else is inside a word | words (dword 21 of 37681) on 3370 of 3370 |
| LF (`0a`) | after each line, with a space before it (` \n`) | lines (dword 24), 3370 of 3370 |
| CR (`0d`) | after the LF of a zone's last line (the page ends `20 0a 0d`) | **zones: the count is nowhere in 37681** |
| FF (`0c`) | on the last word of a paragraph, part of it (counted as a character) | dword 25 on 2608 of 3368, one less on the others |
| `10`, `11`, `12` | inside a few words (62 in all) | not text |

A control character under U+0020 is never shown: it is dropped when the words are taken. 37679 and 37681 are always on the same page.

**37681: positions.** Five u32: 2, inflated length, 1, 0xFFFFFFFF, 0; then one zlib stream (complete, nothing after it). Inflated, little-endian:

| Offset | Field |
|---|---|
| 0 | u32 version: `0x01010003` (OCR; 2674 pages) or `0x01000002` (printer driver; 696: 694 vector, 2 raster) |
| 4 | u32 64; u32 language (1033, 1031); u32 63 |
| 16 | 4 u32: left, top, right, bottom of all words (no words: 0x7FFFFFFF twice, 0x80000000 twice), **at the dpi of offset 36** |
| 32 | u32 rotation 0, 90, 180, 270: how OCR turned the page. **Not to be applied** |
| 36 | u32 dpi x, dpi y (equal to the TIFF's on 3344; on 26 the bounds, and only they, are scaled) |
| 44 | 6 f32, a matrix `m11 m12 m21 m22 dx dy`: identity, or a turn by a multiple of 90 degrees (74 pages); see below |
| 68 | u32 40; u32 **characters C**; 0; 0; u32 **words W**; 0; 0; u32 **lines L**; u32 paragraphs; u32 mean confidence, 0 to 999 |
| 108 | u16 fonts n; n × (u16 size, u32 0) |
| | **K zone boxes**; K × u8 (low byte of the rotation); K × u32 1; K × u32 1 |
| | **L line boxes**; L × u32 0 |
| | **W word boxes**; W × u8 word confidence; C × u8 character confidence; C × u8 font index (< n) |
| | version 01000002 ends here. Else: u16 a, a × 8 u32 (hyphenated words: word, word, box of the second part, its first and last character); u32 n; n × 28 bytes of font measures, each but the first behind a u16 index (1, 2, …); u16 g, g × 4 u32 (pictures); u16 t, t × 8 u32 (tables: rows, columns, first and last cell, box); u16 c, c × 4 u32 (cells: row, column, spans); u16 W; W × (u32 font, i32 hyphenation or -1, u32, u32); 4 bytes 0, or on the 74 turned pages u32 turn, u8 0 |

K is the number of CR in 37679; no words: K = 0. A **box column** is n × (i16 gap, u16 width), then n × (i16 gap, u16 height): x0 = previous box's
x1 + gap (the first: gap from 0), x1 = x0 + width; y the same, on its own. Boxes are **pixels of the page as tags 256 and 257 give it, origin top left;
x1 and y1 are inclusive** (the last inked column and row). Word i of 37679 has word box i; the line is the number of LF before it.

The matrix maps the box to the stored page: x' = m11 x + m21 y + dx, y' = m12 x + m22 y + dy. It is identity on every page but 74 the user turned after
OCR; without it 18% of those pages' 10,603 words fall outside the page, with it none. Text in the stored image is upright for an identity matrix,
and turned by the matrix otherwise (a word is wide, not tall, in box space, on 99.96% of 293,875 words of 6 characters or more).

**Checks:** 3368 of 3370 pages end on the last byte (the other two are vector, one file, the printer's font table with the OCR version number, and a
17-byte zero tail). Zone, line and word bounds all equal offset 16's on 2615 of 2641 OCR pages (the 26 others scale); on pages of version 01000002 zones
and lines do (696 of 696). On decoded pixels (counts in `probes/text-positions/README.md`): on 95 of 95 code 4 and 34718 pages, and 2015 of 2061
code 34720 pages (46 not explained), words hold the ink and gaps the paper, or the box edges are where the ink starts; on 34718 the edge is
the exact ink pixel on 95 to 99% of words.

## For 0001 §3b, in place of "The text of picture pages"

**The text of picture pages is an invisible layer.** For each page of kind 34720, 34718 or 4 with both tags: 37679's words, 37681's boxes (MDI-FORMAT §4).
For each word, in order: its characters (those ≥ U+0020), drawn in text rendering mode 3 in one embedded font (a substitute with a width table; its
glyphs are never seen, its Unicode map is the point: PDF/A needs it), at font size = box height, baseline at the box bottom less a fifth of the height,
scaled across so that the advance width = x1 + 1 - x0, then through the matrix and the page's pixel-to-point scale. A space follows each word and a line break each line, so
that copied text reads as 37679. A word with an empty box gets its line's box; a word in two parts (hyphenated) is put whole in the first. Words that
share a line are separate text runs: the gaps are the true gaps. Vector pages get no layer: they have real text. `modi_text` is written as before.
Word and character confidences are not used: every word goes in *(Claude's call: a searcher wants a possible hit)*.

**Hostile bytes. Nothing in 37679 or 37681 refuses a page**: on the first failure the text layer is dropped, the page is kept and reported
(`text_layer`: `none`, `drawn` or `dropped: <reason>`). Failures: 37679 unreadable (head, length past the value, NUL inside, not UTF-8; then `modi_text` is
null too); 37681's five head fields; inflated length over 16 MiB (cap before inflating), zlib not complete or not the stated length; version not one of two;
constants 64, 63, 40 and the zero dwords; W, L, C not equal to the text's counts (**so allocation is bounded by 37679's 16 MiB**, and W ≤ C ≤ bytes);
any read past the end; the version-01010003 tail's repeated n, indices 1…n-1 or W wrong, or its end not 4 or 5 bytes (exact end); the zone boxes'
bounds not equal to the line boxes' bounds; a matrix that is not a multiple of 90 degrees (elements within 0.001 of 0, 1, -1), not finite, or with dx, dy beyond 100,000.
Arithmetic on gaps is in i64 and never wraps. A word box is clipped to the page; one wholly outside (2 words of 739,329 on raster pages) goes to its
line's box, and is counted (`words_moved`). More than 1 word in 10 outside: drop the layer (a wrong reading shows as that; a right one gave at most 1 page
with any). A page with no words has `none`. Fallback if a 37681 is bad but 37679 is good: no layer, words in the report only; a layer without places would put hits in
wrong places.

Not in the layer, kept in the format text: zones, confidences, fonts, pictures, tables, cells.
