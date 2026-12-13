# probes/vector-decode

Every record of the 1297 vector pages (137 files) of the share, parsed strictly against `[MS-EMF]` (S64). Proposed spec text: `SPEC-TEXT.md`.
Counts and structure only are printed: no text, face name, path or pixel. The cache holds page content: keep it in a scratchpad.

| File | What |
|---|---|
| `pages.py LIST CACHE` | inflates every vector page: 1297 pages, 158,811,063 bytes, 0 files failed, no byte after the zlib stream |
| `strict.py CACHE OUT.json`, `show.py OUT.json PREFIX...` | the strict parser (size, offsets, counts, enums, live handles, SAVEDC, path brackets) and the parameter census: **0 faults** |
| `rec123.py CACHE PTC.bin`, `ptcend.c` | record 123's head and embedded record; every payload against MDI-FORMAT 10's refusals: **1768 of 1768** |
| `imgcheck.py CACHE` | mask pairs, palette range, alpha, brush patterns, odd source rectangles, scaling, private-use codes |
| `striphdr.py`, `fields45.py`, `imgsizes.py`, `subrect.py` (CACHE) | strip fields 4 and 5 against the tags and header; picture sizes raw and compressed; record 123's partial sources |
| `usecheck.py`, `fontcheck.py` (CACHE LIST) | pattern brush use, the XOR sequence, private-use codes against 37679, font programs in the files |

Two faults were the parser's, not the files': EXTCREATEPEN is 56 + 4 x entries bytes (the C struct's one-element array is counted too; the last 4 bytes are 0
on 13,256 of 13,256), and the tile width of 10 is min(256, W rounded up to a multiple of **32**), not 64 (240 payloads failed the old rule, 0 the new one).

Not done: no drawing was compared with the converter's TIFFs. 55 vector pages have one (sample-mdi-34719-1/-2/-3 and sample-mdi-34719+34720-1). The payloads' pixels were not
decoded, only their entropy streams.
