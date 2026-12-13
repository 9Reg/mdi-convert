# MDI: what is measured

Decided by: measurement (Claude, from 2026-11-22). Written for a Rust developer who has not seen the
probes: the decoders are in §2 (vector), §10 (34720), §12 (34718), §13 (marks) and §14 (code 4); the compound files inside two of the tags are §15.
How the tool uses them is spec [0001](0001-mdi-to-pdf.md).

File names and page text are not recorded here (9Reg's rule: shapes and numbers only). Three sets are
cited. **The 54 vector pages**: three files of 9Reg's, measured first (§1–4, 7). **The samples**:
`test-media/`, 25 files of 9Reg's and 33 public ones, 266 pages (§9). **The share**: every MDI of
9Reg's, counted or decoded in place, nothing kept but numbers (§8). A fact not yet seen beyond the three
first files is marked *(3 files)*.

## 1. Container: TIFF with another magic

- Header `45 50 2A 00` ("EP*\0") + u32 little-endian offset of IFD0. Then little-endian TIFF throughout.
- One IFD per page, chained by next-IFD offsets that increase (58 of 58 sample files; 3065 of 3065 links of the share). Each page is laid
  out strip, then its tag values, then its IFD: a strip always lies **before** the IFD that names it
  (58 of 58; 3513 of 3513 pages of the share). No page count is stored: the chain gives it.
- Values are word-aligned (one pad byte after an odd-length value).
- **One strip per page**, on every sample page and every raster page of the share.
- A page's kind is its tag 259 (§2). One file may mix kinds (§8).

- **No two things overlap:** on 61 of 61 sample files (280 pages) no header, IFD, strip or tag value shares a byte with another, and no strip is named twice; on the share 0 of 448 files
  (40,135 ranges). A decoder checks strips, IFDs and the header against each other: strip with strip, IFD with IFD, and each with the other and the header (§5).
- **Reading a tag.** An IFD is u16 n, n entries of 12 bytes (u16 tag, u16 type, u32 count, 4 value bytes), u32 next IFD: 6 + 12 n bytes, all inside the file, n ≤ 1000. With size = count × the type's bytes
  (types 1, 2, 6, 7: 1; 3, 8: 2; 4, 9, 11: 4; 5, 10, 12: 8; 64-bit product), the value is in the entry's own 4 bytes when size ≤ 4, else at the u32 offset there; offset + size ≤ file length before any read.
  Seen on all 280 pages: type 3 (u16) for 256, 257, 258, 259, 262, 277, 284, 296; type 4 (u32) for 254, 273, 278, 279, 330; type 5 (two u32) for 282, 283; type 2 for 272, 305, 306, 315; type 7 for 37677 to 37681 and
  37686. Count 1, but 258 with 277 = 3 has count 3 (its value is outside the entry), and types 2 and 7 have any count. A decoder takes type 3 or 4 for an integer tag *(Claude's call)*, the seen type for the rest, and exactly
  these counts; another type or count of a tag it reads, or the tag twice, is a fault (0 of 280; 0 of the share's 3513 pages). Entries are in tag order (280 of 280; 3513 of 3513); order is not checked. Tags it does not read are not looked at.
- **Missing tags.** 256, 257, 258, 259, 262, 273, 277 and 279 must be there; no TIFF default is taken (0 of 280 sample pages and 0 of the share's 3513 miss one). 282, 283, 296: the page size cannot be had (§5).
- **Which faults refuse.** A wrong type, count, second entry or value outside the file: for 256, 257, 258, 259, 262, 273, 277, 278, 279, 282, 283 and 296 the file is refused; for 306 (the date), 37679, 37681 and 37686 the tag is unreadable and the page is kept; for 37680 it matters to a file with a `BLCT` page (`blct-dict`) and to the document's fonts (§4: the letters of those faces are then drawn in a substitute, and reported: 0001 §3a).

Tags, all samples (162 pages of 34720, 37 of 34718, 11 of code 4, 56 of 34719):

| Tag | Value |
|---|---|
| 254 | 0 |
| 256, 257 | width, height in pixels. Equal to the strip's own on every 34720 and 34718 page (199 of 199 sample pages, 2178 of 2178 on the share): a decoder checks it |
| 258, 277 | 8, 8, 8 and 3 (34719, 34720 colour); 8 and 1 (34720 grey); 1 and 1 (34718, 4) |
| 259 | 34719, 34720, 34718 or 4 |
| 262 | 2 (34719, 34720 colour); 1 (34720 grey, 34718); 0 (4) |
| 273, 279 | the strip's offset and length, one value each |
| 278 | the height (280 of 280; 3513 of 3513 on the share, absent on none). One strip, so it is only checked to be no less than the height; absent is taken as the height |
| 282, 283 | resolution across and down, a rational n/1, the same in both: 100, 300 or 400 in the samples; on the share's 2216 raster pages 300 on 1661 (1568 of 34720, 55 of 34718, 38 of code 4), 400 on 544 (534, 10), 200 on 9 and 96 on 2 (34720) |
| 284 | 1, or absent |
| 296 | 2 (inch; 2216 of 2216 on the share) |
| 272, 305, 306, 315 | ASCII, on some pages; 306 is the page's date (213 of 266 pages have it) |
| 330 | a SubIFD, the thumbnail (JPEG), on every raster page (210 of 210) and no vector page; not read |
| 37679, 37681 | page text and text positions (§4): on 231 of 9Reg's 233 pages, on none of the 33 public ones. The other two pages (one file) carry 37677 and 37678, which look like the same from another writer; not read |
| 37680 | the first page only, and the file's last bytes (61 of 61 files): an OLE2 file (§4; `DICT`, §12; fonts, §4) |
| 37686 | marks (§13), only on pages that have any: 30 sample pages, 72 of the share's 3513 pages |

Never seen, in the samples or on the share's 2217 raster-file pages: 266 (FillOrder), 274 (Orientation), 292, 293 (T4/T6 options), 317 (Predictor), tiles.

**Page size = pixels / (tags 282, 283), in inches.** The strip of a 34720 page holds a resolution of its
own (§10, offset 68) that is not the page's: it is 0, 315, 394 or 3780 on pages whose tags say 300, 400
or 100 dpi. It is never used. It is 0 on 256 of the share's 2113 pages, where the tags give
400 dpi on 218 and 300 on 38; in the samples 400 dpi (13 pages of 9Reg's) or 100 (7 public ones).


## 2. The page kinds; 34719 is vector

| Tag 259 | Microsoft's name [1] | What it is | Decoder |
|---|---|---|---|
| 34719 | `miCOMP_MODI_VECTOR` | a vector drawing (EMF) | this section, §3 |
| 34720 | `PTC` | colour or grey picture, lossy, a lapped 4 × 4 transform | §10 |
| 34718 | `BLC` | bilevel picture, lossless; two forms, `BLCR` and `BLCT` | §12 |
| 4 | CCITT G4 | bilevel picture, lossless | §14 |

Any page of any kind may also carry marks (§13). No other code was seen in 3513 pages. Microsoft's list
[1] also allows the standard TIFF codes 1, 2, 3, 5, 6, 7 and 32773 in an MDI; none was seen, so a decoder
refuses them.

Marks in the next three sections: **keyed** = agrees with the converter's TIFFs (§11), the vector pages of 24 files (55 pages of 4 files, 252 of 20; `probes/vector-keys/`); **measured** = counted over the share;
**inferred** = fits every case, no key; **open**. Counts are of the share's 1297 vector pages (137 files) unless another is named. Record layouts not given here are `[MS-EMF]`'s (S64, published), as §14's tables are T.6's.

**34719.** Each page's single strip is seven u32 (LE) and, from byte 28, one **zlib** stream (`78 01`, RFC 1950; complete on 1297 of 1297, nothing after it; 1353 of 1353 on this machine's set, 2026-11-30):

| u32 | Value (measured) |
|---|---|
| 1, 2, 6, 7 | 2, 123, 0xFFFFFFFF, 0 on every page |
| 3 | the inflated length, equal on every page |
| 4 | 3 (1290 pages) or 1 (7 pages, 3 files). **Inferred:** bit 2 (value 2) = pictures may be stored as record 123 (§3): no record 123 on the 7, and their raw pictures reach 2,359,296 bytes; with 3 no raw 24-bit picture is over 14,560 bytes. A reader does not branch on it. **Keyed**, without a failing control, on 5 of the 7 pages (245, 313): drawn like 3; 245 p0 is a raw 24 bpp picture of 2,359,296 bytes, 313's 4 pages have 0 px off by more than 16 |
| 5 | the page's turn in degrees, **clockwise**: 0 (1278 pages), 90 (8), 270 (10), 180 (1); the 19 are of one file. **Keyed** on 18 of 18 pages of 90 and 270 (share of pixels off 0.0000 turned this way, 0.33 to 0.87 the other way). 180: the turn is keyed (best of four, 0.1222 of the pixels off against 0.2729), 12% of that page's pixels do not match whichever of shift (up to 2 px), flip of each strip, or resampling before or after the turn; each strip moved by up to 3 px and resized by 1, nearest or half-pixel sampling in the turned space, also fail (best 20 to 26% off by more than 16 on a busy strip): the turn is clear, its detail **open** |

- **The turn:** the EMF is drawn in its own device space and then turned clockwise by field 5. On 90 and 270 the EMF header's device size is tags 256 and 257 **swapped** (18 of 18); on 0 and 180 it is equal (1279 of 1279). Tags 256 and 257 are the turned page.
- A decoder takes field 4 = 1 or 3 and field 5 = 0, 90, 180 or 270 and refuses other values (§5). Every page of the share passes.
- Inflated, the stream is a **complete EMF** (Enhanced Metafile, `[MS-EMF]`): record 1 (`EMR_HEADER`) at offset 0, signature `" EMF"` at offset 40, ending with `EMR_EOF` (nPalEntries 0, size 20).
  Nothing before or after it. Largest: 2,360,396 bytes a page, 45,987,816 a file.
- The EMF header is 132 bytes, version 0x10000, frame origin 0,0, device pixels (offset 72) = the page as above, micrometers present, no pixel format, no palette, `nBytes` = the inflated length (1297 of 1297; 1353 of 1353 on this machine's set, 2026-11-30).
  Frame sizes are A4, A5, B5, A6 and Letter. 1296 pages are 300 dpi, 1 is 600. `nRecords` is 2 more than the walk on 230 of 1353 pages (this machine's set, 2026-11-30; §5: never trusted).
- **No page has an EMF+ comment**, so `[MS-EMFPLUS]` is not needed. The six COMMENT records (3 pages) are GDIC begin and end group.
- ExifTool and the Archive Team wiki call 34719 "Progressive Transform Codec" [2][3]: **wrong**. That is 34720.

## 3. EMF records

**63 types and record 123; 2,290,913 records (measured, 0 faults against `[MS-EMF]` in 1297 pages).** Names are `EMR_` + the name (S64). Record / pages / files:

| Type | Name | Records / pages / files | Type | Name | Records / pages / files |
|---|---|---|---|---|---|
| 1 | HEADER | 1,297 / 1,297 / 137 | 59 | BEGINPATH | 56,302 / 804 / 33 |
| 9 | SETWINDOWEXTEX | 42 / 18 / 5 | 60 | ENDPATH | 56,302 / 804 / 33 |
| 10 | SETWINDOWORGEX | 917 / 120 / 10 | 61 | CLOSEFIGURE | 39,636 / 743 / 30 |
| 11 | SETVIEWPORTEXTEX | 37 / 18 / 5 | 62 | FILLPATH | 28,548 / 679 / 29 |
| 12 | SETVIEWPORTORGEX | 978 / 346 / 81 | 64 | STROKEPATH | 13,026 / 712 / 28 |
| 13 | SETBRUSHORGEX | 2,288 / 1,297 / 137 | 67 | SELECTCLIPPATH | 14,728 / 803 / 32 |
| 14 | EOF | 1,297 / 1,297 / 137 | 70 | COMMENT | 6 / 3 / 3 |
| 17 | SETMAPMODE | 37 / 18 / 5 | 75 | EXTSELECTCLIPRGN | 21,579 / 569 / 117 |
| 18 | SETBKMODE | 173,351 / 1,182 / 135 | 76 | BITBLT | 12,334 / 161 / 26 |
| 19 | SETPOLYFILLMODE | 91,254 / 948 / 56 | 77 | STRETCHBLT | 843 / 92 / 61 |
| 20 | SETROP2 | 16,312 / 411 / 91 | 81 | STRETCHDIBITS | 41,459 / 866 / 108 |
| 21 | SETSTRETCHBLTMODE | 44,402 / 917 / 117 | 82 | EXTCREATEFONTINDIRECTW | 55,662 / 1,180 / 134 |
| 22 | SETTEXTALIGN | 73,799 / 1,165 / 131 | 84 | EXTTEXTOUTW | 85,808 / 1,045 / 106 |
| 24 | SETTEXTCOLOR | 117,754 / 1,182 / 135 | 85 | POLYBEZIER16 | 45 / 4 / 4 |
| 25 | SETBKCOLOR | 493 / 109 / 33 | 86 | POLYGON16 | 38,997 / 557 / 107 |
| 27 | MOVETOEX | 102,770 / 1,297 / 137 | 87 | POLYLINE16 | 118 / 13 / 6 |
| 28 | SETMETARGN | 9 / 5 / 5 | 88 | POLYBEZIERTO16 | 197,391 / 639 / 26 |
| 29 | EXCLUDECLIPRECT | 6 / 1 / 1 | 89 | POLYLINETO16 | 7 / 2 / 2 |
| 30 | INTERSECTCLIPRECT | 1,694 / 684 / 26 | 91 | POLYPOLYGON16 | 88 / 5 / 3 |
| 33 | SAVEDC | 85,382 / 1,160 / 108 | 92 | POLYDRAW16 | 19,249 / 462 / 2 |
| 34 | RESTOREDC | 85,382 / 1,160 / 108 | 93 | CREATEMONOBRUSH | 113 / 80 / 12 |
| 35 | SETWORLDTRANSFORM | 7 / 3 / 3 | 95 | EXTCREATEPEN | 13,256 / 727 / 33 |
| 36 | MODIFYWORLDTRANSFORM | 506 / 106 / 9 | 98 | SETICMMODE | 1,796 / 1,297 / 137 |
| 37 | SELECTOBJECT | 510,603 / 1,297 / 137 | 100 | SETCOLORSPACE | 1,297 / 1,297 / 137 |
| 38 | CREATEPEN | 1,323 / 120 / 45 | 106 | EXTESCAPE | 8 / 5 / 4 |
| 39 | CREATEBRUSHINDIRECT | 36,074 / 1,016 / 122 | 108 | SMALLTEXTOUT | 17,504 / 156 / 42 |
| 40 | DELETEOBJECT | 97,122 / 1,149 / 123 | 109 | FORCEUFIMAPPING | 42 / 4 / 1 |
| 42 | ELLIPSE | 30 / 4 / 1 | 114 | ALPHABLEND | 4 / 2 / 2 |
| 43 | RECTANGLE | 3,106 / 137 / 26 | 115 | SETLAYOUT | 6 / 3 / 3 |
| 48 | SELECTPALETTE | 8 / 5 / 5 | 119 | SETLINKEDUFIS | 867 / 626 / 98 |
| 54 | LINETO | 118,496 / 825 / 71 | 123 | *compressed picture* | 1,768 / 166 / 51 |
| 58 | SETMITERLIMIT | 5,348 / 717 / 34 | | | |

In this set (it is the supported set, 0001 §3a): a record of another type, a value outside the ones below or a size that its own fields contradict is *unsupported*, skipped and reported; never a refusal unless the record size is under 8 or leaves the stream.
The walk goes by record size and **needs no alignment**: a record 123's size is not padded, so the records after one lie on odd offsets.

### 3.1 State

- **Coordinates.** Map mode 1 (default), or 8 (18 pages, positive extents). World transform: identity, or scale with translation (3 pages, modes 1 and 4), never turned. Layout 0. RESTOREDC is always -1; SAVEDC and RESTOREDC balance, at most 8 deep; at most 22 objects live.
- **The state a page starts in.** `[MS-EMF]` (S64) lists the state elements and gives no first values. A named object handle that is free when selected is ignored (0 on the share). "Used" = drawn with before any record of the page set it (`probes/vector-census/state.py`):

| State | Starts as | Used (records / pages / files) | Status |
|---|---|---|---|
| Fill mode | 1, alternate | POLYGON16 29,895 / 228 / 73; FILLPATH, SELECTCLIPPATH, POLYPOLYGON16 0 | *(Claude's call)* |
| Text align | 0: left, top, current position not used | SMALLTEXTOUT 8,096 / 16 / 3 | S71 |
| Background mode | 2, opaque | SMALLTEXTOUT 3 / 1 / 1 | *(Claude's call)* |
| Background colour | white | the same 3 | *(Claude's call)* |
| Text colour | black | 0 | *(Claude's call)* |
| ROP2 | 13, copy | 174,106 / 990 / 53 | *(Claude's call)* |
| Stretch mode | 1 | 143 pictures / 63 / 5 | *(Claude's call)* |
| Miter limit | 10 | STROKEPATH 5,622 / 572 / 23 | S72 |
| Pen, brush, font | stock 7, 0, 13 | 0 | *(Claude's call)* |
| Current point | 0, 0 | 0 | *(Claude's call)* |
| Map mode; world transform; layout | 1; identity; 0 | most pages | *(Claude's call)* |
| Window and viewport | origins 0, 0; extents 1 : 1 | in map mode 8: 0 (all four are set first) | *(Claude's call)* |
| Brush origin | 0, 0 | 0 (every page sets it) | S73 |
| Clip | none | most pages | *(Claude's call)* |

- **Stock objects** (selected by 0x80000000 + number; seen 0, 4, 5, 6, 7, 8, and 13, 14 with no text drawn in them): brushes 0 white, 1 C0C0C0, 2 808080, 3 404040, 4 black, 5 none; pens 6 white, 7 black, both one device pixel, 8 none; fonts 10 to 14, 16, 17. 1, 2, 3 and the fonts have no key and no use *(Claude's call: text in a stock font is drawn as Arial, 12 pt, `unkeyed` `font-size`)*; another number is ignored.
- **DELETEOBJECT of a selected object.** `[MS-EMF]` (S64) §3.1.1.1 item 6: when the object deleted is selected, the default stock object is selected in its place. RENEW then draws with the stock pen and brush a page starts with (stock 7, black, and 0, white); a state saved before keeps its objects (next bullet), and a new object made later at that handle is not the selected one. No page does: of 103,685 DELETEOBJECT records on 1353 pages, none deletes the selected pen or brush, so 0 records on 0 pages draw with the stock one put in its place (this machine's set, 2026-11-30, `tests/media_draw.rs`); the rule is `[MS-EMF]`'s, not measured.
- **RESTOREDC and the selected objects.** `[MS-EMF]` (S64) §2.3.11.6 pops the saved playback state, and §3.1.1.2 lists its groups (regions, colours, text, drawing) without the selected objects, which §3.1.1.1 keeps in the object table's "active" mark: it does not say whether RESTOREDC brings back the pen and brush selected at the SAVEDC. RENEW takes them back **as they were saved, the objects themselves, not whatever is at their handles now**: a handle deleted and made again between SAVEDC and RESTOREDC gives back the old object *(Claude's call: GDI's RestoreDC reselects the saved objects, and a re-made handle is a new object; not measured on the share: how often a handle selected at a SAVEDC is deleted before its RESTOREDC is not counted)*.
- **Device pixels.** One device pixel is one pixel of the key (**keyed**); page = the header's device size. A device value is taken to 1/16 px (nearest, ties up), then to the whole pixel (nearest, ties up): without the 1/16 step one page has 1,284 wrong pixels, with it 0.
- **Not drawn:** COMMENT, EXTESCAPE (150, 151, 152), FORCEUFIMAPPING, SETLINKEDUFIS, SETICMMODE (1, off), SETCOLORSPACE (stock 0x80000014), SELECTPALETTE (stock 15), SETLAYOUT 0, SETBRUSHORGEX (the origin of pattern brushes).
- ROP2 is 13, but 9 once (§3.4). Colours: the low 24 bits of a COLORREF; the high byte 2 is common, 4 on 3 brushes of one file. 0x04000000: the low 24 bits are used, **keyed** without a failing control (23 of 24 uses show, black, 9,316 px, 0 wrong). 0x04724c25 (332, 333): **unkeyed**.
- **Objects:** EXTCREATEPEN is 56 + 4 n bytes (the last 4 bytes are 0 on 13,256 of 13,256; offBmi and offBits are 56 + 4 n and cbBmi, cbBits 0 on every pen of this machine's set, 13,399 of 13,399, 2026-11-30: a pattern pen is told by a size, never by an offset); SETMITERLIMIT's value is an integer here (1, 4, 8, 10), not a float. Font records: 368 bytes (LOGFONTW at 12).

### 3.2 Paths, shapes, clips (**keyed** but as said)

- A path bracket is never nested and every FILLPATH, STROKEPATH, SELECTCLIPPATH follows a closed one. POLY\*16, POLYDRAW16, LINETO, ELLIPSE and RECTANGLE draw at once outside a bracket and join the path inside it. Fill mode 1 is alternate, 2 winding.
- Filled boxes, BITBLT PATCOPY, closed straight fills (both modes) and clip boxes (right and bottom edges out): 0 wrong outside text on the 55 pages, but 3,956 px on the edges of curves. RECTANGLE: the box is inclusive (S64); with the null pen it is one pixel less each way.
- **POLYGON16 with the null pen and a solid brush also paints its outline** in the brush: its bottom row and right column are in (5 files, 120,179 wrong pixels without, 0 with; a sixth falls from 99,337 to 87,612, its note's fill; both fill modes, 292 records, 143,048 px of outline right with it, 0 without). **A pattern brush does not** (177 polygons, 104,439 px: 0 wrong without, 22,726 of 231,714 with), **nor does POLYPOLYGON16** (87 records: 13,240 px right without, 0 with; every one of their figures repeats its first point, no such POLYGON16 does, so which of the two decides is **open**). Cause unknown.
- Pens of width 3, 4, 6, 9, 13 as POLYGON16 or POLYLINE16: 0 wrong (59 records); LINETO of width 0: 0; a one-pixel line is not scaled by the world or map mode (cosmetic, 697 + 4525 records and others). Dashed pens (style 7, 249 records, 133 pages), **keyed**: the array is in device pixels (not times the width), dash first, started afresh at each figure's first point and carried across its corners; caps on every dash. Straight lines: w3 13,110 px, 1 wrong; w6 144, 0 wrong; w2 26,906, 1,037 wrong (times the width: 4,186, 108, 9,614 wrong; drawn solid 8,775, 114, 22,482). **A pen one device pixel wide counts its array in units of 3 px** ((1, 2) draws 3 on, 6 off): 6,431 px, 67 wrong (units of 2: 3,933; of 1: 3,791). Wrong still: w4 round caps on curves (1,573 of 4,969 px on one page: the period is right, the drift is about 2 px in 460, **inferred** the coarser flattening), the dots (1, 4) of w2 (3 px where a disc has 4), sloped w2. At most 8 dash entries (2, 4, 6, 8 seen). **Open:** dash entries of 0 (no key).
- **Pen style 6** (78 CREATEPEN pens of width 4, 40 pages, 2 files; drawn on RECTANGLE only, scale 1): no dash but a solid pen *inside the frame*. The line lies wholly inside the box: a solid pen on the box shrunk by half the width on each side. Style 0 on the box's edge would stand half a width out. No keyed page has it. S64 §2.1.25 says so of every "drawing record that takes a bounding rectangle": so an ELLIPSE too (0 drawn); the half pen on each side is *(Claude's call)*. On a record without a box it is style 0.
- **A pen's device width** = the logical width × the x scale (map mode and world), rounded, at least 1 *(Claude's call)*: no pen of the share is drawn under a scale (0 records). Width 0, stock pens and cosmetic pens are one device pixel.
- Curves (POLYBEZIER16, POLYBEZIERTO16, paths): 0.5 to 10% of an outline's pixels differ. **Inferred:** the converter flattens more coarsely.
- Clips: EXTSELECTCLIPRGN mode 5 (21,484: 846 without data reset it) and mode 1 (95), boxes 0 (5), 1 (20,633), more (95, at most 126); SELECTCLIPPATH mode 1 (14,448) and 5 (280); INTERSECTCLIPRECT; EXCLUDECLIPRECT (6); SETMETARGN (5 pages). An empty region draws nothing (4 draws, 2 pages).

### 3.3 Pictures

- STRETCHDIBITS, STRETCHBLT, BITBLT: DIB header 40 bytes, usage 0, bit count 1, 4, 8, 24, 32 (32: compression 0, or 3 on 5 records), stride × height bytes, height positive (0 of the share's DIBs are top-down; a negative height is rows from the top *(Claude's call)*, **unkeyed**: S64 leaves the DIB header to `[MS-WMF]`, which was not read, and says nothing of direction). Compression 3 has cbBmi 52: after the 40 bytes three u32 masks, 00FF0000, 0000FF00, 000000FF (5 of 5: 4 ALPHABLEND, 1 BITBLT). They are read and must be these; other masks, or a compression other than 0 and 3: the picture is unsupported. Destination and source sizes and source origins are never negative and sizes never 0 (0 records of all picture types, record 123's too): a negative one is unsupported, a size of 0 draws nothing. 8 bpp tables may be short: no index passes the table (1820 pictures). 24 and 32 bpp score alike; the high byte of 32 bpp is not read, but in ALPHABLEND.
- **Enlarging** (stretch modes 1 and 3; 24, 8 and 4 bpp): the converter interpolates, x = i (c − 1) / n along each axis: the first output pixel is the first source pixel. 16.16 steps, 8-bit weights, across then down, each rounded. **Keyed** on 4,423,608 px, 0 wrong. A picture with one row or column: nearest. One picture, 245 p0 (stretch mode 1, 1024 × 768 to 6400 × 4800), has a smoother step, about 1.9 source px wide and centred on the true edge: placed exactly (half-pixel bilinear 83,521 of 30,720,000 px off by more than 16; moved by 1 px 316,564 or more; flipped 15 M; BGR 2.9 M), the filter is **open** (m1 bilinear and a triangle tried) and no other keyed picture has it. A PDF viewer scales: not exact by construction.
- **1 bpp pictures and masks are never interpolated**, enlarged or reduced: output pixel i takes source pixel ⌊(2 i + 1) c / (2 n)⌋, the one under its centre (what a PDF viewer does without `/Interpolate`). **Keyed**: AND 1,059,187 px, 0 wrong; PSDPxax 484,507, 66 wrong; one reduced PSDPxax (mode 2) 65,920, 0 wrong. ⌊i c / n⌋: 46,515, 20,417 and 1,526 wrong; interpolated: 282,266, 25,133 and 2,251. The SRCPAINT masks of the SRCPAINT / SRCAND pairs the same (1 px off by more than 16 of 302,096; interpolated 670, ⌊⌋ 161); the 8 bpp half of the pair is interpolated.
- STRETCHDIBITS whose source passes the DIB (5 records, 5 pages, 5 files): xSrc 0, ySrc 5 to 31, cxSrc and cySrc the DIB's own size. Draw the whole DIB (**inferred**). They are also the only STRETCHDIBITS with ySrc > 0. Any other source that passes the DIB is unsupported.
- **Open:** pictures of 8 bpp and more that shrink (445 of STRETCHDIBITS and STRETCHBLT, some 11 pages; no key); the 5 STRETCHDIBITS whose source passes the DIB, no key; 245 p0's filter; 217 p0 to p2 and 231 p0 (335 px), no new key; the 66 px of PSDPxax left.

**Record 123** (1768 in 166 pages, 51 files): a picture record whose DIB is replaced by a 34720 strip.

| Offset | Value |
|---|---|
| 0, 4 | 123; size = 32 + a + payload length |
| 8 | embedded type: 81 (1706) or 77 (62) |
| 12, 16 | 2, 32 |
| 20 | a, the fixed part of the embedded record: 80 (type 81), 108 (77) |
| 24, 28 | payload offset 32 + a; payload length |
| 32 | the EMR_STRETCHDIBITS or EMR_STRETCHBLT, fixed part only. Its size and bitmap offsets are those of the original, whose 40-byte header and bits are not there. rop SRCCOPY, usage 0, identity source transform |
| 32 + a | a 34720 strip (§10): step 0x4cd36, resolution 0, 3 components, W 33 to 1662, H 5 to 739 |

- The strip's height and width are the picture's; its samples are bottom-up as in §10, colours as §10's. cbBits is the original DIB's (stride of 24 bpp on 1416, 32 bpp on 352, times the height): 1768 of 1768; nothing is taken from it.
- The 57 that draw a part (one file, 4 pages): **ySrc counts from the bottom** (**keyed** on 14 of 14 with cy under H: 0 of 615,347 px off by more than 2; from the top 39,114; the two with ySrc > 0 do not tell). That the original was top-down is not seen (its header is lost): **open**.
- **Keyed** pixels: two pages, enlarged (211 × 195 and 130 × 149): 472,129 px, 0 off by more than 1 under real-valued bilinear; flipped, mirrored or BGR 90 to 99.7% wrong. 1046 of 24 bpp and 351 of 352 of 32 bpp are drawn on keyed pages: at most 12 levels off outside one page. The STRETCHBLT form (77, 62 payloads, all 24 bpp, SRCCOPY, source 0,0) is **keyed** too: 14 payloads of 2 files, 5,055,633 px, 9 off by more than 2, none by more than 16 (flipped 2,094,097, mirrored 2,137,704, BGR 1,129,483 off by more than 16).

### 3.4 Raster operations and brushes

- SRCCOPY (28,704 STRETCHDIBITS, 171 STRETCHBLT, 1 BITBLT); PATCOPY (12,333 BITBLT, all solid brushes).
- SRCAND: 7,591 of 1 bpp, **2 of 8 bpp** (file 226, pages index 288 and 419, no SRCPAINT on either page; their tables have 256 entries, and only pure black and pure white are used; 566 × 227 and 310 × 474 px drawn at twice the size). 1 bpp: the black of the table paints, white keeps. **8 bpp with only black and white used: the same, as if 1 bpp** (nearest, never interpolated: **inferred** from the 1 bpp key; the two have no key). Any other colour in an 8 bpp SRCAND that no SRCPAINT precedes: each channel of the page AND the picture's *(Claude's call: drawn as Multiply, which is AND when the picture's channels are 0 or 255; `unkeyed` `srcand`)*. PSDPxax 1 bpp (5,160), solid brush: the same, in the brush's colour. Scaled: nearest, never interpolated (3.3).
- SRCPAINT 1 bpp then SRCAND 8 bpp (336 pairs, 63 pages): the picture where the mask lets it show; the picture is white where the mask keeps (336 of 336): the same as the picture with that mask.
- ALPHABLEND (4 records, 2 pages), **keyed**: bottom-up, premultiplied (result = source + background × (255 − alpha) / 255), unscaled: 8,425 px, 0 wrong; straight alpha 2,062, opaque 2,818, top-down 6,562 wrong.
- BITBLT SRCCOPY with a bitmap, **keyed**: 32 bpp, scaled by the world transform, drawn as a bottom-up picture like any other: 260,311 px, 0 off by more than 2 (11,836 wrong when drawn as a box).
- SRCINVERT, black POLYGON16 with ROP2 9, SRCINVERT (1 page), **keyed**: the picture inside the polygon, what lay below outside it: 175,986 px, 95 wrong, all touching the pen drawn over it next; without the first SRCINVERT, the polygon or the second: 52,169, 118,570, 170,840 wrong.
- CREATEMONOBRUSH (113, 80 pages, 8 × 8): bit 0 = text colour, 1 = background (**keyed** on uniform cells, 289,252 px of 64 rectangles). Ones per cell: 0, 32, 48, 64. **The 32- and 48-one cells are keyed** (origin 0,0): the 8 × 8 cell is a bottom-up DIB laid from the page's top left corner, 566,926 px in 214 rectangles, 68 wrong; moved 1 px across or down, 73,731 and 73,736 wrong; rows top-down 73,736; polarity reversed 566,789. A brush origin other than 0,0 is never used with a patterned cell on a keyed page: **unkeyed**.

### 3.5 Text

- EXTTEXTOUTW has Dx on 85,808 of 85,808. Options: 0x4 (ETO_CLIPPED; 27,976), 0x10 (glyph indices; 33), 0x1000. Text align 0 (top; 35,840), 0x18 (baseline), 0x19 (baseline, current position). SMALLTEXTOUT (17,504): one or two bytes a unit (0x200), with the box or without (0x100); no Dx. 114 with no characters and ETO_OPAQUE (0x2): a box in the background colour. Escapement 0, or 900 and 2700 (168 fonts), other (2): escapement and orientation are equal. A unit of one byte is the code point of its value (S64 §2.1.11: the low byte of a UTF-16 code whose high byte is 0).
- **Size** (the em, in device pixels), from LOGFONT Height h:

| h | Size | Share (drawn texts) | Status |
|---|---|---|---|
| < 0 | \|h\| × the y scale | 103,193 of 103,198 | **keyed**: the 21,927 embedded and 1,055 named glyphs below were drawn at \|h\| pixels; Dx = the font's advance × \|h\| / 1000 within 1 unit on 85% of 1.25 M codes |
| > 0 | h × unitsPerEm / (usWinAscent + usWinDescent) of the drawn font, × the y scale: h is the cell's height (S64 2.2.13, S74) | 5, 1 page (SMALLTEXTOUT, align 0) | the two OS/2 fields: *(Claude's call)*; not keyed |
| 0 | 12 points *(Claude's call: GDI's default is not given, S74)* | 0 | `unkeyed` |

- **Map mode 8 and the world scale** apply to text as to lines: the reference point is the device value rounded to a whole pixel (3.1), each Dx is times the x scale, size times the y scale; a glyph is as wide as x scale / y scale says. **Measured** on the 268 EXTTEXTOUTW under a scale (110 map mode 8 on 2 pages, 158 world on 1; scales 0.314, 0.155 × 0.151 and 0.525 × 0.467): the record's own bounds are ΣDx × the x scale wide (142 records without escapement and over 3 units: median 0.997, 0.95 to 1.03) and 1.08 to 1.21 × \|h\| × the y scale high, a font's cell. SMALLTEXTOUT has no bounds: 8,096 on 16 pages of map mode 8 follow the same rule, **inferred**. The text's graphics mode field is 1 on every record and its exScale and eyScale are not read. Text is never mirrored on the share: a negative scale: unsupported.
- **Weight, italic, pitch and family** (drawn texts in named fonts, 49,698 on 462 pages): weight 400 on 44,022, 700 on 5,676 (287 pages, 84 files); italic 421 (90 pages, 38 files); underline, strikeout, width not 0, a name that begins `@`: 0. Embedded fonts: never 600 or more, never italic, width 908 (below). Pitch and family: variable swiss 26,332, variable roman 9,898, fixed 149, variable without family 127, both 0 13,180 (295 pages), 0 with a family 12. The substitute and the style rule: 0001 §3a. 21 names, 8 of which are named here; 49,698 texts: code points under U+0250 (693,136), U+2000 to 20CF (1,317 on 149 pages), 2 others; **none** CJK (the charset 128 texts are Latin).
- **The opaque background** (mode 2, or never set): 3 SMALLTEXTOUT of 1 page, white, and no EXTTEXTOUTW. Its box: from the reference along the text's direction as wide as the sum of the advances, usWinAscent above the baseline and usWinDescent below it, by size. GDI draws it; S64 does not give the box: *(Claude's call, `unkeyed` `opaque`)*. ETO_OPAQUE with characters (0 records): the record's rectangle in the background colour, before the text *(Claude's call)*.
- **Letters.** A named font's units are Unicode (54,710 texts beyond Latin-1). The classes, exact or not:

| Class | Records, pages | Rule |
|---|---|---|
| Private-use, charset 1, clip precision 128 (embedded font, §4): codes F020 to F0FF | 53,472, 716 (28 files) | the code is looked up in the embedded font's (3,0) cmap (the order of cmaps: 0001 §3a). 53,472 of 53,472 find their font; every code drawn but F020 (1,092,126) has an outline. **Keyed**: 21,927 glyphs on 111 pages, median overlap with the ink 0.88 (another code of the font 0.32 to 0.52) |
| Glyph indices, face embedded | 28, 1 (file 88) | the index is the embedded font's glyph (420 codes, all mapped); letter: cmap backwards. Not keyed (no 37679) |
| Glyph indices, Tahoma | 5, 1 | 297 codes: the letters match 37679 at 99% through a local Tahoma's cmap (not shipped: 0001 §3a); the shapes need Tahoma. **Inferred** |
| Symbol charset (2), codes F021 to F0FE, not mirrored | 336, 61 (21 files) | the low byte is the named symbol font's own code (below) |
| Text without advances (SMALLTEXTOUT, EXTTEXTOUT) | 13,721, 141 | advance = the font's **unrounded** advance × size: **keyed** on 207 of 207 lines (one file) within 1 px; rounded 81, hinted 28 |
| Align 0 (top) | 35,384, 242 | baseline = y + round(usWinAscent × size / unitsPerEm). **Keyed**: 1,055 glyphs: 905 exact, 145 one pixel lower, the rest within 2 |
| Plain text in named fonts | the rest | letters exact (Unicode), places exact where Dx is there |

- **The letter of an embedded-font code** (private-use, mirrored): byte b = 0x120 − (code & 0xFF); F020 is the space. 0x21 to 0x7E is ASCII: aligned with 37679's letters on 482 pages (median share 0.87 of letters, 0.96 of the page's letters); the outline's nearest standard letter (7,149 of 7,273 pairs); letter pairs (1.23 M of 1.26 M codes).
  0x80 and above (6,699 codes): **inferred, by font:** Mac Roman if the font draws any of C9, D0 to D5, DE, DF and nothing of 80 to 9F, else Windows-1252 (11 faces with 5,528 codes, 61 faces with 1,171). 12 cp1252 codes of A0 to FF and 8 others are undecided: they take the rule's letter, **unkeyed** (`letter`).
  **No letter:** b = 7F, 81, 8D, 8F, 90, 9D under Windows-1252, b over FF (low byte 00 to 1F), and Mac Roman F0 have no character: they take their own code U+F000 + the low byte (0001 §3a; 0 units of the share).
  **One symbol-like face (file 226: 510 codes, 11 shapes, 92 pages) draws its own shapes exactly, its hidden text is the mirror rule's letter and is wrong, and nothing in the file tells it from a text face, so the report cannot flag it** *(Claude's call)*: its charset is 1, clip precision 128, pitch and family 0 as the other 47 faces of the file, and no field of OS/2, name or post differs from the 790 other fonts.
- **LOGFONT width** not 0 on 908 embedded-font records (32 pages). 753 of 782 testable stretch by under 12% from width / xAvgCharWidth; of the 29 that stretch more, Dx is nearer the unstretched advance in 20, the width in 9. **Open.** 11 records of one page are turned 180 degrees.
- **Symbol fonts.** Wingdings (148 records, 21 pages; 6C, 6E, 8C) and Monotype Sorts (125, 36; 6C): 6C is a filled circle (Unicode 25CF), 6E a square (25A0, **inferred**; S80 gives 26AB and 25FC, not taken: 0001 §3a), Marlett (5 records, 1 page, charset 2) boxes, 8C 278A by a published table (S80, not keyed; 0001 §3a has the codes), the shape **open**; the converter draws Wingdings 6C for Monotype Sorts (overlap 0.98 of 102 records; Zapf Dingbats' 0.63). Symbol (63, 6; 19 codes and the space): Symbol's own table (S79), not keyed.
- Pages by need (1296 of 1297, one file is not in the list): 118 no text, 717 only embedded fonts, 461 named fonts only (416 of them use Arial, Times or Courier, 220 other Windows faces, 40 Arial Unicode MS of charset 128, 65 pages six faces outside the list; 141 pages have text without advances). Every page's letters have a rule to read them by; the one face above (92 pages) is read by it and wrong, not flagged.

### 3.6 Marks on vector pages

Section 13, over the turned page (25 pages of 6 files, field 5 = 0 on each, so no page has both a turn and marks). **Keyed** on 20 pages of 5 files: 891,270 mark px of the highlighter and the notes, 326 wrong (one file, whose page differs as much outside every mark), against 10,706 wrong with every mark moved by 2 px. Opacity 0 fills draw nothing. Pen strokes and note text on vector pages: not scored.

## 4. The other tags

**37679, the page's text** (1177 of 1177 vector pages that have it, 3370 of 3370 of the share's pages that have both): u16 `1`; u32 length; that many bytes of **UTF-8** (valid on 3370 of 3370; not ASCII on 3043), ending in one NUL that the length counts, none inside (31 pages have length 0: no words). 0 to 2 more NULs pad the value (76 pages).
Microsoft says it is plain text from OCR, or from the document ([5], S5); ExifTool's tag table names it MSDocumentText (0x932f, S65). The separators carry the layout:

| Character | Meaning | Count equals |
|---|---|---|
| space, LF, CR runs | between words; anything else is inside a word | words (dword 21 of 37681): 3370 of 3370 |
| LF `0a` | after each line, with a space before it | lines (dword 24): 3370 of 3370 |
| CR `0d` | after the LF of a zone's last line (the page ends `20 0a 0d`) | **zones: the count is nowhere in 37681** |
| FF `0c` | on a paragraph's last word, counted as a character | dword 25 on 2608 of 3368, one less on the others |
| `10`, `11`, `12` | inside a few words (62 in all) | not text |

A control character under U+0020 is never shown: it is dropped when the words are taken. 37679 and 37681 are on the same pages. On 119 vector pages neither is there.
On vector pages 37679 is ASCII on 156 pages, UTF-8 without private-use codes on 726, only private-use codes (the codes of EXTTEXTOUT, no letter) on 234 (25 files), both on 61 (21 files). It is an independent copy of the page text only where it holds letters: on the 234 a caller compares EMF with EMF (§3.5's letter rule on both). It is MODI's, not the EMF's: the report carries it (spec 0001 §5) for RENEW's check C3.

**37681, text positions** (MSDocumentTextPosition, 0x9331, S65; read to the last byte on **3368 of 3370** pages; `probes/text-positions/`). Five u32: 2, inflated length, 1, 0xFFFFFFFF, 0; one zlib stream, complete, nothing after it. Inflated, little-endian:

| Offset | Field |
|---|---|
| 0 | u32 version: 0x01010003 (OCR; 2674 pages) or 0x01000002 (printer driver; 696: 694 vector, 2 raster) |
| 4 | u32 64; u32 language (1033, 1031); u32 63 |
| 16 | 4 u32: left, top, right, bottom of all words (no words: 0x7FFFFFFF twice, 0x80000000 twice), at the dpi of offset 36 |
| 32 | u32 rotation 0, 90, 180, 270: how OCR turned the page. **Not to be applied** |
| 36 | u32 dpi x, dpi y (equal to the TIFF's on 3344 pages; on 26 the bounds, and only they, are scaled) |
| 44 | 6 f32 m11 m12 m21 m22 dx dy: identity, or a turn by a multiple of 90 degrees (74 pages the user turned after OCR) |
| 68 | u32 40; u32 **characters C**; 0; 0; u32 **words W**; 0; 0; u32 **lines L**; u32 paragraphs; u32 mean confidence (a reading; 0 to 999) |
| 108 | u16 fonts n; n × (u16 size, u32 0) |
| | **K zone boxes**; K × u8 (low byte of the rotation); K × u32 1; K × u32 1 |
| | **L line boxes**; L × u32 0 |
| | **W word boxes**; W × u8 word confidence; C × u8 character confidence; C × u8 font index (< n) |
| | version 0x01000002 ends here. Else: u16 a, a × 8 u32 (hyphenated words: word, word, box of the second part, its first and last character); u32 n; n × 28 bytes of font measures, each but the first behind a u16 index (1, 2, …); u16 g, g × 4 u32 (pictures); u16 t, t × 8 u32 (tables: rows, columns, first and last cell, box); u16 c, c × 4 u32 (cells); u16 W; W × (u32 font, i32 hyphenation or −1, u32, u32); 4 bytes 0, or on the 74 turned pages u32 turn, u8 0 |

K is the number of CR in 37679; no words: K = 0. A **box column** is n × (i16 gap, u16 width), then n × (i16 gap, u16 height): x0 = previous box's x1 + gap (the first: gap from 0), x1 = x0 + width; y the same, on its own. Boxes are pixels of the page as tags 256 and 257 give it, origin top left; **x1 and y1 are inclusive**. Word i of 37679 has word box i; its line is the number of LF before it.
The matrix maps a box to the stored page: x' = m11 x + m21 y + dx, y' = m12 x + m22 y + dy. Without it 1,879 of the 74 pages' 10,603 words leave the page, with it none. Text in the stored image is upright for an identity matrix, else turned by the matrix (99.96% of 293,875 words of 6 characters or more are wide in box space).
**Keyed against decoded pixels:** 95 of 95 code 4 and 34718 pages (on 34718 the edge is the exact ink pixel on 95 to 99% of words) and 2015 of 2061 pages of 34720; 46 not explained. **Open:** the 2 pages of file 321 (vector, version 0x01010003 with the printer's font table and a 17-byte zero tail); the last two u32 of a word's 16 bytes, the 28-byte font records, the confidences' scale. Vector pages need none of it.
Zone, line and word bounds equal offset 16's on 2615 of 2641 OCR pages (26 scale); on the printer's pages zones and lines do (696 of 696), words do not on 411 of 694.

**37680** (first page only, the file's last bytes; 4096 to 719,360 bytes on the share): an OLE2 compound file (§15), Microsoft's property storage (MSPropertySetStorage, 0x9330, S65; S5). Read: the `DICT` stream (§12), and **the fonts**.

**The document's fonts** (measured: 797 fonts, 29 files; at most 140 entries, 2,142,944 bytes inflated, 55,468 bytes and 228 glyphs a font). One stream (its name is 5 characters: find it by content, u32 1, u32 1, and u32 24 at offset 12):

| Offset | Value |
|---|---|
| 0, 4 | 1, 1 |
| 8 | length of the inflated data |
| 12 | 24 = offset of the first entry |
| 16, 20 | 0xFFFFFFFF, 0 |
| 24 | one zlib stream, to the stream's end |

Inflated: a chain of entries. **Offsets count from the stream's start, 24 bytes before the inflated data.**

| u32 of an entry | Value |
|---|---|
| 0 | font length |
| 1 | font offset (entry + 352, 797 of 797) |
| 2 | offset of the next entry = the end of this font; the last one's is the end of the inflated data (29 of 29) |
| 3, 4 | offset (entry + 20) and length (332) of an EMR_EXTCREATEFONTINDIRECTW. Its own size field says 368: only 332 bytes are there. LOGFONTW at +12 |

The font is Embedded OpenType (S70): version 0x00020002, flags 0x10000000 (every byte XOR 0x50; no MTX compression), size = length, charset 2. Unmasked it is TrueType: OS/2 cmap glyf head hhea hmtx loca maxp name post; 1000 units an em; cmap (1,0) and (3,0), equal; post 3.0; fsType 4. All 181,026 glyphs parse.
**Join by the LOGFONT face name** (28 of 28 files): entries of one face differ only in height and hold the same font. Do not join by the EOT family name (equal on 303 of 797). The fonts are hostile: entry order, offsets, zlib length, EOT size, sfnt directory are checked; a failure makes the text of that face undrawable and reported, never a refusal.

## 5. What a decoder refuses (never guesses)

**Walked over the share's 1297 vector pages and 448 files: none meets a row.** The old rule (constants in all seven header fields) refused 26 pages of 4 files; fields 4 and 5 now take their seen values. An EMF device size unlike the tags (`emf.device_mismatch` in the report, spec 0001 §5), an unknown record, value or picture is reported, not refused.

A file with a refused page is "can't convert"; never a partial PDF. Every byte is untrusted: lengths and
counts are capped (spec 0001 §8) before any allocation. A form that was never seen is refused with its
value named, not read as if known.

| Page kind | Refused when |
|---|---|
| any | the magic or an IFD is wrong; tag 259 is not one of the four codes (§2); there is not exactly one strip; a strip or an IFD overlaps another, or the header; a tag of §1's list is missing; tags 258, 262, 277 differ from §1's row for the kind; tag 278 is under the height; the page size cannot be had from tags 282, 283 and 296 = 2 |
| 34719 | a field of the strip header is not a value of §2 (fields 4 and 5 have several); the zlib header is not `78 01` (the only form: 1353 of 1353 vector pages of the share, 2026-11-27; 78 9c and 78 da are refused with the value named, *Claude's call*); the zlib stream fails, is cut short, or its length differs from field 3; the result is not one EMF from `HEADER` to `EOF` with every record size ≥ 8 and inside the stream |
| 34720 | §10, "A decoder refuses" |
| 34718 | §12: a token other than `BLCR` and `BLCT`; a header byte that differs from the table, the two fields it names as not read aside; height or width not tags 257 and 256; band mode `11`; a one-colour byte with a low bit set; a read past the end; a page that does not end on its last byte; the list at the end of `BLCT` |
| 4 | §14, "A decoder refuses" |
| marks | never: a mark that cannot be read or drawn is left out and named, the page is kept (§13.8) |

**The end test is part of the decoder.** Each raster coder has an exact end, checked at run time on every
page: 34720 per substream (§10), 34718 on the strip's last byte (§12), code 4 on the end code (§14). It
catches a wrong reading of the 34720 and 34718 coders, which no length check can. For code 4 alone it is weak: 78 of 166 planted faults (one V0 read as VR1)
still reached the end code, with wrong pixels. There the decode rests on T.6's tables and on this: 38 of 38 pages of the share, coded again from the decoded pixels, give their strip byte for byte (0 of those 78 did).

**Not a refusal:** the EMF header's record count (`nRecords`, offset 52) disagreeing with the records
walked. On 230 of the 1353 pages (among them the first page of each of the three files first measured:
424/422, 354/352, 289/287; 2026-11-30) it claims 2 more than the page holds, never another difference, while `nBytes` matches the stream exactly and the walk ends on `EOF`; the reference
render of those pages is complete (§7). The reader walks by record size and treats `nBytes` as the
authority; `nRecords` is recorded, never trusted.

## 6. Open

| Point | Where |
|---|---|
| 34720 grey (17 pages): no exact key exists, the converter dithers it; all 17 end exactly | §10 |
| 34720 pages under 1649 px high or 2177 px wide | on the share down to 1206 high and 1148 wide: the end test passes, no key; none in `test-media/`; below that two headers only of W2's narrower images (width 115 and 166), §10 |
| 34718: mode `11`, padding unit (8, 16 or 32), `DICT`'s u16 3 | §12 |
| 34718: header fields 14-15 and 30-31, not read | §12 |
| Marks: 5 highlighter px of 2,129,234, the reason of e, the pen's outline (80-90% exact), a picture's other Exif orientations and enlarged pictures (its 7,991 samples of 733,212 off from `zune-jpeg`'s decode are the bar, ruled by 9Reg, 2026-12-05, §13.7: not open) | §13 |
| Marks on vector pages (25 pages, 6 files): keyed on 20, pen strokes and notes' text there not | §3.6 |
| Vector: strip field 5 = 180's detail (1 page); record 123 with ySrc > 0 (2 keyed pages do not tell); its lost original's direction (top-down not seen) | §2, §3.3 |
| Vector: pictures of 8 bpp and more that shrink; the 5 STRETCHDIBITS with a source past the DIB; SRCAND of 8 bpp without SRCPAINT (2); 245 p0's filter; the 66 PSDPxax px; pen style 6 and dash entries of 0; round caps, dots and sloped w2 dashes; curve flattening; a brush origin other than 0,0 with a patterned cell; COLORREF 0x04724c25 | §3.2 to 3.4 |
| Vector: the opaque text box (1 page), a positive font height (1 page), text under a scale (16 pages of SMALLTEXTOUT: no bounds), LOGFONT width (32 pages), Wingdings 8C and Symbol's codes (sourced, no key), Mac Roman or cp1252 (20 codes), Tahoma's glyph indices (1 page) | §3.5 |
| Vector: one symbol-like face (file 226: 510 codes, 11 shapes, 92 pages) draws its own shapes exactly; its hidden text is the mirror rule's letter and is wrong, and nothing in the file tells it from a text face, so the report cannot flag it *(Claude's call)* | §3.5 |
| 37681: 2 vector pages of file 321; 46 of 2061 pages of 34720 against the ink; unused fields | §4 |
| `BLCT`: one file only, 3 pages | §12 |
| A MODI version, writer or code that none of these files came from | not seen |

## 7. Reference render (2026-11-22)

All 54 EMF pages, extracted as in §2, convert in LibreOffice (headless, Docker, recipe in spec 0001
§Testing):
54 of 54 PDFs. Four pages inspected as PNG by Claude (one from each file plus a title page): slide pages
drawn completely — titles with shadow, bullet lists, a gradient side bar with text rotated 90°, page
numbers. LibreOffice substituted its own fonts for the EMF's, with the layout intact (glyph positions
come from the EMF). Its PNG export placed the A4-landscape frame (`rclFrame` 29700 × 21000, 0.01 mm) on a
portrait Letter canvas: an export setting, not the data. Page content is not recorded here.

## 8. The whole collection (9Reg's shares, counted 2026-11-22)

`lumento-renew/tools/count_tiff_mdi.py`, headers and IFDs only: **448 MDI files, 3513 pages** (one MDI
named `.tif`).

| Page compression | Pages | Share | Status |
|---|---|---|---|
| 34720 | 2113 | 60% | decoded (§10); pixel-exact on 78 of 78 keyed sample pages; 17 of the 2113 are grey |
| 34719 | 1297 | 37% | vector EMF (§2, §3); 63 record types and 123, 0 faults |
| 34718 | 65 | 2% | decoded (§12): 62 `BLCR`, 3 `BLCT` |
| 4 (CCITT G4 fax) | 38 | 1% | published coding, ITU-T T.6 (§14) |

62% of the pages are pictures of a kind Microsoft never published.

Files by the set of page codes they hold (the tool's per-file split, run 2026-11-23):

| Codes in the file | Files |
|---|---|
| 34720 | 283 |
| 34719 | 136 |
| 34718 + 34720 | 19 |
| 4 + 34720 | 8 |
| 34718 | 1 |
| 34719 + 34720 | 1 |

136 of 448 files (30%) are vector only; 311 hold 34720 pages, 20 hold 34718 pages, so every kind is
needed. The same run counted 5674 TIFF files (one more was unreadable) and noted one `.tif` that is
neither TIFF nor MDI and one folder it could not read.

**The raster census (2026-11-24, `probes/census/`)**: the end test run over every raster page of the 312
files that have any (2217 pages; counts only).

| Kind | Result |
|---|---|
| 34720 | **2113 of 2113 pages end exactly** (2096 colour, 17 grey): 493,446 bands, 2⌈H / 32⌉ on every page; 5,615,464 tiles (36,240 grey); 12,292,440 coded substreams, none refused; 4,481,472 empty ones. Every header byte as §10's table |
| 34718 | **`BLCR` 62 of 62 end on their last byte; `BLCT` 3 of 3** (sections, zlib blocks, `RESI`, `PAGE`). Bands of the `BLCR` pages: 2077 of mode `01`, 1058 of `00`, 573 of `10 1`, 6 of `10 0`, none of `11`; no non-zero pad bit. `BLCT`'s position streams are checked in the samples only (§12; its 3 pages are the same one file's) |
| 4 | **38 of 38 pages decode** (110,427 rows), end on the end code, and coded again give their strip byte for byte (§14) |
| 34719 | 1 page (its file holds 34720 too): not read here |

| Extreme, all 34720 pages | Value |
|---|---|
| Longest unary part | 354 |
| Largest magnitude | 605 |
| Largest k / kr / krp / kp | 10 / 10 / 80 / 146 |
| Largest count, luma / chroma | 4096 / 1024 |
| Negative zeros | 0 |

Largest seen in the samples: page 9504 px wide, 8192 px high, 60,217,344 px (public photos; 15,463,532 px
in 9Reg's); strip 4.6 MB (34720), 142 KB (34718), 521 KB (code 4), 201 KB (34719); file 51 MB; 53 pages.
Over the share (448 files): page side 6000 px, page 20,400,000 px (34720), strip 5,504,111 bytes; page side 275 to 1735 pt; smallest 34720 page 1148 wide, 1206 high;
file 122,631,488 bytes, 461 pages, 23 IFD entries (each the largest of any file); one file's picture pages 744,574,445 px and 121,809,467 strip bytes. The 2178 strips
of 34720 and 34718 come to 2,137,585,745 and 3,592,602 bytes in all. Spec 0001 §8 sets the caps: none refuses a file of the share.

## 9. Raster samples

`test-media/` (gitignored, renamed, originals only read) holds 25 MDI files of 9Reg's (233 pages) and, in
`wild/`, 33 public ones (SOURCES S52, W2): 32 photos (34720) and one 34719 page. One file
comes with a **reference**: a one-page 34720 MDI and a PDF made from the same document on Windows in 2006 (one 1240 × 1754 8-bit JPEG, 150 dpi). Layout and content match; pixels cannot (JPEG is lossy).
The exact keys are §11's. Page content is not recorded here.
**Three more files (14 pages, 2026-11-24)**, with keys: `sample-marks-6` (2 pages, 34720), `sample-marks-7` (4, 34720), `sample-mdi-34718+34720-7` (7 `BLCR`, 1 34720). Counts "of 266" and "of 233" in this file are
from before them; the share's counts already held their pages.

A second reference pair was withdrawn (2026-11-23, `PROVENANCE.md`): its PDF came from an online service
whose terms forbid this use. The PDF is gone; the MDI is 9Reg's own and stays a sample.

What identifies each kind, before any decoding:

| Code | Image tags | Strip starts with |
|---|---|---|
| 34720 | §1; 100, 300 or 400 dpi | ASCII `PTC+MSHM`; height, width as LE u32 at 60, 64 (§10) |
| 34718 | §1; 300 or 400 dpi; 2480–4676 px a side | `18 00 00 00 02 00 00 00`; ASCII `BLCR` or `BLCT` at 26; height, width as LE u32 at 32, 36 (§12) |
| 4 | §1; 300 dpi | G4 data, no header (§14) |

## 10. Code 34720: the layout (2026-11-23)

Measured from MDI bytes only (`probes/ptc-34720/`, whose `NOTES.md` has the detail). The marker suggests
Microsoft Research's Progressive Transform Codec (Sources 7–9), but the bitstream is not the 2000
paper's (no bit planes, no 8 × 8 lapped transform); it is closer to the later HD Photo / RemoteFX line.

Strip header, 86 bytes, all little-endian:

| Offset | Value |
|---|---|
| 0 | ASCII `PTC+MSHM` |
| 8 | u32 0x14 |
| 20, 40 | u32 strip length − 86 |
| 24 | u32 1 |
| 44 | u16 2, u16 1 |
| 48 = 52 | u32 0xd567, 0x4cd36 or 0x8ed91: varies by file, not by page size; the quantiser step (Pixels, below). The share's 2113 pages: 0xd567 1192, 0x4cd36 763, 0x8ed91 158, no other value |
| 60 / 64 | u32 height / width |
| 68 = 72 | u32, a resolution in pixels per metre by the values 11811 (300 dpi) and 15748 (400 dpi); 2835, 3780, 315, 394 and 0 also seen. Not the page's: use tags 282 and 283 (§1) |
| 76 | u32 8 (bits per sample) |
| 80, 82 | u16 components: 3, 3 (colour) or 1, 1 (grey, below) |
| 84 | u16 tile width: min(256, W rounded up to the next multiple of **32**). 256 on all pages here (169 of 169 sample pages, W ≥ 2177; 2113 of 2113 of the share, W ≥ 1148). The narrow case is the 1768 pictures of record 123 (§3.3): 64 (8), 96 (41), 128 (22), 160 (157), 192 (30), 224 (42), 256 (1468), 1768 of 1768 (a multiple of 64 fails 240). W ≤ 32 not seen (least 33). Their pixels decode (88,459,981 px; keyed on two pictures, W 211 and 130). The one-block pass is not reached by them |
| 86 | u32 × bands: band offsets, counted from the first byte after this table (byte 86 + 4 × bands). The first is 0; they never decrease; each is ≤ strip length − (86 + 4 × bands), checked before use; a band ends where the next starts, the last at the strip's end |

All other header bytes are 0. The body is a stack of bands of 16 rows, **stored bottom-up** (band 0 is
the page's bottom; a spare band is padding above the top). A band holds ⌈W / tile width⌉ tiles; a tile is
a u16 length then three substreams (one on a one-component page), each a u16 length, a u16 count (coded coefficients, at most 4096 =
256 × 16) and its bits. Each length counts itself and all that follows in its tile or substream: a tile's length is ≥ 2 + 4 × components and ≤ the bytes left in its band, a substream's ≥ 4 and ≤ the bytes left in its tile; check both before subtracting. An empty substream has count 0 and no
bits. The tiles fill their band exactly and the substreams their tile, on all 556,896 tiles of the samples' 162 pages.

Earlier steps (fits that were replaced, T.832's transform ruled out, per-position factors, rounding searches) are in NOTES of `probes/ptc-34720/`, not here. The rest of this section is complete:
coder, layout, transform, colour. A reference decoder in some 200 lines of C is `probes/ptc-34720/ptcfull.h`.

Coder track 4 (2026-11-24, NOTES "Coder track 4"; `probes/ptc-34720/ptcdec.py`). **The entropy coder, complete.** Every substream is two segments, each with a fresh state: DC + LP (the first 16 m symbols),
then, only when count > 16 m, the HP (count − 16 m symbols) from the next byte boundary. The first segment has min(count, 16 m) symbols, not 16 m: "the segment's end" below is that number. The bits skipped at the seam are all 0
(478,627 coded-HP substreams of 169 sample pages; 6,273,463 of the share): another value is refused. m = the tile's macroblocks (tile width / 16; right-edge tile: ⌈w / 16⌉ rounded up to
even), half that for chroma. Start: k = kr = 1, kp = 8, krp = 4. After every codeword: kp moves, is clamped to 0..160, and k = kp >> 4.
After every codeword that codes a magnitude (rows 2, 4 and 5; zeros of row 5 included): krp moves by vk − 1, is clamped to 0..80, and kr = krp >> 3, **also when vk = 1 moves it by 0**. The start values k = kr = 1 do not
follow from kp and krp: k = 1 holds for the first codeword only, kr = 1 until the first magnitude is coded (then krp >> 3: 4 >> 3 = 0). Floor and recomputing are settled: without the floor of kp 24,953 of 48,917 substreams of 12 pages
fail the end test, with kr recomputed only when krp changes 1,610 do, as here 0.
GR(kr) of v = v >> kr ones, `0`, then kr low bits (high bit first); sign 1 = negative. `count` = index of the last nonzero + 1, except in
a DC-only stream (count ≤ m), where it is the last nonzero DC (running sum) + 1.

| State | Codeword | State move |
|---|---|---|
| k > 0 | `0` = 2^k zeros | kp + 10 |
| k > 0 | `1`, k run bits, sign, GR(kr) of magnitude − 1 | kp − 14, krp + vk − 1 |
| k = 0, kr < 3 | `0` = one zero | kp + 6 |
| k = 0, kr < 3 | `1`, sign, GR(kr) of magnitude − 1 | kp − 4, krp + vk − 1 |
| k = 0, kr ≥ 3 | sign, GR(kr) of the magnitude itself, zeros included | kp + 4 for a zero, − 4 otherwise; krp + vk − 1 |

vk = the unary part (the ones): refuse when it passes 4095 (spec 0001 §8), while counting, before `vk << kr` and `krp + vk − 1` are formed; then v ≤ 4095 × 2^10 + 2^10 = 2^22 and everything here fits an i32. **Exact:** all 392,701 nonempty substreams of the 14 sample files holding 34720
and 281,251 of 281,251 sampled from 241 other files of 9Reg's end exactly (under 8 bits left, all 0, last nonzero at count − 1), for the
three header values, Y and both chromas. Over the whole share the largest unary part is 354, the largest magnitude 605, and a negative zero
(sign 1, magnitude 0, possible only in the last state) never occurs (§8). A `0` run may pass the segment's last symbol: it is cut there
(267,982 times in the samples' 162 pages). A `1` run never reaches the segment's end (0 times in 1,300,006 substreams of 169 sample pages, 0 in the share's 12,292,440): refuse it. Bits are read high bit first, and none past the substream's end.

**Layout of the coefficients (settled; NOTES steps 8, 10, "Chroma track 1").** All in plane orientation: **plane row 0 is the image's bottom row**, band b is plane rows 16 b .. 16 b + 15,
image row y = plane row H − 1 − y. The bands are 2⌈H / 32⌉ (162 of 162 sample pages, 2113 of 2113 on the share; take this number, do not look for the table's end in its values); the spare plane rows lie above the image's top, the spare columns right of it. A tile's substreams are Y, Co, Cg (three), or Y alone
(one component, below). A tile has m macroblocks of luma (16 × 16 px, left to right) and m / 2 of each chroma (32 × 16 px each, 16 × 16 samples: 2:1 across, 1:1 down). Within a substream of M macroblocks:

- symbols 0 .. M − 1: the DCs; the first is absolute, each next one is the difference from the macroblock to its left (so running sums). Not carried from tile to tile.
- symbols M .. 16 M − 1: M values for each j = 1..15, macroblocks left to right: the LP coefficient j, at 4 × 4 position (x, y) =
  (1,0) (0,1) (1,1) (2,0) (2,1) (0,2) (1,2) (3,0) (3,1) (2,2) (0,3) (1,3) (3,2) (2,3) (3,3); (0, 0) is the DC.
- from 16 M on, luma: the HP values of the 4 × 4 blocks, positions in the same order cut into four groups: 3, 4, 5, 3 positions. One group after the other: for each block (block = 16 × macroblock + r), the group's values at
  consecutive symbols. r counts the macroblock's 4 × 4 blocks along a Hilbert curve, (column, row) = (0,0) (1,0) (1,1) (0,1) (0,2) (0,3) (1,3) (1,2) (2,2) (2,3) (3,3) (3,2) (3,1) (2,1) (2,0) (3,0). Full count 256 M.
- chroma: only the positions with y ≤ 1 are coded, groups {(1,0) (0,1) (1,1)}, {(2,0) (2,1)}, {(3,0) (3,1)}; the rest are 0. Full count 128 M.

Symbols past `count` are 0; in a DC-only stream (count ≤ M) the DCs past `count` are 0 too.

**Pixels (settled, exact, 2026-11-24; NOTES "Edge track 1"; `probes/ptc-34720/ptcfull.h`).** All arithmetic is integer; `>>` is the floor shift (arithmetic); h(x) = (x + 1) >> 1. header = the value at 48. For each component by itself:

1. **Dequantise.** DC and LP: value × q, q = (16 header + 50) / 100, integer division (8741, 50348, 93617 for 0xd567, 0x4cd36, 0x8ed91). HP: value × header. No other scaling, no weights.
2. **Level 2:** put the 16 values of each macroblock into a 4 × 4 at their positions; all macroblocks of the plane make an array of 4 × bands rows by 4 × (macroblocks across) columns. One pass along the rows, then one along the columns. Every value v of the result becomes (v + 8) >> 4.
3. **Level 1:** an array of 16 × 16 per macroblock: those values at position (0, 0) of each 4 × 4 block, in place of the macroblock's 4 × 4, and the HP values at the other 15 positions. One pass along the **columns**, then one along the **rows** (the opposite of level 2).
4. **Component value** in 1/256 pixel around 0: (v + 1024) >> 11.

**One pass** (along one axis; the same at both levels, both axes) takes blocks (c0 c1 c2 c3) and gives as many samples. For two neighbouring blocks, L the one with the lower plane column (or plane row) and R the next:
```
U = R.c0 + R.c1 + h(R.c3)     V = L.c0 − L.c1 − h(L.c3)
T = R.c2 + R.c3 − h(R.c1)     S = L.c2 − L.c3 + h(L.c1)
s = U + V    X0 = 2 s + h(s)    X1 = U − V    X2 = T + S    X3 = T − S
a = X0 + 2 X2    b = X0 − 2 X2    c = 2 X1 + X3    d = X1 − 2 X3
the four samples at L[2] L[3] R[0] R[1]:   a − c,  b − d,  b + d,  a + c
```
The first block's outer two samples (0, 1) come from U = c0 + c1 + h(c3), T = c2 + c3 − h(c1): samples 5 U + 4 T, 5 U − 4 T. The last block's outer two (2, 3) from U = c0 − c1 − h(c3), T = c2 − c3 + h(c1): 5 U + 4 T, 5 U − 4 T.
One block alone has both. Nothing else is rounded; the plane is transformed whole (spare bands and columns included) and cropped to the image afterwards. `h(x)` halvings are ties up; the 2 s + h(s) is 5/4 s in units of 1/2. Level 2's samples and the final are rounded to nearest, ties up.

5. **Upsampling** (per plane row, on the 1/256 values): cut each chroma row to n = ⌊W / 2⌋ samples s[0 .. n − 1]; s[−1] = s[0], s[n] = s[n − 1]. Pixel 2k = (3 s[k] + s[k − 1] + 2) >> 2, pixel 2k + 1 = (3 s[k] + s[k + 1] + 2) >> 2, for k up to n − 1. In an odd-width image the last pixel 2n is s[n − 1] itself (= (3 s[n] + s[n − 1] + 2) >> 2).
   W = 1 leaves no chroma column: not seen, refused for three components (a one-component page has no chroma). It cannot come through `convert`: 3 points at 50 dpi or more (spec 0001 §8) is at least 3 px.
6. **Colour:** R = Y + Co − Cg, G = Y + Cg, B = Y − Co − Cg (in 1/256), each (x >> 8) + 128, clipped to 0..255 once at the end.

**One component** (u16 at 80 = 82 = 1; 17 pages of the share: SamplesPerPixel 1, 8 bits, Photometric 1, one substream on each of their 36,240 tiles, m as for luma, width 2496 to 2516 px, every page ends exactly; one of them is in the samples: sample-mdi-34718+34720-4 p7, IFD SamplesPerPixel 1, Photometric 1, BitsPerSample 8): the tile holds one substream, the luma; pixel grey = (Y >> 8) + 128, clipped. The plane is
decoded and written as 8-bit grey. Microsoft's converter instead writes that page dithered to 16 grey levels (multiples of 17), which the decoder does not reproduce: 98.8% of its pixels are one of the two levels around the decoded grey, its 16 × 16 block means are within 0.34 (sd) of the decode's,
mean −0.15, and an ordered dither of one threshold per cell explains at most 96.4% (16 × 16 cell): the decoded grey agrees with it, the dither is the converter's drawing.

**Checked:** against Microsoft's converter on every page of the sample files that holds 34720 and has a key (74 of 75; the one without is the one-component page), whole images, edges included: **717,979,730 pixels, 407,650,254 of them coloured, 0 wrong** (0x4cd36 25 pages, 0xd567 39, 0x8ed91 10). The rounding was fitted on
six pages (the last step on an 18-million-pixel crop of them); 68 pages were never in that fit. Four pages more, keyed later (§9; all 0x4cd36; `ptcfull` as it stood): 54,300,172 pixels, 8,455,057 coloured, 0 wrong, so **78 pages, 772,279,902 pixels**. Controls, one operation changed, on the six pages: each of the 24 rounding places, and 5/4 formed another way, gives 21 to 4,395 wrong pixels (only a floor to half a unit at the very end is the same, by construction); pass order, on 13 pages: both levels rows first 1525 wrong, level 2 columns first and level 1 rows first 4364, both columns first 3611, against 0.
Not in the media, so not measured: header values other than the three, small pages (the scored ones are 2438 px wide and 1649 px high or more, all with 256-px tiles; a plane of one block follows the rule above by construction only), more than one 34720 strip per page. Step 3's results stay below 2^27 on the pages here (a 32-bit integer holds them); with every coded value capped at 2^22 in magnitude 64-bit integers cannot overflow: saturate the 1/256 value before adding.

**A decoder refuses** a page when:

- the strip is under 86 + 4 × bands bytes, or any constant of the header table differs (the zeros included); 20 or 40 is not the strip length − 86; 48 ≠ 52 or not one of the three values;
- height or width is 0 or differs from tags 257 and 256; (80, 82) is not (3, 3) or (1, 1), or does not match tag 277; the tile width is not the table's;
- a band offset breaks its row of the table (first 0, never less than the one before, ≤ strip length − (86 + 4 × bands)); a tile or substream length is outside the bounds above; a band's tiles are not ⌈W / tile width⌉ or leave bytes over; a tile's substreams are not 3 (or 1) or leave bytes over;
- a count is above the substream's full count (Layout, above: 256 M luma, 128 M chroma; 0 of the share's 12,292,440 nonempty substreams pass it, and both reach it exactly); count 0 comes with bits;
- the coder: a unary part above the cap, a negative zero, a `1` run that reaches the segment's end, a set pad bit at the seam, a read past the substream's end;
- **the end test**: 8 or more bits left, a left-over bit that is 1, or the last coded symbol (index count − 1) is 0 (DC-only: the running DC sum at count − 1 is 0).
- W = 1 with three components.

## 11. Reference TIFFs from Microsoft's converter (2026-11-23)

Microsoft's MDI to TIFF File Converter (Sources 4), run as a black box in a Windows VM
(`probes/windows-vm-mdi2tif/`, `PROVENANCE.md`), converted 15 MDI files without an error on 2026-11-23 and
10 more since: all 25 of 9Reg's samples, 233 pages. The TIFFs are in the gitignored `test-media/mdi2tif/`.
Every page's size equals its MDI page's size. Three more files (14 pages, §9) on 2026-11-24, not in the table: 7 colour pages of 34720, 7 of 34718 (G4). What each code comes out as:

| MDI code | Pages | TIFF page |
|---|---|---|
| 34719 (vector) | 55 | RGB 3 × 8 bit, LZW, the MDI's dpi (300) |
| 34720 colour | 129 | RGB 3 × 8 bit, LZW, the MDI's dpi (300 or 400) |
| 34720 grey | 1 | grey 8 bit, LZW, dithered to 16 levels (§10): not an exact key |
| 34718 | 37 | 35 bilevel CCITT G4; **2 RGB LZW**: the pages with marks |
| 4 (CCITT G4) | 11 | bilevel CCITT G4 |

The two 34718 pages that came out RGB are the two that carry tag 37686: the converter draws the marks
(§13) into the page. On a page with marks the key is therefore the picture **and** the marks. On bilevel
pages the converter also adds dither pixels of its own (§12).

Sanity check: `reference-34720-1`'s TIFF page (3307 × 4676, 400 dpi), downscaled to 1240 × 1754,
correlates 0.967 with the 2006 JPEG (mean difference 1.9 of 255), upright.

## 12. Code 34718: BLC, the decoder (2026-11-24)

Bilevel, Photometric 1 (white = 1), one strip per page. Probes and scores: `probes/blc-34718/`. The open points are in its `NOTES.md`. Settled on 27 pages of six files, then tested on 14 other files:

| Bytes | Content |
|---|---|
| 0-13 | constant: `18 00 00 00`, `02 00 00 00`, `00 00 00 ff ff ff` (with 14-19 perhaps two palette entries: working) |
| 14-15 | not read. `00 00` on 62 of the share's 65 pages, `06 00` on 2, `78 0c` on 1 |
| 16-23 | constant: `ff ff ff ff`, `00 00 00 00` |
| 24-25 | `96 00` (150), constant |
| 26-29 | `BLCR` (`BLCT`: the token variant, below) |
| 30-31 | not read. 10 values on 65 pages: `67 2e` 42, `00 00` 6, `3a 00` 5, `06 00` 4 (all 3 `BLCT` among them), `80 7c` 3, and five others once. Independent of 14-15: a page's value there does not give the other |
| 32-35, 36-39 | height, width, LE u32 |
| 40- | the bands, one after another |

A band is 60 rows (the last is shorter), top to bottom, each starting at a byte boundary. Bits are MSB first. First two bits:

| Bits | Band | Status |
|---|---|---|
| `10` then `1` | all white, the rest of the byte zero: `a0` | settled |
| `10` then `0` | all black, by the same sense as the row flags; the rest of the byte zero: `80` | settled: one byte (6 bands on the share); black by the key, see below |
| `01` | 60 bits, row 59 first: 1 = the row is one colour; 60 bits, row 59 first: 1 = the row's first pixel (and so a one-colour row) is white; then coded pixels of the other rows | settled: found by prediction in 1,069 of 1,075 bands |
| `00` | coded pixels of all rows, no flags | settled by the end test: 351 bands of 34 of the samples' pages, 1058 of the share's 62, all ending exactly |
| `11` | not seen in 2,292 bands of the samples and 3,714 of the share's `BLCR` pages; by the two bits' meaning (one colour; has row flags) it contradicts itself: refuse | working |

**Every band ends on a byte boundary; the skipped bits are 0** (no non-zero pad bit in any image of the share, census) and a set one is refused, the bits after `10 w` included. In mode `01` the first-pixel flag of a *coded* row is neither used nor checked:
its pixel 0 is coded like every other; nor are flags of rows a short last band does not have. (Written, measured by the Rust encoder: on all 103 local `BLCR` pages (62 distinct strips) the first-pixel flag of a coded row is its real first pixel, 1 = white, and a short band's missing rows have flags 0; with those, a page coded again in the strip's own band modes has the strip's bands (bytes 40 on) byte for byte, 103 of 103.)

Pixels are coded with the published coder named "BLC" (SOURCES S26): a context of 10 pixels, 3 of row -2 (x-1..x+1), 5 of row -1 (x-2..x+2) and the 2 left pixels. Let P = W rounded up to a multiple of 8 (the padded width). Rows −1 and −2 of a band's first rows are the previous
band's last rows, whatever its mode, pads included; above row 0 of the image, left of column 0 and from column P on every pixel is white, and the pads of columns W .. P − 1 of rows −1 and −2 are real context (inside the image they are read as stored, not as white); a per-context predictor 0..7 (white at 4 or more; +1 on white, -1 on black) starting from 7 7 6 5 5 4 3 3 2 1 0 by the number of black pixels in the
context (counts 0 and 10 not told apart from 6 and 1); and a per-context run counter with k = k' >> 4, k' starting at 16, `0` = 2^k right predictions, `1` and k bits = that many right
predictions and one wrong. k' rises by 3 3 4 5 6 8 (k = 0..5 and up), falls by 0 3 6 6 8 10 12 (k = 0..6 and up) and is clamped to 0..224. Run counters restart at each band; k' and the predictor do not. **A band's last runs:** a `0` word's run may pass the band's end (every one of the 5,272 coded bands of the 103 local `BLCR` pages ends with at least one context in that state, so the converter closes the last runs with `0` words), but a `1` word's wrong guess must come before it: a band that ends with one still waiting is refused `blc-coder` (0 of the 6,209 local bands do, nor any of the 196 bands of the `BLCT` pages' 7 inner images; measured by counting the contexts left at each band's end).
A mode-`01` band has its 120 flag bits even when it has fewer than 60 rows (the last one); only its real rows have pixels. Before anything else: height and width are ≥ 1, and the strip holds at least one byte a band.
A row of coded pixels has the image's
width (odd widths too); after it, up to the next multiple of 8, come pad pixels equal to the row's last pixel (16 and 32 fit as well, no page tells them apart). Pads
are context for later rows and update the predictor of their own context, but read no bit and step no counter. A one-colour row pads in its colour and changes nothing.

Judge: a page's stream must end on exactly its last byte. **34 of 34 `BLCR` test-media pages do** (7 files; with §9's later file 41 of 41 of 8); moving a constant leaves 0 to 33 of them, except the start value for count 0 (6 or 7) and the padding unit (8, 16 or 32).
**Held out, files nobody fitted on: 28 of 28 pages of 12 files.** The share: 62 of 62 (§8).

**The all-black band** is black by the converter's key. `10 0` occurs 6 times, in one file (`sample-mdi-34718+34720-7`, file 268 of the census's list; 7 `BLCR` pages, 401 bands): the last three bands of
two pages, the last band 18 rows. Their **688,896 pixels are all black in the key, none white**, and these two pages differ from it at 8 and 170 pixels in all (dither, below). Control (`probes/blc-34718/allblack.py`): drawn white, each page is off
by 344,448 more. The end test cannot see it: with the bands white both pages still end exactly, since nothing coded lies below them (as with the fill of the samples' 344 `10 1` bands inverted,
27 of 34 pages still do: `onecolour.py`). All 7 pages end exactly. Off the key: 433, 161, 8, 170, 18, 121 and 14,941 pixels a page, 15,483 of 15,852 at even x and y, 89 of them black in the decode only, all on the last page
(its own dither is dense, like the halftone page of NOTES; it ends on its byte).

**`BLCT`, the token variant** (one file, 3 pages). A page is a residue image plus copies of shapes. Every layer is decoded; facts below are exact on all three pages; "one file" is the caveat.

Offsets count from strip byte 24. `BLCR`'s header (bytes 24-39), then:

| From byte 24 | Content |
|---|---|
| 16 | `96 00 06 00` (6: not seen to vary; not used) |
| 20-35 | 16-byte document id, also in `DICT`: a decoder checks they are equal where a mark uses `DICT` (a 0 mark); elsewhere `DICT` is not read |
| 36, 40 | page number (0, 1, 2: the IFD's place in the file, from 0; not read); 0 (checked) |
| 44, 48.. | 5, then five u32 offsets of the sections: the first is 68, they increase and are < the strip's end; a section ends where the next starts, the last at the strip's end. Their order is `BITV PTRS RESI PAGE POSI` (3 of 3); another is refused. A section is four letters, u32 length (of what follows; `BITV`'s length leaves out its u32 N), content |

| Section | Content |
|---|---|
| `BITV` | u32 N (≥ 1), ⌈N / 8⌉ bytes (exactly the section's rest; spare bits 0, checked): N bits MSB first, one per mark in drawing order: 1 = a shape of this page's `PAGE`; 0 = a shape of the document's `DICT` |
| `PTRS` | u32 count of 0 bits, u8 flag (0 or 1, else refused); flag 1 only: u32 count of 1 bits. Then zlib blocks (u32 raw size, u32 packed size, data) to the section's end: exactly 1 + flag of them (3 of 3). Block 1: the `DICT` index of each 0 mark. Block 2 (flag 1 only): the `PAGE` index of each 1 mark; with flag 0 they are 0, 1, 2 .. in order. An index is one byte below 255; 255, then a big-endian u16, is 255 + that (settled for block 2, which uses each of its 300 shapes; block 1: working) |
| `RESI` | `96 00 BLCR`, 2 unused bytes, height, width, bands: the page-size image (height and width are the page's, 3 of 3: checked) of all black that is not a shape. Its 2.93 M black pixels are all black in the key, none extra |
| `PAGE` | u8 1, then the same: an atlas, the shapes side by side from the top row. The last row holds one black pixel at the last column of each shape (a column that is otherwise blank); a shape is the columns between markers, its height up to its last black row (the marker row not counted) |
| `POSI` | u16 x, u16 y; u32 N; u32 L (check 1 ≤ L ≤ N before L − 1 is formed); u32 N (both N are `BITV`'s); ⌈N / 8⌉ bytes of line bits, spare ones 0 (checked): N line bits MSB first, 1 = the mark starts a new line (L ones, the first bit is 1); then four `BPGR` streams one after another, of N, N, L - 1, L - 1 values: gaps, bottoms, line x, line y (below) |

**Positions.** Marks are in `BITV` order; a line is the marks from a line bit 1 up to the next. Take X = header x and Y = header y for line 0; at the start of line l (l = 1, 2, ..) X = line x [l - 1], an absolute column, and Y = Y + line y [l - 1].
For mark k: left = X + gap [k] at a line start (gap is 0 at all 488), else left of mark k - 1 + width of its shape + gap [k]; **bottom row** = Y + bottom [k] (line starts too). The shape's box (width and height from its atlas) has that left column and that
last row; its black pixels are or-ed onto the residue. Gaps, bottoms and line steps are signed.
All positions are i64 (a value is below 2^16, so sums of 10^6 of them stay below 2^37), and mark k's box is checked to lie inside the page before mark k + 1 is placed: left ≥ 0, left + width ≤ W, bottom − height + 1 ≥ 0, bottom < H.

**Atlases** (`PAGE` and `DICT`): height ≥ 2, width ≥ 1. Every column after the last marker, a shape of no columns, a shape with no black row, and a marker column that is black above the last row are refused: 0 of each among the 925 + 242 shapes seen
(300, 300 and 325 in the `PAGE`s, 6130 to 9998 columns by 84 or 94 rows; 242 in `DICT`, 3866 by 67).

**A `BPGR` stream**: u16 20 (its header's size), u16 110, `BPGR`, u32 2, u32 B, u32 n, then data: a byte equal to B, then bits, MSB first. The next stream starts at the next byte (there is no length: it ends where its bits do).
It holds n signed integers as magnitude bit planes, B planes (B is the bit length of the largest magnitude, 12 of 12 streams; B = 0, not seen, is read by the same rule: no plane, every value 0, and the byte equal to B is there: working. A stream of zeros only, or of no values, as a page of one line has two, would have it), the top one first (a published scheme, SOURCES S13, with its own constants):

1. Refinement: one raw bit for each value already non-zero, in order (the value's next magnitude bit).
2. First significance, over the values still zero, in order, as runs. A counter c starts at 8 **in every plane**; k = c >> 2 (c never falls below 0).
   `0`: the next 2^k of them stay zero (it may run past the last one); c += 3 if k > 0, else 2. `1`: a sign bit (1 = negative), then k bits r (MSB first): r stay zero and the next becomes 1 (magnitude) with that sign; c -= 5 if k > 0, else unchanged.
   No bit is read once all the zero values of the plane are dealt with (none at all when there are none).
3. Skip to the next byte boundary; the skipped bits are 0 (12 of 12 streams; a set one is refused). Nothing is skipped between 1 and 2.

**Judge:** all 12 streams (4 a page) end on their last byte, 47 of 53 known top-plane values picked these constants out of 158,144 settings, and moving any of them, the order, the sign's place, the pad or the reset leaves 0 to 4 of 12 (a cap on k of 8 or more is not told apart from none:
a decoder caps it only to stay inside its integers). Drawn pages against the key: 25, 393 and 476 wrong pixels of 15.5 M each, 876 of 894 the converter's own at even x and y, 16 other single pixels black in the key only, 2 black in the decode only (all like the `BLCR` pages').
Controls one pixel or one rule off: 30,000 to 380,000.

**`DICT`, the document's shape table**: in tag 37680 of the first page, a compound file (OLE2, §15): its **one** stream whose content starts `96 00 44 49 43 54` (by content, not by name; exactly one in 61 of 61 sample files, always the stream `prop2`; none or two is refused). In 60 of the 61 it is 35 bytes, an empty
table with an id of zeros; only a file with a `BLCT` page that has a 0 mark needs it, and there the whole table has at least 36 + 16 bytes. From its start: 6, 2 bytes unused; 8, 16-byte id; 24 u32 32; 28 u32 length (from 32; the size of the stream less 32 on 509 of 509 local `DICT`s: 507 empty, 2 whole, which are one file twice);
32 u16 (3 in the file seen, 0 on 507 of 507 empty ones: meaning open); 34 u8, 1 = an image follows, 0 = none (0 on 507 of 507 empty ones, which end there at 35 bytes); 35 u8 0 (2 of 2, checked); 36 a BLC image as in `PAGE`: 242 shapes. All three `BLCR` images of a page and `DICT` end exactly on their last byte. (Read by the Rust decoder: the length is the stream's size less 32, checked; the u16 at 32 is not. Byte 16's `96 00` of a page is checked, its 6 not. Its 6 local pages, 3 distinct, draw what `blct_draw.py` draws, 0 pixels apart.)

A decoder reports an error, never guesses, when: a section's length does not fit its offsets, the ids differ (a page with a 0 mark), the counts of `BITV`'s ones and zeros differ from `PTRS`, an index is past its atlas's shapes, a pad or spare bit is set, an atlas breaks the rules above, a header field or the section order differs, a zlib block
does not give its raw size or leaves bytes over, a BLC image does not end on its last byte or has a band that ends with a `1` word's wrong guess still to come, a mark's box leaves the page, `POSI`'s N differs from `BITV`'s, its L from the line bits' ones or the first line bit is 0, a `BPGR` count is not N or L - 1, its B (5 to 13 seen; 0 to 16 are read, above 16 is our cap: working) differs from the data's first byte, a run's `1` word points past the last zero value, its bits run out or its data is not all used, or the 5 / 1 / 20 / 110 / 2 constants or the flag are others: a form we have not seen is refused with its value named, not read as if known (working: our reading of "not seen").

The converter's output adds black pixels (even x and y only; position mod 4 and the 5 x 5 pattern explain all 368 tested): its own drawing, not in the stream, so the decode is compared
with the key except there. Two RGB pages hold drawn marks (§13).

## 13. Marks (tag 37686)

Drawn annotations: ink strokes (highlighter, pen), text notes, pictures. Probes, controls and what was tried:
`probes/marks/` (`NOTES.md`). Counts of "the share" are over all 448 files (2026-11-24; `census.py`, `text.py`, `xmlshape.py`, `share.py`): **72 pages in 16 files** carry marks (45 of 34720, 2 of 34718, 25 of 34719 in 6 files), 1589 nodes: 1519 strokes, 69 text
notes, 1 picture. The marks of vector pages are keyed in §3.6. No other place in a file holds marks: no byte of 20 samples is unexplained.
Lengths of ink are in HIMETRIC (1/100 mm); boxes are in units of 1/1000 inch.

**13.1 Container** (72 of 72 pages). The tag's value (type UNDEFINED, at most one per page): LE u32 `2`, u32 unpacked size, u32 `1`, u32 `ffffffff`, u32 `0`; then one
zlib stream that inflates to exactly that size: an OLE2 compound file (§15) with one stream, `InkStream`:

| Bytes | Content |
|---|---|
| 0-7 | `00 40 00 00 00 00 00 50` |
| 8-15 | a FILETIME; not read |
| 16-23 | `01 20 01 00`, `78 56 34 12` |
| 24-27 | u32 length of the XML |
| 28- | the XML, then `00 00 00 ff ff` and the end |

**13.2 XML.** Root `InkSegment` (namespace `urn:schemas-microsoft-com:modi:richink`), with `Version` 1, `LanguageID` 1033, `EmusPerHostUnit` 914.4 (one unit = 1/1000 inch),
`SegmentWidth` and `SegmentHeight` (the page, in units), `SegmentLineHeight` 330 and `Content`: one `HostedNode` a mark, **drawn in document order**. In a node, in this order: `BoundingRect` (X, Y, Width,
Height, whole numbers: where it is on the page), optional `ScalarTransform` (`Mat1`..`Mat9`, row order: x' = Mat1 x + Mat3, y' = Mat5 y + Mat6, Mat2, Mat4, Mat7, Mat8 = 0, Mat9 = 1), `Guid`,
`HostedBoundingRect` (the box before the transform), `HostedContent` with one of `InkStroke`, `Text`, `Image`, whose text is `base64:` and unbroken base64.
The kind is that element; `Guid` repeats it ({ABD96A7B-942D-41F2-9402-8B6728324524} ink, {29C4CC4F-5A37-4D53-9FE4-F74731B2D444} text, {A201ECB0-0C0A-4C81-84E4-D82614E2ACBA} picture).
On all 72 pages the XML is ASCII with no declaration, entity, comment or CDATA, and at most 5 elements deep. `BoundingRect` is the transform of `HostedBoundingRect`, to the unit, in every
text and picture node (42 notes with none, 22 with a shift only, 5 that scale, 1 picture scaled both ways). No ink node has a transform (0 of 1519), and neither of its boxes is needed.

**13.3 Ink: one ISF stream** (Ink Serialized Format, S60). `varint`: 7 bits a byte, low bits first, the high bit set on all but the last byte, at most 5 bytes: a u64 below 2^35. **Every varint that is a length is compared with the bytes left in its container, and every count with the bits left, before it is used.** The stream is varint 0 (version), varint length of all that follows, then tags to the end,
each a varint:

| Tag | Content | Use |
|---|---|---|
| 29 | varint n, n bytes | size; skip |
| 3 | varint n, an attribute block of n bytes | the drawing attributes |
| 5 | varint n, n bytes, one a packet property after X and Y | each adds one array to a stroke. `56` (pressure) in all; never drawn |
| 25 | varint n, n bytes (31) | metrics; skip |
| 16 | six LE f32 a b c d e f: x' = a x + c y + e, y' = b x + d y + f | packet units to HIMETRIC; b = c = 0 in all |
| 18 / 21 | f32 a, d / f32 a, d, e, f | the same with the rest 0 |
| 17 / 20 | f32 a (= d) / f32 e, f (a = d = 1) | the same; not seen in the samples |
| 30 | varint n, n bytes | stroke ids; skip |
| 10 | varint n, a stroke of n bytes | below |
| 2 / 9 / 23 / 0 | table of attribute blocks (varint n, then varint length and block, repeated) / varint index of the block / varint index of the transform / varint n, skip | S60's; not seen in the samples |

In all 1519 streams: one attribute block, one transform, one stroke, tag order 29 3 5 25 (16 on 588, 18 on 63, 21 on 868) 30 10 (no 30 in 7). Attribute block: varint tag, varint value, repeated, with 87 a LE u32:
68 colour (COLORREF: red in the low byte; absent = 0, black), 69 width, 70 height, 71 tip (absent = ball, 1 = rectangle), 72 flags, 87 ROP. The kinds seen:

| Kind | Strokes | Colour | Width, height | Tip | Flags | ROP |
|---|---|---|---|---|---|---|
| highlighter | 484 | 65535 (yellow) | 3, 175 | 1 | 20 | 9 |
| pen | 849 / 77 / 109 | 255 (red) / 10040115 (RGB 51, 51, 153) / absent | 15, 15 | absent | 20 | 13 |

A stroke: varint n (points), then the arrays X, Y and one per packet property. An array is one byte `10 iiiiii` (i = 0..7, the table), n codes with no gap, MSB first, then zero bits to the next byte. A code: q ones and a zero, then
bits[q] more bits v. q = 0 is the value 0; else the last bit of v is the sign (1 = negative) and the magnitude is (v >> 1) + base[q], with base[1] = 1 and base[q + 1] = base[q] + 2^(bits[q] − 1).
Values are second differences: value[k] = value[k − 1] + d[k], d[k] = d[k − 1] + code[k], both from 0. Tables (bits[0], bits[1] ..; S61):

| i | bits | base |
|---|---|---|
| 0 | 0 1 2 4 6 8 12 16 24 32 | 0 1 2 4 12 44 172 2220 34988 8423596 |
| 1 | 0 1 1 2 4 8 12 16 24 32 | 0 1 2 3 5 13 141 2189 34957 8423565 |
| 2 | 0 1 1 1 2 4 8 14 22 32 | 0 1 2 3 4 6 14 142 8334 2105486 |
| 3 | 0 2 2 3 5 8 12 16 24 32 | 0 1 3 5 9 25 153 2201 34969 8423577 |
| 4 | 0 3 4 5 8 12 16 24 32 | 0 1 5 13 29 157 2205 34973 8423581 |
| 5 | 0 4 6 8 12 16 24 32 | 0 1 9 41 169 2217 34985 8423593 |
| 6 | 0 6 8 12 16 24 32 | 0 1 33 161 2209 34977 8423585 |
| 7 | 0 7 8 12 16 24 32 | 0 1 65 193 2241 35009 8423617 |

Tables 2 and 3 were found by search before S61 was read, and agree with it; tables 4 to 7 come from S61, and the 944 arrays (of the share's 4557) that use them judge them. Never used: tables 0 and 1, algorithm bytes other than `82`-`87`, and the longest
codes (bits over 14 in table 2, 16 in tables 3 to 7). A point in page pixels is (array X, Y) through the transform, × dpi / 2540 (tags 282 and 283), in double precision: no curve is fitted, no point left out.

**13.4 Highlighter** (tip 1, ROP 9). Tip sides w = max(1, width × dpi / 2540), h = max(1, height × dpi / 2540) pixels. For each point (x, y), whole-pixel edges
left, right = ⌊x ∓ w/2 + 0.5⌋ and top, bottom = ⌊y ∓ h/2 + 0.5 + e⌋, e = 0.0064. For each two successive points (for one point: itself), the convex hull of the corners of the two rectangles, filled: pixel (column c, row r) is in when top ≤ r < bottom of the hull and
L ≤ c < R, L and R the hull's two edges at height r, each rounded up to a whole column. The union of a stroke's hulls, clipped to the page: pixel = pixel AND colour, each channel, once a stroke. e is measured (any value in 0.0062..0.0066 gives the same pixels; 0 costs 932 of them) and its reason is not known. One-pixel w is the only
width seen.

**13.5 Pen** (no tip, ROP 13, flags 20). A ball of diameter d = width × dpi / 2540 along the points, each moved by (0.5, 0.5) pixel. For each two successive points a quadrilateral (p ± d/2 · n, q ± d/2 · n, n the unit normal of pq; none when p = q) and a disc at each point, as the 12-gon of angles 2π i / 12.
Vertices are rounded **up** to 1/16 pixel: ⌈16 v − 10^−9⌉. A polygon covers the samples at x = k/8, y = j/4 of a pixel (8 × 4 a pixel), left and top edges in, right and bottom out, crossings rounded up to 1/16. c = the samples of the stroke's union in a pixel (0..32), alpha = ⌊(510 c + 32) / 64⌋.
Then, per channel and per stroke in order, with r(a) = ⌊(2a + 255) / 510⌋: new = r(colour × alpha) + r(page × (255 − alpha)). Where the formula's alpha is the key's, the compositing is exact: some alpha explains 99.9 to 100% of the pixels of the red and black pages.

**13.6 Text note.** The base64 holds u32 12, u32 fill COLORREF, u32 fill opacity 0..255 (yellow, 65535, at 0 on 54 nodes and 128 on 13; white, 16777215, at 255 on 2), RTF to a zero byte at its end (69 of 69). The converter draws the fill only, over the page at that point: the `BoundingRect` × dpi / 1000,
every edge ⌊v + 0.5⌋, right and bottom out; per channel new = r(colour × opacity) + r(page × (255 − opacity)), r of §13.5 (0 = nothing, 255 = the colour; the opacity is out of 255, so 128 is 50.2%). Keyed at 0, 128 and 255. It draws no text and no border, nor anything for a note's transform:
of the 53 nodes on raster pages, 3 are scaled (1 in width, 2 in height, all of opacity 0), and no pixel of their pages changes outside the picture's box.
**Five of the 69 notes scale** (Mat1, Mat5; box in units): 0.877, 1 (3288 × 542 to 2883 × 542); 1, 1.104 (405 to 447 high); 1, 1.164 (383 to 446); on vector pages 1, 0.459 (1086 to 498) and 0.581, 0.792 (1417 × 250 to 823 × 198), these two of opacity 128.
The fill is `BoundingRect` (already scaled). For the text the bytes decide nothing: laid out in `HostedBoundingRect` or in `BoundingRect` the five give the same lines (Tahoma 9 pt: 1, 3, 3, 3, 3 lines; the widest line fits in either; two of three lines are 453 units high against boxes of 405 and 383 and run past the bottom in either, hosted box 447 and 446). **Rule:** laid out in `HostedBoundingRect`, then the transform, as
the picture's transform does to its content (the one picture, keyed): the letters of the last note are 0.581 as wide and 0.792 as high. Open: no key, as for all note text.
The text is in the file. The RTF of all 69 nodes is one shape: at most three groups deep; control words `rtf1 ansi ansicpg1252 deff0 deflang1031` (68; `deflang1033` on 1) `fonttbl f0 fnil fcharset0 colortbl red0 green0 blue0 generator viewkind4 uc1 pard cf1 f0 fs18 lang1031 lang1033 par` and `\*`; one font, Tahoma, 9 points, black;
81 `par`; 70 `pard` (one node has two); 2 nodes with two `\'hh` bytes (code page 1252); no `\u`, bold, italic, alignment or indent. **The PDF shows it** (ruled by 9Reg, 2026-11-24; spec 0001 §3c): that font, a new line at `par`, wrapped inside `HostedBoundingRect`, then the node's transform. The converter omits it on all 53 of the raster pages (all now keyed; the 16 of vector pages are not), so margins and line height have no key and cannot have one.
The meaning of the RTF words is Microsoft's RTF Specification 1.9.1 (S66; read 2026-11-24; its headings are unnumbered, so a section is named by its heading). What it says of the words seen:
`\rtfN`: opens the file group, N is the major version, "should still be emitted as 1" ("RTF Version"). `\ansi`, `\ansicpgN`: the character set, and the default ANSI code page for converting text, "typically \ansicpg1252 for U.S. Windows" ("Character Set"; its table: `\fcharset0` is code page 1252, ANSI). `\deffN` default font if text comes before any `\fN`, `\deflangN` default language for `\plain` ("Default Fonts and Languages").
`\fonttbl`: the font table group; `\fN` a font, `\fnil` the unknown or default family, `\fcharsetN` the font's character set ("Font Table"). `\colortbl`: the colour table; `\redN \greenN \blueN` are 0..255, an entry ends at `;`, and an omitted first entry makes colour 0 the "auto" colour; `\cfN` indexes it ("Color Table"). `\generator`: `{\*\generator name;}`, the writing program's name ("Generator"). `\viewkindN`: the view mode, 4 = Draft view ("Document Views and Zoom Level"). `\ucN`, `\uN`: "Unicode RTF"; `\uc` default 1, scoped to the group. `\pard`: "Resets to default paragraph properties" ("Paragraph Formatting Properties"). `\cfN`: foreground colour, default 0. `\fsN`: size in half-points, default 24 ("Font (Character) Formatting Properties": 18 is 9 points). `\langN`: the language of a text run ("Font (Character) Formatting Properties"). `\par`: end of paragraph ("Special Characters"). `\*`: the destination that follows is ignored if not understood ("Destinations"). `\'hh`: a byte "based on the specified character set" ("Special Characters").
The words that spec 0001 §3c reads as text or skips: `par line row sect page tab cell emdash endash bullet lquote rquote ldblquote rdblquote emspace enspace` and the symbols `\~` (non-breaking space), `\-` (optional hyphen), `\_` (non-breaking hyphen) are all in "Special Characters", with their meanings; `\{ \} \\` in "Destinations"; a backslash before a line end is `\par` ("Special Characters"); line ends without one are ignored ("Basic Entities"); a control word's name is at most 32 ASCII letters, a parameter a minus and digits, nominally 16-bit and for a few words (`\binN` is one) 32-bit ("Control Word"); `\binN` is N bytes of any value ("Pictures"). The destinations spec 0001 skips are each defined in it: `fonttbl colortbl stylesheet info header headerl headerr headerf footer footerl footerr footerf pict object listtable listoverridetable revtbl rsidtbl generator xmlnstbl themedata colorschememapping latentstyles` and `datastore` (only in its index of control words, "Custom XML Data Properties"). `info` is the document information group: title, author and so on ("Information Group"). The limits of spec 0001 (32 letters kept, 10 digits, depth 64) are its own.

**13.7 Picture.** One seen: `base64:` of a whole JPEG, no header (`ff d8 ff e0`: JFIF, then Exif, `ff d9` last; 506,642 bytes; baseline, 912 × 1216, three components not subsampled; an embedded profile of 3,144 bytes whose name is sRGB; Exif orientation 1, so what another
orientation does is open). The converter draws it after the marks before it, opaque, in `BoundingRect` × dpi / 1000 with every edge ⌊v + 0.5⌋, right and bottom out (box of 438 × 558 pixels, 2.08 and 2.18 source pixels each; 244,403 of its 244,404 pixels differ from the page beneath, and no pixel outside it), from the JPEG's RGB (as decoded,
no colour conversion). **Scaling, where the picture is larger than its box**, is the exact average over each target pixel's area, x first. In one direction, N source pixels to n:

- s = ⌊N × 65536 / n⌋; target pixel q covers [q s, (q + 1) s) in units of 1/65536 source pixel (what is left past n s is not used). F = ⌊2^32 / s⌋.
- A source pixel wholly in q has weight F. One that the edge of q cuts, with o of its 65536 units in q: ⌊o F / 65536⌋ for q, F less that for q + 1.
- Value = (Σ weight × sample + 32768) >> 16. The x direction first, to 8 bits; then y from that. **Weights normalised past a shortfall of 128** (ruled by 9Reg, 2026-12-10): the weights of a target sum to W ≤ 65536 and fall short at large reductions (F is rounded down: white 255 stays 255 to about 100:1 and is 233 at 20,000:1). Where 65536 − W > 128 the value is ⌊(2 Σ weight × sample + W) / (2 W)⌋ instead, in each pass (a uniform value stays exact; 2 Σ + W ≤ 511 × 65536); where 65536 − W ≤ 128 the rule above holds bit for bit (it keeps a uniform v exact while v × (65536 − W) ≤ 32768, so a shortfall of 128 or less is exact for every v ≤ 255). The key picture (912 × 1216 into 438 × 558) has shortfalls of 2 or less, so its 7,991 samples are unchanged; normalising every target changed 3,220 of its 733,212 samples and was rejected. The x pass is done a source row at a time. One u32 sum is kept for each target column on the page and channel (weight sum ≤ 2^16, sample ≤ 255): each x-pass row is added as it is made, a cut row also to the next target row's sum, and a target row is put out at its edge. No source row is kept. An enlarged direction alone takes the nearest sample; the other keeps its average.

**The bar is the decoder the converter uses** (ruled by 9Reg, 2026-12-05): on the key's picture (`sample-marks-6` page 0), decoded by `zune-jpeg` (spec 0001 §9) and scaled by this rule, **7,991 of 733,212 samples are wrong (6,223 too high, 1,768 too low), every one by 1 but one by 2**; 97.06% of the pixels are exact. `zune-jpeg` and Pillow (libjpeg-turbo) decode the picture differently in 28,251 of its 3,326,976 samples, by at most 3. The history: from Pillow's decode the rule gives 99.69% of the pixels exactly, 766 samples wrong, every one by 1, in all three channels alike (355 too high, 411 too low). Others, pixels exact: one rounding at the end 62%, y first 53%, unrounded weights 95%, triangle, box, Hamming, cubic, Lanczos filters of Pillow 2 to 39% (`probes/marks/picture.py`).
An enlarged picture (n > N in a direction) is not seen. `render` takes there, *(Claude's call)*, the nearest sample: source ⌊(2 q + 1) N / (2 n)⌋ for target q in 64-bit integers; the mark is `unkeyed`. A box of n ≤ 0 pixels either way draws nothing (checked
before any division), and only the target pixels on the page are computed (and only the source rows and columns they use).

**What is exact.** Judge: the converter's output on the 7 files `sample-marks-1..7` and `sample-mdi-34718+34720-3` (pages without a mark there have no pixel that differs outside one).

| What | Result |
|---|---|
| Strokes decoded to the byte, every array ending on the next one's algorithm byte, spare bits 0 | 1519 of 1519 on the share (all 72 pages); 617 of 617 strokes (1851 arrays, 61,647 points, 30 pages) of the six sample files, counted again by this section's author (`probes/marks/verify.py`) |
| Stroke outline against the XML box | 809 within 0.5, 696 within 1, 14 within 2 units; none further (1519) |
| Highlighter, 16 pages | 15 exact; 2,129,234 mark px, **5 wrong** (all on sample-marks-4 page 9, counted from 0), survive any e in range |
| Pen, 12 pages (6 pen only, 6 mixed) | **80 to 90% of the pen px exact**: 30,077 px wrong, 806 of them by more than 24 of 255; mean error 1.0 to 1.6 of 255 on the pen-only pages. The rest is mostly one coverage step of 32: our outline is not the converter's, and 1 or 2 steps off means a widened path with joins (untried) |
| Text note fill, opacity 255 | 101,073 px, 0 wrong; opacity 0: 50 notes change no pixel (3 of them scaled) |
| Fill of opacity 128 | 1,031,765 px, 0 wrong (3,095,295 samples; controls: opacity 127 1,468,276 wrong, 129 1,031,790; cut instead of rounded 1,309,771; base 256 873,141) |
| Picture | its box exact; 7,991 of 733,212 samples wrong, all by 1 but one by 2, from `zune-jpeg`'s decode (the bar, 9Reg, 2026-12-05); 766, by 1, from Pillow's (13.7) |
| Text of the 53 notes | drawn by the converter nowhere: in the fills the key is the page's value under 13.6, outside them the page's own pixel |

**13.8 A form not seen is not drawn, and is named** (the page is kept). For the whole tag: another header or size of 37686; a compound file §15 refuses; an `InkStream` with another prefix or tail; **markup** that breaks 13.2's shape: a name, a tag, an attribute's form (double quotes only) or the root's attributes (`xmlns` alone, the namespace) and children, nesting past 64 outside a node, anything after the root, an empty root, a bad byte (not printable ASCII, `&`, `>`) in text or an attribute value outside any node; an attribute value that holds `<` or has no closing quote, anywhere (stopping at `<` keeps a lost quote from swallowing tags); an end tag that does not close the element open at its depth, wherever it is (inside a node past 64 too: names are held to depth 4096, and past that the whole tag is `work`). Where a node starts and ends cannot be known past broken markup, so no node is guessed *(Claude's call: markup faults are the tag's, text faults the node's)*. The root's `Version`, `LanguageID`, `SegmentLineHeight`, `SegmentWidth` and `SegmentHeight` are not read.

For one node: a kind other than the three; a `BoundingRect` or `HostedBoundingRect` number that is not a whole number below 2^31 in size, or a negative width or height; a matrix value that is not a plain decimal number (sign, digits, one point), is not finite or is
over 10^6 in size (seen: factors to 1.165, shifts to 9,681); Mat2, Mat4, Mat7, Mat8 not 0, Mat9 not 1, Mat1 or Mat5 not above 0; `EmusPerHostUnit` not 914.4; a text node whose first u32 is not 12 or whose opacity is over 255; **text or an attribute value** in the node, its own open tag included, that is not printable ASCII or holds `&` or `>` (the quotes still end a value, so the node is skipped to its end and the next is read); nesting past 64 inside the node (`work`, skipped the same way); a `HostedNode` with attributes; base64 that is not strict RFC 4648 (padding, no blanks, unused bits 0) or is empty; an ink node with a `ScalarTransform` (none of 1519 has one) *(Claude's call)*; a fill or stroke colour (COLORREF) whose high byte is not 0 (a palette or system colour, never seen; fault `colour`).

For one stroke (so for its node): an unknown ISF tag or attribute, or a tag twice that is seen once; a packet property other than the one byte 56; an algorithm byte outside `80`-`87`; a prefix longer than the table; an array past the stroke, or bytes left after the last,
or a spare bit set; a value of 2^31 or more; n = 0 points; no attribute block or no transform before the stroke (no default is taken); an index (tag 9, 23) at or past its table; a transform number that is not finite (NaN, infinity), b or c not equal to 0 (−0 equals 0), a or d not above 0;
a point over 2^24 page pixels from 0 in either direction, tested on the double before it is rounded to an integer (seen: 4,227 on the sample pages, at most 4,592 on the share at 400 dpi); tip, ROP, flag, width or height values other than the kinds of 13.3; more points than the stroke's arrays can hold at their shortest code. A stroke with no packet description (tag 5) has X and Y only *(Claude's call: the default ISF takes)*.

**Drawing is bounded by the page:** a box is cut to the page before anything is built or counted; a segment whose hull (or a disc whose box) misses the page is skipped; pixel loops run over the cut box only; a box of no pixels draws nothing. Points are below 2^24, so a pen's
1/16-pixel vertices are below 2^29, a hull's cross products below 2^51 and a polygon's edge products below 2^60: 64-bit integers hold them. Work is counted and capped (spec 0001 §8); seen at most 0.125 × the page's pixels (33 sample pages). Caps on the zlib output, XML, nodes and points are there too;
n is also bounded by the stroke's bits.

## 14. Code 4: CCITT G4

38 pages of the share (8 files, §8), 11 of them in the samples. The strip is ITU-T T.6 (SOURCES S62; two-dimensional
fax coding, "MMR") with nothing before it. No part of it is Microsoft's own.

| Fact | Seen on |
|---|---|
| Tag 262 = 0: a white run is paper, value 0; a black run is ink | 38 of 38 |
| One strip; tag 278 = height | 38 of 38 |
| No tag 266 (FillOrder): bits are MSB first | 38 of 38 |
| No tag 293 (T6Options): no uncompressed mode | 38 of 38 |
| 258 = 1, 277 = 1, 254 = 0; no 284, no 317 | 38 of 38 |
| 300/1 dpi both ways, 296 = 2 | 38 of 38 |
| Width × height 3507 × 2480 (22 pages), 2480 × 3507 (14), 2428 × 3469 (1), 2550 × 3300 (1); a row is decoded to exactly the width | 38 of 38 |
| Codes in use: 104 white and 80 black run codes; 2560 make-up 234 times; at most 2 make-up codes a run | 38 |
| **Decoded** (110,427 rows), and coded again by T.6's procedure: the strip, byte for byte (`probes/census/`) | 38 of 38 |
| Strip ends with the end code EOFB (`000000000001` twice), then 0 to 7 bits, all 0, and no whole byte after | 38 of 38 (0 bits on 8, 1 on 4, 2 on 4, 3 on 4, 4 on 5, 5 on 3, 6 on 6, 7 on 4) |
| Strip length even or odd (no padding to a word) | 11 of 11 |

Of T.6, for a page wider than a fax: a run is any number of make-up codes and then one terminating code (2560 may repeat), and the first row's reference line is white.

Against §11's key (11 pages, 95,670,960 px): 127,440 differ, and all are the converter's drawing, a 4 × 4 ordered threshold of a smoothed page (123,821 key black at even x and y, 3,532 black elsewhere, 87 key white); none
of these pages has a mark, and each, coded again, gives its strip (`probes/census/README.md`). The refusals below meet 0 of 38 pages.

**A decoder refuses** a page when (the tags 258, 262, 277, 278: as §5's row "any", in every kind alike): tag 262 is not 0; tag 266 is present and not 1; tag 293 is present and
not 0; 258 or 277 is not 1; tag 278 is under the height; a code word is not in T.6's tables, or is the
extension code (uncompressed mode); a changing element passes the width or goes backwards; the data runs
out before the last row; what follows the last row is not EOFB and then under 8 zero bits.

**Some codings T.6's coder never makes are refused too** *(Claude's call: a form never seen is refused, §5)*. Readers disagree on the first: T.6's definition by pixels and libtiff give different rows (2026-11-25, a made-up 5 × 2 page).
All are `g4-coder`: a run of 0 pixels other than the white run of 0 at the start of a row (the row begins black) and, in either colour, a horizontal mode's second run of 0 after a first run that ends at the width;
a vertical mode whose a1 is right of b2 (T.6 codes a pass there); a pass mode whose b2 is the width. None is in the 38 pages, nor in any of the samples' 11: the coder of T.6's procedure gives each strip byte for byte, and it makes none.
Three more that it never makes are still **read, with the right pixels** (open, STATE): a horizontal mode where a vertical one is owed, a horizontal mode where a pass is owed, and a make-up code after one under 2560.
So a flipped bit can leave the same pixels (181 of 19,252,336 flips of made-up strips), where 0001 §10.2 says it is refused or changes them.

## 15. Compound files (OLE2) in tags 37680 and 37686

From `[MS-CFB]` (S63), checked on the 94 compound files of `test-media/`: 61 of tag 37680 and 33 inflated ones of tag 37686. "Seen" is all 94 unless it says otherwise. A compound file is a small file system: sectors
of one size, a table (FAT) that chains them, a directory of 128-byte entries, and a second, finer table (mini FAT, 64-byte sectors) for streams under 4096 bytes. All numbers little-endian. `len` = the file's bytes.

**Header** (512 bytes; `len` ≥ 1536 first: header, FAT and directory):

| Offset | Field | Accepted (seen) |
|---|---|---|
| 0 | signature | `D0 CF 11 E0 A1 B1 1A E1` |
| 8, 34 | 16 and 6 bytes | not read (zeros) |
| 24 | u16 minor version | not read (0x3e) |
| 26, 30 | u16 major version, sector shift | 3 and 9: sector size s = 512. S63's version 4 (shift 12, 4096 bytes) was never seen: refused |
| 28 | u16 | 0xfffe |
| 32 | u16 mini sector shift | 6 |
| 40 | u32 directory sectors | not read (0) |
| 44 | u32 F, FAT sectors | 1 ≤ F ≤ 109 (1, 2, 11) |
| 48 | u32 first directory sector | below n |
| 52 | u32 | not read (0) |
| 56 | u32 mini cutoff | 4096 |
| 60, 64 | u32 first mini FAT sector, u32 their number M | M ≤ n; M = 0: no mini FAT (1; seen always a sector and 1) |
| 68, 72 | u32 first DIFAT sector, number of them | 0xfffffffe (end) and 0: no DIFAT sectors. 109 FAT sectors cover 13 952 sectors (7,143,424 bytes), so a larger file needs them: not seen (largest 704,512 bytes), refused (`blct-dict`, or the marks unread) |
| 76 | 109 × u32: the FAT sectors' numbers | the first F are below n and all different; the rest are not read (0xffffffff) |

n = ⌊len / 512⌋ − 1 is the number of whole sectors; sector i is the 512 bytes at (i + 1) × 512, read only when i < n. (`len` is a multiple of 512 on all 94; bytes past the last whole sector are never read.)

**FAT:** the F sectors, in the order of the list, as one array of 128 F u32. Entry i is the next sector after sector i. 0xfffffffe ends a chain; 0xfffffffd (FAT) and 0xffffffff (free), or any number ≥ n or ≥ 128 F, met while following a chain is a fault.

**Following a chain** (from a start sector, through the FAT, or the mini FAT with its own bound): keep a visited bit for each sector of *the whole file*, shared by every chain that is read, the FAT sectors marked too. A sector that is visited twice is a fault: this ends cycles and refuses cross-links
(0 of 94 have any). So all chains together read each sector once, at most `len` bytes. A mini chain has its own visited bits, one a mini sector. A chain is followed to its end, and its length is compared with the size it must hold **before** data is copied: a stream of size z has exactly ⌈z / 512⌉ sectors, or ⌈z / 64⌉ mini sectors
(509 of 509 streams); another length is a fault. A stream of size 0 has no chain, and its start is not read.

**Directory:** the chain from the header's first directory sector (1 to 4 sectors seen, 4 entries a sector); at most 1024 entries (14 seen). Entry: 64 bytes name (UTF-16), u16 name length in bytes, with its zero, at 64 (even, 2 to 64; of types 1, 2 and 5 only), u8 type at 66 (0 free, 1 storage, 2 stream, 5 root; else a fault), u32 left sibling 68,
u32 right sibling 72, u32 child 76, u32 start 116, u32 size 120; u32 at 124 (size's upper half: 0 seen, S63 says to ignore it in version 3) not read. Entry 0 is type 5 and no other is; its start and size are the **mini stream**'s (size a multiple of 64, 0 when there is none: 21 of 33 in tag 37686). Its chain holds at least ⌈size / 512⌉ sectors;
a mini sector k is bytes 64 k .. 64 k + 63 of it, read only when 64 k + 64 ≤ its size. The colour, ids, times and class ids are not read.

**Which streams:** the tree of siblings is not needed: every entry of type 2 is a stream, and a stream of size below 4096 is in the mini stream (its chain is in the mini FAT, the M-sector chain from the header, whose length must be M), else in the FAT. Read from `37680` only the stream wanted: the one entry whose content starts `96 00 44 49 43 54` (`DICT`, §12): look at the first 6 bytes of each stream
(its start sector or mini sector only, no visited bit set; a stream under 6 bytes is not it, and a start out of bounds is a fault), and read the whole of exactly one; none or two is refused. From `37686`: the one type-2 entry named `InkStream` (20 bytes of name with its zero); it is the only stream in 33 of 33. The name is compared byte for byte, upper and lower case as written; another entry of type 2 is not a fault.

**Bounds, next to each read:** `len` ≤ 7 MiB (the 109 FAT sectors reach 7,143,936 bytes); the FAT arrays at most 109 sectors; the mini FAT at most M sectors and its chain is through the FAT's bits; a stream's size ≤ the sum of its chain's bytes ≤ `len` before it is copied; streams seen to 4033 bytes in 37680 and 696,387 in 37686; depth of storages
to 3 (not followed). Sector arithmetic is in u64.

**Refused** (for `DICT`: `blct-dict`; for `InkStream`: the marks are unread and named): everything above called a fault; `len` under the header's need; a signature or field of the table that differs; a stream whose chain is wrong; more than 1024 entries. S63 says a chain ends on 0xfffffffe and may not share a sector or loop, and that
the sector count must match the size; those are the checks.

## Sources

The list, with links, dates and hashes, is [`SOURCES.md`](SOURCES.md). A number cited here, as
`[n]` or "Sources n", is its row Sn: [1]–[10] are S1–S10, T.832 is S11, the PTC forum thread S12, the
RLGR patents S13, S14 and S16, and [MS-CFB] S63 (§15).
