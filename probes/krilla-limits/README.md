# krilla-limits probe (throwaway)

Question: which inputs make krilla 0.8.2 (validator A2_U) return an error or panic, and what must mdi-convert check first?
Run: `sh probes/krilla-limits/run.sh` (headless, Docker; results in `out/`, gitignored). Made-up data only.
Files: `src/main.rs` (cases, fonts, fuzz, coordinates, cost), `fonts.py` (test fonts), `krilla-0.8.2.patch` (the patch tried).
krilla 0.8.2, subsetter 0.2.6, skrifa 0.42.1, rust 1.98.1, veraPDF (`verapdf/cli:latest`, `--flavour 2u`), poppler of Debian bookworm.
Marks: **run** (measured here), **read** (in krilla's source), **inferred**.

## What 0001 should say
- **A panic inside krilla between a push and its pop aborts the process** (exit 134: `Surface`'s Drop asserts during unwinding, surface.rs:622-624); `catch_unwind` cannot catch it, and an early `?` with a push open panics too. Coordinates and fonts are therefore checked **before** krilla, and our own code never returns between push and pop. (run)
- **Missing glyph:** never glyph 0 in a run, in any fill or opacity. Draw a box as a path and, for the text, a glyph of the **blank font** (below) mapped to the character. An opacity-0 `?` glyph mapped to it also passes. `draw_glyphs(outlined = true)` with glyph 0 passes but carries no text. A font whose PostScript name is `LastResort` is refused like glyph 0: treat as not found. (run)
- **Unicode of a glyph:** never empty; U+0000, U+FEFF, U+FFFE become U+FFFD; lone surrogates become U+FFFD when UTF-16 is decoded (a Rust `str` cannot hold one). krilla and veraPDF accept the rest, U+FFFF, controls and private use included; *Claude's call:* controls below U+0020 and U+FFFF, U+nFFFE/F also become U+FFFD. U+F000..F0FF pass 2u, and `pdftotext` returns them. (run) This also covers the second mapping of a glyph: krilla writes that as `/ActualText` and does **not** check it. (run)
- **q depth:** at most 27 clips in force in one content stream, the drawing itself being the 28th. Transforms, blend modes and opacity are not counted (they cost no nested q). `push_isolated`, opacity groups and masks start a new stream with its own 28. Rectangles are intersected by arithmetic; a union is one path. With the patch's `push_clip_paths` any number of paths is one q (40 run). (run)
- **Coordinates:** after all transforms every coordinate, size, pen width and matrix entry is finite and |v| <= 1,000,000 pt; anything under 1e-6 (not 0) is written as 0, and a size or scale that becomes 0 draws nothing. The **product** of nested matrices is checked, not each. Past it the record is unsupported. 1e6 passed krilla and veraPDF in every form but two nested scales of 1e6; 1e12 up and 1e-38 down fail veraPDF (6.1.13-1, 6.1.13-5), a non-finite result aborts. (run)
- **Text run:** cut at 16,383 glyphs (32,767 bytes a string); PDF title and other info strings shorter than 32,767 bytes and without U+0000, U+FEFF, U+FFFE, U+FFFF (a title of U+FEFF, U+FFFE, U+FFFF passed krilla and **failed veraPDF**). (run) Objects at most 8,388,607 (read, serialize.rs:944).
- **A font is used only if it passes both** (else "not found", next in the order; report it): **(1) our own sfnt checks** (`strict()` in main.rs, 35 lines): every table inside the file, no tag twice; head, hhea, maxp, hmtx there; 16 <= unitsPerEm <= 16384; numGlyphs >= 2; 1 <= numberOfHMetrics <= numGlyphs and hmtx long enough; loca format 0 or 1, ascending, inside glyf; OS/2 fsType & 0xF is not 2; the glyph ids used are 1..numGlyphs-1; and (inferred) at most 64 components and depth 8 for a composite, PostScript name (name ID 6) not `LastResort` and its first 109 bytes cut at a character; **(2) the proof:** all its glyphs drawn into a throw-away `Document` and finished, under `catch_unwind`. (1) and (2) together left 0 krilla failures of 16,000 mutated fonts. (run)
- TrueType only for `--font-dir`/system fonts is the safe choice: of mutated fonts that pass (1), `strict()` alone (the sample was not put through the proof), 516 of 516 TrueType and 494 of 500 CFF PDFs pass veraPDF. (run)
- **Layer text:** patch (text mode 3, 10 lines), or without a patch the **blank font**: a font of empty glyphs generated at run time, one glyph a distinct character, drawn in ordinary fill mode. No ink, exact boxes, exact text, veraPDF pass, no transparency. Recommended, as it also serves the missing glyph. (run)
- **Stencils:** krilla's own way (8-bit soft mask) is valid; the patch's 1-bit `/ImageMask` is valid and 5.5 times smaller. `/Matte` is valid but not needed: un-premultiplying loses nothing (below). (run; arithmetic)
- **`finish` returning an error is a bug**, exit 1, no PDF; not a refusal code. (recommendation)

## 1. Missing glyph (`run n_*`)
| Input | krilla | veraPDF | pdftotext of `AB?CD` |
|---|---|---|---|
| glyph 0 in fill, or opacity 0 | `ContainsNotDefGlyph` at finish | fails 6.2.11.8-1 (validation switched off) | the letter is lost |
| glyph 0 with `outlined` | ok | pass | `ABCD` |
| box + space glyph mapped to the character | ok | pass | right, also with ordinary spaces (the second mapping is `/ActualText`; a viewer that ignores it reads a wrong character for every later space if the mapped one came first) |
| box + opacity-0 `?` mapped to U+4E2D, U+FFFD, U+F08C | ok | pass | the mapped character |
| box + blank font's glyph | ok | pass | the mapped character |
| left out | ok | pass | `ABCD` |

## 2. Unicode (`run u_*`)
krilla refuses U+0000, U+FEFF, U+FFFE (`InvalidCodepointMapping`) and an empty range (`NoCodepointMapping`); veraPDF agrees (6.2.11.7.2-1 and -2). All others of 26 pass both (0001, 0009, 000A, 001F, 007F, 00AD, 2028, E000, F000, F041, F0FF, FDD0, FFFD, FFFF, 1FFFE, 10FFFD, 10FFFF, ...). pdftotext gives FFFD for FDD0, FFFF and 1FFFE, nothing for 0009 and 000A.
A glyph's **second** text goes to `/ActualText`: U+0000, U+FEFF and empty then pass krilla and veraPDF, and pdftotext drops 0000. Cut text only at characters: ranges inside one panic (read).

## 3. q nesting (`run q_*`)
27 clips + a drawing pass; 28 without a drawing pass; 28 + a drawing (path, image, inside a transform), and 29, are `TooHighQNestingLevel`; veraPDF refuses exactly the same 11 (6.1.13-8). 60 transforms, 60 blend modes, 60 opacity groups: ok. 20 clips, isolated, 20 clips; and 27 x 3 streams; and a mask of 27 in 27: krilla and veraPDF pass (each stream counts alone). 1000 rectangles as one clip path: pass.
Balance: a missing pop panics at the surface's end (surface.rs:623), an extra pop panics (surface.rs:500), an early return with a push open panics.

## 4. Fonts (`font`, `fuzz`)
| Font | Result |
|---|---|
| fsType 0002, 0102, 0202 | `RestrictedLicense` at finish |
| fsType 0004, 0006, 0008, 0100 (no subsetting), 0200 (bitmap only) | ok, veraPDF pass: krilla does not look at 0100 and 0200 |
| empty, text, no head | `Font::new` gives None |
| glyf there, no loca; a glyph id past loca | `Font` error at finish |
| no maxp; no hhea; no hmtx | **krilla ok, veraPDF fails** (6.2.11.5-1, 6.2.11.4.1-1) |
| no glyf; cut in half; no cmap, post, name, OS/2 | ok, pass (a cut font draws nothing) |
| unitsPerEm 0 | **panic at finish**, cid.rs:345 |
| PostScript name over 109 bytes, not cut at a character | **panic at finish**, cid.rs:430; long ASCII ok |
| PostScript name `LastResort` | `ContainsNotDefGlyph` |
| composite of itself, of each other, 24 levels of two | ok, pass (skrifa stops at its depth) |
| composite of 40 a level, 9 levels | **does not end in 120 s** (at finish or draw: not separated) |
| CFF, CFF2 (Cantarell), variable TrueType, .ttc 0 and 1 (Liberation, WenQuanYi), colour bitmap (Noto Emoji: Type 3) | ok, pass |
| glyph id 65536 and up | panic at draw, cid.rs:161 |
The 8,000-seed runs were by hand after `run.sh` (`krilla-limits fuzz FONT 8000 DIR`, release, then veraPDF on DIR): `run.sh` itself runs 6,000 of each.
Fuzz (cuts, bytes, table heads, directory; 8,000 seeds each on Liberation Sans and Nimbus Sans CFF; release and, at 6,000 seeds, with overflow checks, the same result): errors at `Font::new` or at finish (subset), one panic site (cid.rs:345), nothing slower than 83 ms. Both checks passed and krilla failed: **0**. The proof alone misses 4 of the failing seventh (inferred: numGlyphs mutated below the glyph used); `strict` alone misses 65 (TrueType) and 319 (CFF), so both are needed.
krilla ok but veraPDF fails (widths 6.2.11.5-1, CIDSet 6.2.11.4.2-2): TrueType 25 sampled, all refused by `strict`; CFF 54 refused, 6 not.

## 5. Invisible text, stencils, /Matte
Text rendering mode 3 is nowhere in stock krilla (read, content.rs:828-838).
| Way | krilla, veraPDF | ink | pdftotext |
|---|---|---|---|
| opacity 0; opacity 0 fill + stroke | ok, pass | 0 | whole word, box |
| clip outside the page; clip of no area | ok, pass | 0 | the same |
| blank font, mode 0 (also under a scale) | ok, pass | 0 | `Hidden中😀`, boxes as asked (80 wide at size 20) |
| patch: mode 3 | ok, pass | not run | `Hidden` |
Blank font: 65,535 glyphs, about 260 KB in memory, subset by krilla; proof 110 ms, 26 MB. A page of 60,000 distinct characters is accepted. Selecting in a viewer: not run (boxes come from font ascent 800, descent -200, advance 500).
Stencil of 5000 x 5000, 1 bpp (made-up pattern): patch 30,963 bytes of PDF, 7.5 MB peak, 23 ms; grey + 8-bit soft mask 169,163 bytes, 29 MB, 113 ms; RGBA 217,353 bytes, 200 MB, 322 ms. All pass. So `from_custom` with a 1-channel image is the way if unpatched, never `from_rgba8`: memory 2 bytes a pixel, not 1/8.
/Matte: patch run, pass. Un-premultiplying instead, u = round(255 p / a): u is off by at most 0.5, so u a / 255 is off by at most 0.5 a / 255 < 0.5 for a < 255 and 0 for a = 255: p comes back exactly when rounded (arithmetic, for p <= a; p > a is out of range both ways and is clamped).

## 6. Coordinates (`geo`, one process a value)
Values nan, inf, 3e38, 1e38, 1e30, 1e19, 1e12, 2^31, 1e9, 2^24+2, 1e6, 16384, 1e-7, 1e-38, 1e-45 in 27 places (`out/geo.txt`).
- Path, rectangle or size with nan/inf: `finish()`/`from_wh` gives None (our `unwrap` would panic). Stroke width nan: panic (pdf-writer assert).
- Transform nan, inf, or a product past about 1e38, with fill, stroke, clip or an image in a group: **abort** (content.rs:366, graphics_state.rs:249). Two nested 1e19 abort.
- Text position, size, advance, dash, pen width: nan and inf pass krilla and are **written** (`NaN`, `inf`): veraPDF fails (text 6.2.2-1 or 6.1.13).
- veraPDF fails for 1e12 and above everywhere, for 1e9 in advances and offsets (x 1000 in TJ), for 1e-38 and 1e-45. 1e9 elsewhere, 1e6, 16384 and 1e-7 pass, but for nested scales of 1e6 (product 1e12).

## 7. Test drawing
200 pages of 60 lines: 201 ms in one document, 342 ms more each in its own, so +1.7 ms a page; it finds glyph, Unicode, q and string errors of that page, but not aborts, and memory is a page's. **Not needed:** with the rules above nothing of A2_U is reachable. The proof per font is: 19 ms (Liberation Sans, 2,620 glyphs), 0.55 s and 77 MB (44,960 glyphs), once a font. The same test belongs in CI: every rule's input through the real writer and veraPDF.

## Patch items for 0001 9 (tried: `krilla-0.8.2.patch`, about 140 added lines with 4 of them probe only)
| Item | Lines | Where | Needed? |
|---|---|---|---|
| images: caller's stream, 1 bit, `/ImageMask` painted in the fill colour | about 80 | image.rs, content.rs, surface.rs, version.rs:86 | 1-bit pages and stencils: yes; predictor and 1-bit non-mask not written yet |
| several clip paths in one q | about 25 | content.rs:360, surface.rs | optional (else 27 clips) |
| text rendering mode 3 | about 12 | content.rs:828, surface.rs | no, with the blank font |
| /Matte | about 14 | image.rs:430 | no |
| cid.rs:345, 430, 161 and content.rs:366, graphics_state.rs:249 as errors, not panics | about 10, not written | | no, with the checks; offer upstream |
| separate Modified date, optional zone | not tried here | metadata.rs | yes (0001 6.2) |

## Sources to add
- crates.io `subsetter` 0.2.6, https://static.crates.io/crates/subsetter/subsetter-0.2.6.crate, read 2026-11-24, SHA-256 `38803281d1c23166c5ebcb455439a5d2afe711cc909cf88af72448c297756ad6`: `glyf.rs`, `lib.rs`: when a subset fails. (krilla is S69: more of its files read: `surface.rs`, `content.rs`, `text/*.rs`, `configure/validate.rs`, `serialize.rs`, `graphics/mask.rs`.)
- crates.io `pdf-writer` 0.15.0, read 2026-11-24 from cargo's copy (SHA not taken): how a number is written (`buf.rs:51-77`), the pen width assert.
- Debian bookworm packages `fonts-cantarell`, `fonts-urw-base35`, `fonts-noto-color-emoji`, `fonts-wqy-zenhei`, `fonts-liberation2`, `python3-fonttools` (test fonts only).

## Not run
Selecting in a viewer (Preview, Acrobat); where the 40-a-level composite hangs, and the 64-component/depth-8 rule; the PostScript-name rule in `strict()`; the 1e6 rule as one end-to-end writer; Type 3 fonts under fuzz; aarch64 macOS (all in Linux containers).

## 6. The share's embedded fonts through 3d (`share-fonts`, counts only)
`sh share.sh FONTDIR COUNT` (Docker, headless; fonts are private and stay out of the repo). `src/share.rs`: the rebuild of 3d, check 1 (every rule named, composite walk with 3d's caps), check 2 (proof, whole PDF kept), one child process a font killed at 30 s, then veraPDF 2u on a sample of 100 and on every "odd" font (rebuilt name fell back to `MdiFont`, was cut or changed, no `OS/2`, `true` sfnt, variable, or a composite glyph).
Run on the 797 fonts of tag 37680 in the 448 files (717 vector pages use an embedded face):

| | |
|---|---|
| fonts in / rebuilt | 797 / 797 |
| failing: rebuild (not TrueType, CFF, no glyf/loca) | 0 |
| failing check 1 (directory, there, head, maxp, hhea/hmtx, loca, OS/2, LastResort, walk: loop, depth, components, points, total, list, id) | 0 for every rule |
| failing check 2 (proof): errors, panics | 0 |
| timeouts, process deaths | 0, 0 |
| PDFs made (all glyphs, A2_U) | 797 |
| veraPDF 2u | sample 100: 100 pass; odd path 796: 796 pass |
| odd path | name cut or changed 653; no name ID 6 / fallback `MdiFont` 143 (no name record at all in 143); no `OS/2`, `true`, variable: 0 |
| composite glyphs | none in any font: max depth 0, components a glyph 0 |
| max points a glyph | 118 (cap 65 535); max components + points in a font 9 481 (cap 20 000 000) |
| max table 50 992 bytes, file 55 268, tables 9 | |
| max time a font | 16 ms; peak memory 4 640 kB |
| pages using a failing font | 0 of 717 |

Gaps in 3d met while writing it: which name ID 6 record is "the font's own" (taken: first of platform 3, else 0, else 1; all records tested for `LastResort`); the order of directory check and rebuild (directory first, on the file); `head`'s checksum with the stored adjustment (kept as is); what ends a composite's list and its flag sizes (read as the TrueType spec); how "depth tested on the way down" meets a memoised glyph (depth is the glyph's own, bottom-up, and recursion stops at level 9); a simple glyph shorter than its 10-byte header counts 0 points; "odd path" (defined above).

## 8. What krilla holds of each object (`held.sh`, a counting allocator: bytes asked for; a piece, bytes)
| Object (N) | held when the pages are done | peak in `finish` | in the PDF |
|---|---|---|---|
| page (10,000) | 2,135 | 2,608 | 311 |
| distinct glyph of 65,534-glyph fonts (655,340) | 175 | 223 (one font) | 6.4 |
| glyph drawn again (4,000,000) | 4.7 | 7.0 | 2.3 |
| path (400,000); with a clip | 19.6; 42 | 31; 66 | 10; 22 |
| picture 2 x 1, no alpha; with alpha (200,000) | 1,445; 1,445 | 1,708; 1,956 | 202; 407 |
| the same picture drawn again; Multiply | 0.1; as a path | | 0.2; as a path |
| distinct opacity | 192 | 342 | 98 |
| tiling pattern | 1,658 | 2,166 | 412 |
| luminosity mask | 3,558 | 4,732 | 945 |
| font (1,000 of 3 glyphs) | 2,130 | 5,678 | 1,451 |
| byte of a picture's or page's deflated stream (100 MB of noise) | 2.0 | 3.1 | 1.0 |

The last row: the chunk's buffer holds the stream exactly, and the next bytes written (`endstream`) double its capacity; the second half is asked for and never touched. `finish` reserves 1.1 x the sum. krilla's `comemo` feature (off by default) would keep every deflated page stream a second time.
