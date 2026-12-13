# Proposed spec text (MDI-FORMAT 3 and 4, 0001 3a)

Status words: **measured** = counted on the 1296 listed vector pages (136 files); **keyed** = agrees with Microsoft's converter's TIFFs; **inferred**; **open**.

## MDI-FORMAT 4: the fonts (tag 37680) (measured: 797 fonts, 29 files of 448)

One stream of the compound file, name 5 characters (find it by content: u32 1, u32 1, and u32 24 at offset 12), holds the document's private fonts.

| Offset in the stream | Value |
|---|---|
| 0, 4 | 1, 1 |
| 8 | length of the inflated data |
| 12 | 24 = offset of the first entry |
| 16, 20 | 0xFFFFFFFF, 0 |
| 24 | one zlib stream, to the stream's end |

Inflated: a chain of entries. **Offsets count from the stream's start, so from 24 bytes before the inflated data.**

| u32 of an entry | Value |
|---|---|
| 0 | font length |
| 1 | font offset (entry + 352, 797 of 797) |
| 2 | offset of the next entry = end of this font; the last one's is the end of the inflated data (29 of 29) |
| 3, 4 | offset (entry + 20) and length (332) of an EMR_EXTCREATEFONTINDIRECTW. Its own size field says 368: only 332 bytes are there. LOGFONTW is at +12 |

The font is Embedded OpenType (S70): version 0x00020002, flags 0x10000000 (mask 0x50 on every byte, no MTX compression), size = length, charset 2.
Unmasked it is TrueType: OS/2 cmap glyf head hhea hmtx loca maxp name post; 1000 units per em; cmap (1,0) and (3,0), equal;
post 3.0 (no names); fsType 4. All 181,026 glyphs parse.
**Join by LOGFONT face name** (28 of 28 files): entries of one face differ only in height and hold the same font data. The EOT family name equals the
LOGFONT face on 303 of 797 entries only: do not join by it.

Refuse (text of that face is not drawable) as for any hostile font: entry order, offsets, zlib length, EOT size, sfnt directory.

## MDI-FORMAT 3: private-use text

LOGFONT clip precision 128 (embedded font), charset 1, code F020 to F0FF: the code is looked up in the embedded font's (3,0) cmap.
53,472 of 53,472 records find their font, and every code drawn except F020 (1,092,126) has an outline. **Keyed:** 21,927 glyphs on 111 pages of 11 files,
median overlap with the converter's ink 0.88 (other code of the same font 0.32 to 0.52).

**The letter:** byte b = 0x100 - low byte + 0x20, that is b = 0x120 - (code & 0xFF); F020 is the space. b is the PDF source font's character code.
- 0x21 to 0x7E is ASCII. Checked three ways: 37679's letters (482 pages of 3 files: aligned share median 0.87, page letters shared median 0.96);
  the outline's nearest standard letter (7149 of 7273 pairs); letter-pair statistics (151 faces, 1.23 M of 1.26 M codes).
- 0x80 and above, 6699 codes: Windows-1252, or Mac Roman (dashes, quotes, fi, fl at D0 to D5, DE, DF, C9). **Rule, by font (inferred, fits every face):** Mac Roman if it
  draws any of {C9, D0-D5, DE, DF} and none of 80-9F, else Windows-1252. 11 faces (5528 codes) and 61 faces (1171 codes). By outline: 57 cp1252, 10 Mac, 1 mixed, 4 undecided (8 codes).
  Of the cp1252 ones 12 codes are at A0 to FF where the two encodings differ.
- One face of file 226 (510 codes, 11 distinct, 92 pages) is a symbol font of its own: no outline is a letter. **No Unicode: ActualText none, glyph exact.**

## MDI-FORMAT 4: 37679, corrected

u16 1, u32 length, UTF-8, NUL terminated (1177 of 1177 valid UTF-8; length is 2 short of the body on 2 pages). 119 vector pages have no 37679.

| Content | Pages / files |
|---|---|
| ASCII only | 156 |
| UTF-8, other characters, no private-use | 726 |
| private-use codes only (no letter; the codes of EXTTEXTOUT) | 234 / 25: 186 equal the codes in the same order, the rest share 60 to 99 % |
| private-use and letters (symbol fonts) | 61 / 21 |

It is an independent copy of the text only where it holds letters. On the 234 pages it is not a check (C3 must map it through the letter rule, and then compares
EMF with EMF). Corrects "3 bytes a code on 165 pages of 24 files".

## 0001 3a: the rule per class of text record

| Class | Records, pages | PDF |
|---|---|---|
| Private-use, embedded font | 53,472 / 716 (28 files) | **exact**: embed the font (subset), glyph by code, advance = Dx (never hmtx), text layer = letter rule. A character with no Unicode (the symbol face): private-use in the ToUnicode map is not useful; map none |
| Glyph indices, face embedded (file 88) | 28 / 1 | **exact**: the index is the font's glyph number (420 codes in range, all mapped); letter by the cmap backwards. Letters are plausible (366 of 420 alphanumeric), not keyed: the page has no 37679 |
| Glyph indices, Tahoma (file 350) | 5 / 1 | 297 codes: 286 advances match the local Tahoma, letters match 37679 99 %: letters recoverable through Tahoma's cmap, shapes need Tahoma |
| Symbol charset (2), codes F021 to F0FE, **not mirrored** | 336 / 61 (21 files) | see below |
| SMALLTEXTOUT or EXTTEXTOUT without advances, named font | 13,721 / 141 | advance = the font's **unrounded** advance x size: keyed on 207 lines of one file (10 pages), 207 of 207 within 1 pixel; rounded: 81, hinted: 28 |
| Align 0 (top) | 35,384 / 242 | baseline = y + round(usWinAscent x size / unitsPerEm). Keyed: 1055 glyphs, 905 exact, 145 one pixel lower, the rest within 2. Needs the named font's ascent (or a metric copy's) |
| Other plain text in named fonts | the rest / 461 pages with any of these three classes | letters exact (Unicode codes), advances exact where Dx is there, shapes in the named font or a substitute |

Symbol charset by face, the low byte is the font's own code:

| Face | Records / pages | Codes | Converter's ink | Rule |
|---|---|---|---|---|
| Wingdings | 148 / 21 | 6C, 6E, 8C | Wingdings 6C: overlap 0.93 (56, 5 pages) | draw the symbol: 6C filled circle U+25CF, 6E square U+25A0 (Unicode values **inferred**), 8C **open** |
| Monotype Sorts | 125 / 36 | 6C | Microsoft draws Wingdings 6C: 0.98 (102 records, 30 pages); Zapf Dingbats 0.63 | U+25CF |
| Symbol | 63 / 6 | 19 and the space | only 1 record testable (the others are scaled) | Symbol's code table. **Open** |

## Not exact, plainly (pages of 1296)

| Pages | Text |
|---|---|
| 118 | no text |
| 717 | only embedded fonts: exact shapes, positions from Dx (embedded-font LOGFONT width not 0 on 908 records, 32 pages: stretch 753 of 782 under 12 %, see README; 11 records rotated 180 degrees on 1 page) |
| 461 | named fonts only: 416 use Arial, Times or Courier, 220 other Windows faces, 40 Arial Unicode MS charset 128 (2 files), 65 faces not in our list (6 faces, 1636 records, 7 files): letters and (except 141 pages) advances exact, shapes substitute unless the font is installed |

No page's letters are unreadable. Glyphs without Unicode: 510 codes on 92 of the 717 pages (exact to see, not searchable). One page's letters (5 records, Tahoma) need Tahoma's glyph order.
