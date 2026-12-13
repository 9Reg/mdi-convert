# probes/vector-keys

The vector pages against Microsoft's converter (55 pages of files 185, 186, 187, 346 in `mdi2tif/`, 252 pages of 20 files and 46 pages of 9 more (12, 52, 189, 215, 239, 242, 245, 313, 349) in `vm-keys/`), and record 123's pixels.
File numbers are lines of `share-lists/local-all.list`, from 0. Proposed spec text: `SPEC-TEXT.md`. Printed: counts, sizes, scores. Caches hold page content: scratchpad only.

| File | What |
|---|---|
| `rawtw.py LIST` | tile width of the 2113 raster 34720 pages |
| `ptcpix.c` | every record-123 payload to pixels (`ptcfull.h` from `mdi-33/decode-spec`, `rec123.py`'s file as input), built with ASan and UBSan |
| `play.py` | a player of the drawing records, no text (numpy); `opt` holds the variants tried |
| `score.py ALL.pkl TEST-MEDIA PIX.bin [file[:page],...] [-v] [opt=value]` | plays keyed pages, scores each pixel under the record that painted it last; text boxes (record bounds + 12 px) are set aside |
| `rotkey.py`, `rot180.py` | strip field 5 |
| `marks.py` | marks on vector pages (needs `ink.py`, `isf.py` of `probes/marks`) |

Run: `vector-decode/pages.py LIST ALL.pkl`; `vector-decode/rec123.py ALL.pkl PTC.bin`; `ptcpix PTC.bin PIX.bin`; `score.py`. numpy and Pillow in a venv.

Controls: `scale=near|half|zero|corner|m1`, `ctl=flip|mirror|bgr|both` (payload), `r123=top|bottom` (ySrc), `incl=0` (null-pen polygons), `inclall=1` (every polygon), `pol=1`, `px=1`, `py=1`, `pflip=1` (pattern polarity, origin, row order),
`mono=smooth|near|m1|round|ceil` (1 bpp; default mid), `dash=0`, `dw=1`, `dphase=1`, `dthin=1` (dashes), `ab=off|straight|opaque|topdown` (ALPHABLEND), `blt=0` (BITBLT with a bitmap), `skip` (record numbers, from code), `DX=2` (marks).

What a score cannot see: text (masked with a margin, so drawing under text is not scored either), pages of SMALLTEXTOUT (record 108 gives no bounds: its text counts as "never painted" or under the shape below).
`play.py` draws every ROP2 as a copy (the one ROP2 9 polygon is black: the same on this page) and does no HALFTONE reduction. Text under a record that shows what lies below (AND, OR, XOR, PSDPxax) stays out of the score.

Not finished, all in `SPEC-TEXT.md`'s open line: the 180 page (24 p34), 245 p0's filter, pictures that shrink and are not 1 bpp (no key), curves (the converter's flattening), dots and round caps of w2 dashes, the 335 px on 217 p0 to p2 and 231 p0.
File 335's remaining polygon pixels are its note's fill, not a fault. The score lists a null-pen polygon twice (fill and outline): its records and pixels are doubled.
Every keyed page was rescored with the outline rule on (`test-media/veckeys-scores/rerun-mdi37b-*.txt`, gitignored: samples, new9, k24, ka = 69 to 208, kb = 212, 216, 217, 231, kc = 249 to 421).
