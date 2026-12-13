# pdf-check probe

Question: are the PDFs that `src/pdf/` writes of picture pages PDF/A-2u to veraPDF, and do other programs read
the decoder's pixels, the dates and the creator in them?
Run: `sh probes/pdf-check/run.sh` with a command of its head (headless, Docker). Nothing is written to the repo.
Files: `src/outside.rs` (the programs, and a reader of PNG), `src/made.rs` (made-up files, and wrong ones),
`src/real.rs` (a sample of real files), `Dockerfile` (the program, veraPDF and poppler in one image).
The encoders of made-up strips are the tests' own (`tests/enc`, `tests/common`).
Versions: veraPDF 1.30.4 (`verapdf/cli`, `--flavour 2u`), poppler 25.12.0 (Alpine), rustc 1.98.1.
Without a network veraPDF looks up its host's name for 10 s a run; `--hostname localhost` takes that away.
All below: **run**, 2026-11-25.

## What is asked of each PDF
veraPDF passes it. `pdfimages -png` gives one image a page, its samples by hash equal to the decoder's. `pdfinfo
-rawdates` gives Created, Modified, Creator and the number of pages, and no Title. Poppler gives 1 bit as PNG of
1 bit; what is after a row's last pixel is not compared. It gives grey of 8 bits as RGB: the three are equal at
every pixel, and they are compared as one.

## Made-up files
**42 of 42 good**, 32,886,755 bytes of PDF. Images equal: 323 of 323 `g4`, 19 of 19 `blcr`, 3 of 3 `blct`, 24 of 24
`ptc`, 19 of 19 `ptc-grey`. They are: every kind alone and in one file; widths 24 to 33; all white and all
black; 2550 x 3300; sides of 20,000 pixels; 3 points by 14,400 and 14,400 by 14,400 (100 Mpx); noise that does not
deflate; equal pictures; 300 pages; dates well formed (a leap day, years 1 and 9999) and not; Creator absent, with
XML's signs, of other alphabets, and of 1500 characters (cut at 1000).

## Wrong on purpose
The check is seen to check. veraPDF **fails** a PDF with XMP's part 2 changed to 3, and one without the trailer's
`ID`. It **passes** one with the output intent's `GTS_PDFA1` changed: every colour is ICCBased, so none is needed
(the reason is inferred). One pixel changed in one page: that image is unequal and the other four equal. Another
date looked for: `pdfinfo` disagrees.

## Real files
A sample by turns over the sets of kinds a file has and over both date cases (10 groups), of files up to 250 Mpx;
the PDFs lived in the container's memory. See spec 0001 §6.1 for the numbers.

## Vector pages (`vector N`, `src/vector.rs`), run 2026-11-30
Made-up EMF records through `draw_page` and `Writer::add_vector_page`, one PDF a case, a page of each of the
four turns: **7 of 7 pass** veraPDF. Every shape kind (box, ellipse, polygon, line, Béziers, the null pen's
outline); dashes (flat, round dots, cosmetic x3, an odd count, 17 entries drawn solid); style 6 (box, ellipse, a
box smaller than the pen); 1 and 25 clip pieces under a clip rectangle; a 26th piece (nothing drawn); the most
points a page holds (15 lines of 65,535 points, 9,281,478 bytes). Real files: one PDF of each sampled file's vector
pages, in turns over the 142 local files with vector pages: **40 of 40 pass** (249 pages, 1,198,123 bytes).
The content cap of 64 MiB is not reached by a made-up page: §8's 1,000,000 points a page come first (the
most-points page is about 40 MB by the estimate).

## Marks (`marks`, `src/marks.rs`), run 2026-12-04
Made-up highlighters, pens and note fills (opacity 0, 128, 255 and 200) through `Writer::add_marked_page` (one picture page) and
`Writer::add_marked_vector_page` (two vector pages, turned 0 and 90 degrees), one PDF a case, four cases (highlighters, pens,
fills, all together): **8 of 8 pass** veraPDF (2u). Each PDF must hold its `/Multiply` or `/ca` state, and the left-out
mark (a highlighter colour off the two levels) is counted in the facts.

## Text layer (`textlayer`, `src/textlayer.rs`), run 2026-12-08
Made-up layers (tags 37679 and 37681 of `tests/enc/textlayer.rs`) on 600 x 600 picture pages through
`Writer::add_picture_page`, one PDF a case, four cases (an upright page, the three turns, a word of control
characters only, a word of height 0): **4 of 4 pass** veraPDF (2u). Each word is also found by `pdftotext -bbox`
(poppler 24+ in the image) at its box: 31 of 31 words found, the worst box off 0.000 pt (the tolerance is 0.01).

## Render (`render N`, `src/render.rs`), run 2026-12-11 (mdi-65 S7 piece A)
Each made-up case of the `vector` head (20 cases, a page a turn) and of the `marks` head (6 cases on a noise
picture page, on a paper picture page of the same size, and on two vector pages) is built as a whole MDI file,
converted by `convert` and drawn twice: `pdftoppm -r d` from the PDF, `render` from the MDI, at 72, 150 and 300
dpi. Counted per case and dpi over the area both have: pixels off by more than 32 in a channel, the same with
1 px of leeway (a pixel of either drawing that no pixel of the other within its 3 x 3 matches), the mean
absolute difference, and the pass rule's measure below. `render-shape d` prints, per case and page, the off
pixels at each shift of -1..1, by size of difference, darker or lighter, their box, and the largest runs of
pixels strongly off; `render-crop d case page x0 y0 x1 y1` prints a `vector` case's pixels, both drawings.

**Measured (off > 32, share of the pages' pixels, at 72 / 150 / 300 dpi):** pictures, stencils, pair, ALPHABLEND,
the trio (both), texts (all four cases) and the two nothing-drawn cases at most 0.008 %, mean at most 0.006;
shapes 0.199 / 0.075 / 0.035 %; dashes 0.195 / 0.098 / 0.064 %; style 6 0.245 / 0.085 / 0.008 %; 1 piece
0.281 / 0.116 / 0.017 %; 25 pieces and 12 + 13 pieces 0.525 / 0.157 / 0.037 %; patterns 1.42 / 1.30 / 0.97 %;
most points 29.9 / 32.2 / 7.7 % (mean 32.8 / 20.0 / 9.2). Marks on vector pages 0.11 to 0.40 % at 72, 0.04 to
0.22 % at 150, 0.008 to 0.12 % at 300; on paper: fills 1.26 % at 72 and 0 at 150 and 300, pens 0.56 / 0.27 /
0.22 %, highlighters 1.65 / 1.61 / 0.77 %, pictures 1.45 / 0.36 / 0.17 %, notes with text 11.6 / 5.4 / 3.4 %;
on noise 24 to 65 %. **The wrong case:** 0.213 / 0.087 / 0.045 %, against shapes' own 0.199 / 0.075 / 0.035 %.
Sizes: at 72 dpi poppler's page is 1 px larger on a side (596 against `render`'s round(595.2) = 595); else equal.
Shift (0, 0) is the best of the nine on every case: nothing is misplaced as a whole.

**Why they differ (seen in `render-shape` and pixel crops, 300 dpi):**
- Edges of fills and strokes: anti-aliasing levels differ, by up to about 70 (a 3 px line's edge row 239 against
  196, 160 against 89). 1 px of leeway does not remove them: they are levels, not places.
- Lines under a pixel wide (most points: 1 device px): `render` draws them at their area's coverage (§4.2, a
  Claude's call); poppler draws them darker and wider (rows 255/223, 128/165, 127/89 across one line).
- Patterns at brush origin (3, -2): the PDF's matrix holds 0.71999997 pt (f32), 2.99999988 px at 300 dpi; poppler
  floors it to 2, so its cells sit 1 px left of `render`'s. At origin 0 the two are equal.
- Clip edges: a clip at device y = 20 is a hair under 20 px in the PDF's f32; poppler paints row 19 too.
- A 1-bit picture drawn at its own size: poppler smooths it (greys around every black pixel of the noise page;
  `render` is the decoder's pixels, held by its tests). Its numbers are recorded, not judged.
- Notes' text: poppler's glyphs (FreeType) against skrifa's unhinted outlines, at 6 to 12 px: 3.4 % at 300 dpi.

**The pass rule** (`Diff::passes`, `solid`, `RUN_PER_INCH`). A pixel is *strongly off* when a channel differs by
more than 128 with 1 px of leeway (no pixel of the other drawing's 3 x 3 is within 128 in every channel), from
either side. It is *solid* when it lies in a 2 x 2 block whose four pixels each differ by more than 128 in place,
one of them strongly off. A case passes at d when no page has an 8-connected run of solid pixels longer than d / 5
px (1/5 inch: 14, 30, 60 px) and the sizes differ by at most 1 px. Why it separates: anti-aliasing levels differ by
at most ~70, so they are never strongly off; a line poppler draws darker or wider, a row poppler paints at a clip
or glyph edge, and a 1 px pattern phase leave strips 1 px wide (or, with leeway, nothing), which hold no 2 x 2
block; a thing drawn 2 px from its place leaves a strip 2 px wide along its whole edge, as long as the edge.
Its grain: a line under 2 output px wide moved by 2 px leaves no 2 x 2 block, so it is not seen (recorded below).

**Margins (largest solid run of any page, judged honest cases against the limit against the wrong cases):**

| dpi | honest made-up, worst | real sample, worst | limit | wrong: moved / swapped / highlighters |
|---|---|---|---|---|
| 72 | 6 (marks on vector pages) | 10 | 14 | 110 / 9,659 / 44 |
| 150 | 18 (texts turned 90°) | 6 | 30 | 301 / 41,574 / 224 |
| 300 | 36 (texts turned 90°) | 10 | 60 | 302 / 166,250 / 1,717 |

The honest worst: texts turned 90° on the half turn, where poppler paints a glyph's bar 2 rows thick at the clip
edge and `render` clips it away (`render-crop 300 17 3`: poppler places the glyph on whole rows and keeps the edge
row; the glyph lies past the clip in `render`'s geometry). Marks on vector pages at 72: pens' ends.

**Wrong on purpose** (render draws a file with one fault, poppler the PDF of the file as it is; each must fail at
every dpi): `shapes` with its rectangle moved round(2 x 300 / d) device px (2 output px); `shapes` with its brush's
red and blue swapped; the `highlighters` marks on vector pages drawn as if the page's 300 dpi were 290 (3.4 % from
their place). All 9 fail. **Recorded, not required to fail:** the `pens` marks at 300 / 290 fail at 300 (run 79)
and pass at 72 and 150 (no solid pixel): their lines are 0.4 to 1.7 output px wide there.

**Verdicts (made-up, 2026-12-11):** 32 of 32 judged cases pass at every judged dpi (20 `vector` cases, 6 `marks`
cases on a paper picture page and on vector pages). Recorded, not judged: the noise picture pages at every dpi
(poppler smooths a 1-bit image at its own size; their largest solid runs 0 at 72 and 150, 4 at 300); `patterns` at 72 dpi
(solid run 144: the rectangle's 1-device-px outline, 0.24 px, over cells of 1-device-px stripes; poppler draws the
outline 1 px black, `render` at its coverage, and the stripes beside it differ by sampling; it passes at 150 and
300). Every other difference named above (note text, sub-pixel lines, pattern phase, clip rows) is judged and passes.

**Real sample** (`MDI_TEST_MEDIA=test-media sh probes/pdf-check/run.sh render 30`, 509 files, 2026-12-11, 275 s):
pages by group in the media: vector 1,328, vector marked 25, picture (PTC) marked 76, picture (BLCR) marked 4. The
30 sampled, in turns over the groups: 9 vector, 8 vector marked, 9 PTC marked, 4 BLCR marked; every file made a PDF
and every page-dpi was drawn by both. **0 pages fail at any dpi**; largest solid run 10 / 6 / 10 px at 72 / 150 /
300 (limit 14 / 30 / 60). Off > 32: 6.6 / 4.1 / 2.8 % of pixels (vector pages 3.7 / 1.7 / 0.44 %; marked pages up to
9.9 % at 72, as the made-up notes' text). A failing page would print its sample's file index, page, group and its
largest solid runs (box and the two colours), never a name.
