# Proposed spec text (MDI-FORMAT 2, 3, 10, 13; 0001 3a)

**keyed** = pixel scores against the converter; **inferred** / **open** as in `vector-decode/SPEC-TEXT.md`, whose other lines stand.

## MDI-FORMAT 10: tile width and small pictures

Tile width = min(256, W rounded up to a multiple of **32**): 1768 of 1768 payloads (the old 64 rule fails 240), 2113 of 2113 raster pages (all W ≥ 1148, all 256: they do not tell 32 from 64, nor do W2's two images). W ≤ 32 not seen (least 33). m, the right-edge tile
(⌈w / 16⌉ rounded up to even), chroma m / 2 and the count limits are unchanged; a tile-wide picture has m = tile width / 16, so 4 to 16. 48 = 52 = 0x4cd36 on every payload whatever the tile; nothing in the header depends on the last tile. Last tile < 32 px wide on 15 raster pages, all of even W.
Pixels of all 1768 payloads decode (88,459,981 px; 326 of one tile across, 171 of two bands, 858 odd W, 841 odd H, 26 with H < 16; ASan + UBSan clean, 0 layout faults, largest raw 2^26.6). Paths a raster page never takes: one tile across; a plane of 2 bands (8 level-2 rows); 4 luma, 2 chroma macroblocks across.
The one-block pass is **not** reached (least macroblocks Y 4, C 2; least bands 2). **Keyed**: 185 p1 (211 x 195, tile 224, odd W and H) and p4 (130 x 149, tile 160), enlarged: 472,129 px, 0 differ by more than 1 under real-valued bilinear; flipped, mirrored or BGR 99.7%, 99.3% and 90% of the pixels of the first (94, 93, 64% of the second) differ.
More payloads are drawn on keyed pages (1046 of 24 bpp, 351 of the 352 of 32 bpp by cbBits; file 24 alone 241,443,815 px): at most 12 levels off outside 24 p34 (bilinear rounding). The STRETCHBLT form (77, 62 payloads, all 24 bpp, SRCCOPY, source 0,0) is **keyed** too: 14 payloads of files 12 and 52, 5,055,633 px, 9 off by more than 2, none by more than 16; flipped 2,094,097, mirrored 2,137,704, BGR 1,129,483 off by more than 16.
So: bottom-up, colours R = Y + Co − Cg as in 10, and narrow pictures take the same rule. Clipped samples: 17.6 M of 265 M (6.6%), 173,056 by more than 24 and at most 146: clip late, as 10 says.

## MDI-FORMAT 2: field 5

Rotation in degrees: **the EMF is drawn in its own (device) space and turned clockwise by field 5**; tags 256, 257 are the turned page. **Keyed**, file 24: 18 of 18 pages at 90 and 270, share of pixels off by > 16: 0.0000 turned that way, 0.33 to 0.87 turned the opposite way, 0.17 or more mirrored (the page's shape excludes 0 and 180); pages at 0: 0 off. 180 (1 page, p34): best of four (0.1222, next 0.2729), but 12% of its pixels do not match whichever of shift (± 2), flip of each strip, or resampling before or after the turn: the turn by 180 is clear, its detail **open**. (Marks use the turned page: no page has both.)
Also tried on p34 and failed: each strip moved by up to 3 px and resized by 1, nearest or half-pixel sampling in the turned space (best still 20 to 26% off by > 16 on a busy strip). No other file has a page at 180.

Field 4 = 1 (7 pages, 3 files) is **keyed** on 5 pages (245, 313): drawn like field 4 = 3. 245 p0 is a raw 24 bpp picture of 2,359,296 bytes (below); 313's 4 pages have 0 px off by more than 16.

## MDI-FORMAT 3: geometry (keyed unless said)

- **One device pixel is one TIFF pixel**, page = header device size = tags (field 5 = 0). Coordinates: device value to 1/16 px (nearest, ties up), then to the whole pixel (nearest, ties up). Without the 1/16 step 186 p10 has 1284 wrong, with it 0.
- Filled boxes, BITBLT PATCOPY, RECTANGLE without pen (one pixel less each way), closed straight fills (alternate and winding), clip rectangles and INTERSECTCLIPRECT (right and bottom out): on the 55 pages 0 wrong outside text, but for 3,956 px of the page fill, all on the edge of a curve (the 28.4 step's 1284 already gone).
- **POLYGON16 with the null pen and a solid brush** also paints its outline in the brush: the bottom row and right column are in. 346, 69, 126, 127, 362: 36,023 + 68,359 + 2,200 + 2,634 + 10,963 wrong pixels without, 0 with. 335: 99,337 wrong fall to 87,612, which is the note's fill (13). Both fill modes do (292 records counted, 143,048 px of outline right with it, 0 without). **A pattern brush does not** (239, 242: 177 polygons, 104,439 px, 0 wrong without, 22,726 of 231,714 (counted twice) with), nor does **POLYPOLYGON16** (87 records of 185, 186, 189: 13,240 px right without, 0 with; every one of their figures repeats its first point, no such POLYGON16 does, so which of the two decides is open). Cause unknown; PDF: stroke such a polygon with a 1 px line of the brush colour, or leave it (one device pixel).
- Pens, geometric, solid, widths 3, 4, 6, 9, 13 as POLYGON16 or POLYLINE16: 0 wrong (59 records); LINETO w0: 0; the 51 cosmetic w1 rectangles: 0. A 1-px line is not scaled.
- Curves (POLYBEZIER16, paths): 0.5 to 10% of an outline's pixels differ (checked for the page-fill and polygon pixels, all on an edge of the shape; the stroke and fill pixels were not checked one by one). **Inferred:** the converter flattens more coarsely than the true curve.
- **Enlarging** (stretch mode 1 and 3, 24 bpp, 8 and 4 bpp): the converter interpolates, x = i (c − 1) / n along each axis: the first output pixel is the first source pixel. 16.16 steps, 8-bit weights, across then down, each rounded: 187 p2 0 wrong of 4,423,608. A picture with one row or column is nearest. PDF draws it by the viewer: not exact, by construction. Exception: 245 p0 (stretch mode 1, 1024 x 768 to 6400 x 4800) has a smoother step, 1.9 source px wide and centred on the true edge (pixel centres): placed exactly (half-pixel bilinear 83,521 of 30,720,000 px off by > 16, 316,564 or more when moved by 1 px, flipped 15 M, BGR 2.9 M); the filter is **open** (m1 bilinear and a triangle tried) and no other keyed picture has it.
- **1 bpp pictures and masks are never interpolated: output pixel i takes source pixel floor((2 i + 1) c / (2 n))**, the one under its centre (what a PDF viewer does without `/Interpolate`). **Keyed**, enlarged and reduced: AND 1,059,187 px, 0 wrong; PSDPxax 484,507, 66 wrong; one reduced PSDPxax (127 p0, mode 2) 65,920, 0 wrong. floor(i c / n): 46,515, 20,417 and 1,526 wrong; interpolated: 282,266, 25,133 and 2,251. SRCPAINT masks of the SRCPAINT / SRCAND pairs the same (1 px off by > 16 of 302,096; interpolated 670, floor 161); the 8 bpp half of the pair is interpolated.
- `cbBmi` 40 and usage 0 on every record; 24 and 32 bpp payloads score alike. No record-123 original is known to be top-down (the DIB header is lost): **open**.
- Pattern brush: 0 = text colour, 1 = background (**keyed** for uniform cells, 289,252 px of 64 rectangles; pol=1 289,252 wrong). **The 32- and 48-one cells are keyed** (239, 242, origin 0,0): the 8 x 8 cell is a bottom-up DIB laid from the page's top left corner, 566,926 px in 214 rectangles, 68 wrong; moved 1 px across or down, 73,731 and 73,736; rows top-down 73,736; polarity reversed 566,789. A brush origin other than 0,0 is never used with a patterned (non-uniform) cell on any keyed page: **unkeyed**.
- Part sources (record 123, file 321): **ySrc counts from the bottom** (the lost DIB is then bottom-up, biHeight > 0): 14 pictures with cy < H: 0 of 615,347 px off by more than 2; from the top 39,114 (6,383 > 16). 27 of cy = H agree either way; the 2 with ySrc > 0 do not tell (1,710 + 6,880 px exact, both readings).
- **Dashed pens (EXTCREATEPEN style 7), keyed:** the array is in device pixels (logical x scale), not multiplied by the width, dash first, started afresh at each figure's first point, carried across its corners; caps on every dash. On straight lines w3 13,110 px 1 wrong, w6 144 0 wrong, w2 26,906 1,037 wrong; times the width 4,186, 108 and 9,614 wrong; phase 1 px 1,321, 18 and 5,240; drawn solid 8,775, 114 and 22,482.
  **A pen one device pixel wide counts its array in units of 3 px** ((1, 2) draws 3 on, 6 off): 6,431 px, 67 wrong; units of 2, 3,933; of 1, 3,791. PDF: `d` with the array, times 3 for such a pen. Wrong still: w4 round caps on curves (208 p9: 1,573 of 4,969; period right, drift of about 2 px in 460: coarser flattening), dots (1, 4) of w2 (3 px where a disc has 4; 202, 216), sloped w2.
- **ALPHABLEND, keyed:** all 4 records (349 p1, 419 p0): bottom-up, premultiplied (result = source + background x (255 - alpha) / 255), unscaled: 8,425 px, 0 wrong; straight alpha 2,062, opaque 2,818, top-down 6,562 wrong.
- **BITBLT SRCCOPY with a bitmap, keyed:** 419 p0, 32 bpp, scaled by the world transform, drawn as a bottom-up picture like any other: 260,311 px, 0 off by more than 2 (11,836 wrong when it was drawn as a box).
- **SRCINVERT, black polygon under ROP2 9, SRCINVERT, keyed:** 189 p1 = the picture inside the polygon, what lay below outside it: 175,986 px, 95 wrong, all touching the pen drawn over it next; without the first, the polygon or the second: 52,169, 118,570, 170,840 wrong.
- COLORREF high byte 0x04: low 24 bits used, **keyed** for 0x04000000 only (335 p0: 23 of 24 uses show, black, 9,316 px, 0 wrong); 0x04724c25 (332, 333) **unkeyed**.
- **Open:** field 5 = 180's detail; 245 p0's filter; pictures of 8 bpp and more that shrink (no key); STRETCHDIBITS whose source passes the DIB (5) or has ySrc > 0 (5), no key; record 123 with ySrc > 0 (2, keyed pages that do not tell); 217 p0 to p2 and 231 p0 335 px (no new key); pen style 6 (78 pens; not a dash in [MS-EMF]: inside frame) and dash entries of 0 (style 7, no key); the 66 px of PSDPxax left.

## MDI-FORMAT 13: vector pages

25 pages in 6 files. `EmusPerHostUnit` 914.4 on all, SegmentWidth/Height = tags 256, 257 x 1000 / dpi to a unit, EMF device = tags, field 5 = 0 on every one (no clash to test). **Keyed on 20** (126, 127, 249, 335, 421; 226 not converted): highlighter and note placement by 13's rule exact up to the page's own 1 bpp differences: 891,270 mark px, 326 wrong (421 only:
the page outside every mark differs 600 to 3,100 px a page as well, an isolated-pixel difference of the 1 bpp picture itself); shifting every mark by 2 px gives 10,706. Opacity 0 notes draw nothing (127). 126: 11 notes, 49,791 px, 0 wrong; 335: 1 note, 87,612 px, 0 wrong.
Pen strokes and note text not scored (13.5 and 13.6).

## 0001 3a

`ySrc` from the bottom; null-pen POLYGON16 in a solid brush fattened by one pixel (optional); field 5 → page `/Rotate` or a CTM turn, clockwise; dash array as `d`, times 3 for a pen of one device pixel;
1 bpp image masks without `/Interpolate`; pattern cell from the page's top left corner, bottom-up; everything else in the table stands (ALPHABLEND, SRCINVERT, BITBLT SRCCOPY and STRETCHBLT record 123 as there: now keyed).

## Changes since 11d6170

**[draws]** = changes what a decoder draws against the 11d6170 text; **[status]** = only the evidence changes. Scores are in the sections above.

- MDI-FORMAT 10 **[status]**: the STRETCHBLT form of record 123 is keyed (14 payloads, 12 and 52); same rule as the STRETCHDIBITS form. Replaces "No keyed page has the STRETCHBLT form".
- MDI-FORMAT 2 **[status]**: field 4 = 1 is keyed (245, 313), drawn like 3. Field 5 = 180: two more hypotheses failed on 24 p34; its detail stays open.
- MDI-FORMAT 3, null pen **[draws]**: the one-pixel outline belongs to POLYGON16 with a **solid** brush; not to a pattern brush (177 polygons), and not to POLYPOLYGON16 (87 records; 11d6170 had 10).
- MDI-FORMAT 3, 1 bpp **[draws]**: 1 bpp pictures and masks (AND, PSDPxax, SRCPAINT masks) are never interpolated: source pixel floor((2 i + 1) c / (2 n)), enlarging and reducing. Removes PSDPxax, AND 1 bpp and the SRCPAINT pairs from the open line.
- MDI-FORMAT 3, dashes **[draws]**: style 7's array is in device pixels, not times the width, restarted at each figure, carried across corners; **times 3 for a pen one device pixel wide**. Was open.
- MDI-FORMAT 3, pattern brush **[status]**: 32- and 48-one cells keyed at origin 0,0: bottom-up cell from the page's top left corner. Other origins unkeyed (none used with such a cell on a keyed page).
- MDI-FORMAT 3 **[status]**: ALPHABLEND (4 of 4 records, premultiplied, bottom-up), SRCINVERT + ROP2 9 + SRCINVERT, BITBLT SRCCOPY (32 bpp, scaled, bottom-up) and COLORREF high byte 0x04 (the value 0x04000000 only) are keyed as `vector-decode/SPEC-TEXT.md` proposed. Removes the first three from the open line.
- MDI-FORMAT 3, enlarging **[status]**: one picture (245 p0, 6.25 x) is smoothed by another, wider filter centred on pixel centres; its place is keyed, the filter is open. Nothing to draw differently: the viewer scales.
- MDI-FORMAT 13: no change; the marks were rescored with the new player: 891,270 px, 326 wrong, as before.
- 0001 3a **[draws]**: dash array as `d`, times 3 for a one-pixel pen; no `/Interpolate` on 1 bpp masks; null-pen outline only for POLYGON16 with a solid brush.
