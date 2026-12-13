# Proposed spec text (for MDI-FORMAT 2 to 4 and 10, and 0001 3a)

Status words: **measured** = from the 1297 pages; **[MS-EMF]** = S64; **inferred** = fits every case, no key checked it; **open**.

## MDI-FORMAT 2: the strip header (measured, 1297 pages)

| u32 | Value |
|---|---|
| 1, 2, 6, 7 | 2, 123, 0xFFFFFFFF, 0 |
| 3 | inflated length |
| 4 | 3 (1290 pages) or 1 (7 pages, 3 files). **Inferred:** bit 2 = pictures may be compressed (record 123). With 3, no raw 24-bit picture exceeds 14,560 bytes and no compressed one is under 15,180; with 1 there is no record 123 and raw ones reach 2,359,296. A reader needs no branch on it |
| 5 | rotation in degrees: 0 (1278), 90 (8), 270 (10), 180 (1); the 19 are in one file. On 90 and 270 the EMF device size is tags 256, 257 **swapped** (18 of 18), on 0 and 180 equal (1279 of 1279). **Open: the direction** (clockwise or not) |

The EMF header: 132 bytes, frame origin 0,0, device = tag size (swapped as above), micrometers present. Do not refuse fields 4 and 5 at these values.

## MDI-FORMAT 3: records

63 types plus 123; strict parse **0 faults in 1297 pages**. All SAVEDC balanced; RESTOREDC always -1, never in a path; no nested path; every
FILLPATH, STROKEPATH, SELECTCLIPPATH follows a closed path. Records are not 4-aligned after a record 123 (its size is not padded).
State seen: map mode 1 or 8 (8: 18 pages, positive extents); world transform identity or scale + translate (modes 1, 4; 3 pages), never rotated;
layout 0; ICM mode 1 (off); SETCOLORSPACE stock 0x80000014; ROP2 13 but for one 9; clip = rectangle(s), path (AND, COPY), 6 EXCLUDECLIPRECT, SETMETARGN on 5 pages.
No drawing effect: COMMENT (6, GDIC begin/end group), EXTESCAPE (8: 150, 151, 152), FORCEUFIMAPPING, SETLINKEDUFIS, SETICMMODE, SETCOLORSPACE, SELECTPALETTE.
COLORREF high byte 0x02 is common, 0x04 on 3 brushes of one file: low 24 bits used (**inferred** for 0x04, not a value [MS-WMF] defines).
EXTCREATEPEN is 56 + 4 n bytes. SETMITERLIMIT is an integer here (1, 4, 8, 10).

**Record 123** (measured, 1768 in 166 pages, 51 files):

| Offset | Value |
|---|---|
| 0, 4 | 123; size = 32 + a + payload length |
| 8 | embedded type: 81 (1706) or 77 (62) |
| 12, 16 | 2, 32 |
| 20 | a = fixed part of the embedded record: 80 (81), 108 (77) |
| 24, 28 | payload offset 32 + a; payload length |
| 32 | the EMR_STRETCHDIBITS or EMR_STRETCHBLT, fixed part only; its size and bitmap offsets are those of the original. rop SRCCOPY, usage 0, XformSrc identity |
| 32 + a | a 34720 strip, section 10. The 40-byte DIB header and the bits are not there |

cbBits is the *original* DIB's: stride of 24 bpp (1354 + 62) or 32 bpp (352) times the strip's height, 1768 of 1768. That explains the 409 (352 of 32 bpp + 57 part sources).
The 57 (one file, 4 pages) draw a part of the picture; width and height are the strip's. **Open:** for those with ySrc not 0, from which edge it counts
(the lost DIB's sign). The strip is bottom-up as in 10. All quantiser 0x4cd36, resolution 0,0, 3 components, W 33 to 1662, H 5 to 739.

## MDI-FORMAT 10: correction

Tile width = min(256, W rounded up to the next multiple of **32**): 64 (8), 96 (41), 128 (22), 160 (157), 192 (30), 224 (42), 256 (1468). Entropy decode of
101,766 substreams (64,663 nonempty) ends exactly, all seam bits 0, no 1-run reaching the end, no negative zero, chroma counts at most 128 M.
Pixels of narrow pictures are not keyed.

## MDI-FORMAT 4: correction

37679 is not plain ASCII on 165 pages of 24 files: 3.0 printable bytes per private-use code and no letter. **Inferred:** UTF-8 (U+F0xx is three bytes).

## 0001 3a: mapping to PDF

| Record | PDF |
|---|---|
| FILLPATH, STROKEPATH, SELECTCLIPPATH, POLY*16, POLYDRAW16, LINETO, ELLIPSE | path; fill mode 1 = even-odd, 2 = non-zero. Outside a bracket each draws at once |
| RECTANGLE | box is inclusive ([MS-EMF]); with no pen one pixel less in each direction |
| EXTSELECTCLIPRGN and the other clips | PDF cannot widen a clip: keep the clip list, re-emit inside q/Q. An empty region draws nothing (4 draws, 2 pages). EXCLUDECLIPRECT: even-odd with the page rectangle |
| BITBLT PATCOPY (12,333, all solid brushes) | filled rectangle |
| SRCCOPY images, record 123 | image. 8 bpp short tables: no index passes the table (1820 pictures). 32 bpp: high byte ignored |
| SRCAND 1 bpp (7591), PSDPxax 1 bpp (5160, solid brush) | image mask: black in the text of the DIB paints black or the brush colour, white keeps: exact |
| SRCPAINT 1 bpp then SRCAND 8 bpp (336 pairs, 63 pages) | image with that mask: exact, the picture is white wherever the mask keeps (336 of 336) |
| ALPHABLEND (4 records, 2 pages; constant 255, premultiplied, valid) | soft mask with /Matte black |
| SRCINVERT, black POLYGON16 with ROP2 9, SRCINVERT (1 page) | the picture clipped to the polygon: exact |
| CREATEMONOBRUSH (113; 8 x 8) | tiling pattern on the device grid at the brush origin. 0 bits = text colour, 1 = background (**inferred**; always black on white). Ones per cell 0 (black), 32, 48, 64 (white) |
| SMALLTEXTOUT with 0 characters, ETO_OPAQUE (114) | rectangle in the background colour |
| EXTTEXTOUTW, SMALLTEXTOUT | text; ETO_CLIPPED = clip; align 0, 0x18, 0x19 (current position used) |

### What is not exact

| What | Uses / pages | Rendition |
|---|---|---|
| **Private-use text, charset 1: codes F020 to F0FF of a font that is not in the file** (no sfnt, CFF or Type 1 in any of the 137 files or EMFs) | 53,472 / 716 | shapes cannot come from the file. Text recoverable only where 37679 holds letters: 464 pages of 3 files; not on 165 of 24 files. **Open: what Microsoft's converter draws, and whether a glyph-for-code alignment with 37679 holds** |
| Symbol charset (2) private-use text | 336 / 61 | needs the named symbol font |
| Glyph indices | 38 / 3 | need the identical font |
| SMALLTEXTOUT, more than one character: no advances | 13,721 / 141 | the font's own widths; exact only with that font |
| Align 0 (top): baseline from the font's ascent | 27,607 + 8,233 | exact only with that font |
| Pictures that shrink (3 stretch modes) | 445 / about 11 (record 123 not counted) | store the pixels, the viewer scales |
| Source rectangle past the DIB, cy equal to its height | 5 / 5 | draw the whole DIB (**inferred**) |
| Pens of width 0 and 1, cosmetic | 697 + 2683 and 4525 and others | 1 device pixel = 72 / dpi points |
