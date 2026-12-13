# probes/vector-text

Question: 53,472 text records on 716 pages use codes F020 to F0FF of fonts no machine has; what letters, what glyphs? **The fonts are in tag 37680, the letters are mirrored.**
Counts only are printed: no text, face, path, pixel. CACHE is the pickle of `../vector-decode/pages.py` (scratchpad only). Proposed spec text: `SPEC-TEXT.md`.

| File | What |
|---|---|
| `txt.py` | the reader: text records with their font |
| `survey.py`, `codes.py CACHE LIST` | LOGFONT fields; code statistics per file: the commonest codes are F0BB and then AC, B1, B2, BF, B7 (e, t, o, n, a, i under 0x120 - c) |
| `ocr.py`, `rule.py CACHE LIST [OUT]` | 37679 on every page; the code-to-letter table aligned against its letters, four rules compared (mirror 0.96 median, xor DE 0.73, ASCII 0.003) |
| `absence.py CACHE LIST` | every byte accounted for, every stream and unused EMF byte searched, 256 masks |
| `fonts.py LIST` | the font stream of tag 37680 |
| `match.py`, `glyphs.py CACHE LIST` | records to fonts, codes to outlines, advances to Dx |
| `shape.py CACHE LIST` | the letter by outline, against 14 standard fonts; `encoding.py` the high bytes; `lang.py` letter pairs |
| `ink.py`, `symbols.py`, `plain.py CACHE VECTORLIST ALLLIST KEYDIR SAMPLEDIR` | the converter's TIFF against embedded outlines, symbol fonts, and local fonts |
| `gindex.py`, `classes.py`, `summary.py` | glyph indices, the other classes, pages by what they need |
| `filemap.py` | file numbers of the 49 files (28 charset 1, 21 charset 2) |

## How the fonts were missed, and found

The first search looked for sfnt tags in raw bytes. They are in a zlib stream inside one OLE2 stream of tag 37680, masked with 0x50 (Embedded OpenType, S70).
`absence.py`: 25,255,508 bytes of the 28 files are all accounted for (1132 gap bytes, all zero, none over 1 byte; nothing after the last range; nothing after EOF;
SETLINKEDUFIS all zero with count 0; no FORCEUFIMAPPING, COMMENT or ESCAPE record on these pages). The 37680 streams are the only place with font tables.

## Open

- LOGFONT width not 0 on 908 embedded-font records (32 pages): w is rounded to a pixel; 753 of 782 testable records stretch under 12 % from w / xAvgCharWidth; of the 29 stretched more, Dx is closer to the unstretched advance in 20, to w in 9.
- Dx and the font's advance: equal within 1 unit for 85 % of codes (1.25 M); the rest is tracking and justification: use Dx.
- 1.2 % of keyed glyphs overlap under 0.3 (clipping, overprint, or rules crossing a letter: not looked at).
- The direction of rotated pages is the decode branch's question: those pages were left out of `ink.py`.
- Symbol font (63 records, 6 pages): 19 codes, not keyed. Converter keys for 88, 226, 350 do not exist: judged by bytes.
- `lang.py` and `shape.py` draw from local fonts (fontTools, Pillow, numpy in a venv).
- Encoding of high bytes (12 cp1252 codes where Mac Roman would differ, 8 undecided): the font's own rule is inferred.
