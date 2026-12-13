# krilla-patch probe (throwaway)

Question: does `vendor/krilla` (krilla 0.8.2 with `vendor/krilla-0.8.2.patch`, spec 0001 §9) write PDFs that
programs outside krilla accept and read back as they were put in?
Run: `sh probes/krilla-patch/run.sh` (headless, Docker; results in `out/`, gitignored). Made-up data only.
Files: `src/main.rs` (the PDFs, the read-back), `src/memory.rs` (counting allocator), `inside.sh` (steps in the
rust container), `nochunk.py` (the scratch copy for the memory run), `run.sh` (veraPDF containers and the summary).
Its own crate: krilla is `path = "../../vendor/krilla"`, features `raster-images` only, as in the main crate.
Versions: krilla 0.8.2 + patch, rustc 1.98.1 (`rust:1.98.1-bookworm`), veraPDF 1.30.4 (`verapdf/cli:latest`,
`--flavour 2u`), poppler 22.12.0 (Debian bookworm).
Marks: **run** (measured here), **read** (in a source or a PDF's bytes), **inferred**.

## 1. veraPDF, PDF/A-2u (run)
Every PDF is made with krilla's validator `A2_U` on, except the wrong ones. 23 examples, one page each unless said:

| Form | Files |
|---|---|
| `Image::from_encoded`, Rgb8, 13 x 11, PNG row filter 0, 1, 2, 3, 4 on every row; and 0 to 4 in turn | `rgb8_filter0..4`, `rgb8_mixed` |
| Luma8, the same | `luma8_filter0..4`, `luma8_mixed` |
| Luma1 (1 bit), 6 rows, widths 1, 7, 8, 9, 100 | `luma1_w1`, `_w7`, `_w8`, `_w9`, `_w100` |
| `Stencil` 9 x 5, in a solid colour, in a pattern fill (two colours in an 8 pt cell), at opacity 0.5 | `stencil_solid`, `stencil_pattern`, `stencil_opacity` |
| One `Image` on two pages | `shared` |
| Created without zone (2026-11-24 12:00), Modified with zone (2026-11-25 12:00 at -03:30) | `dates` |
| An image of 2500 x 3300 RGB (24.8 MB of samples), filters 0 to 4 in turn | `large` |

**23 of 23 pass** (`out/vera-pdf.txt`).
So that the check is seen to check, two PDFs are wrong on purpose and **both fail**: `validator_off` (krilla's
validator not set: 6.2.4.3-4 and 6.6.4-1) and `xmp_part_3` (a PDF with one byte of its XMP changed, part 2 to 3: 6.6.4-2).
**Not a PDF/A-2 rule:** a created date in Info one second off from the one in XMP (`differs/info_not_xmp.pdf`,
one byte changed) **passes** veraPDF (run). So veraPDF does not hold Info and XMP together, and the zone-less date
is judged by this test only as far as it passes; that Info and XMP say the same is the patch's own test
(`tests/krilla_patch.rs`, `dates`).

## 2. Read back with poppler (run)
`krilla-patch check out`, which uses `pdfimages -png`, `pdftoppm` and `pdfinfo`. **23 of 23 pass.**
- **Images:** every image's samples come back **exactly**. Compared byte for byte, and by an FNV-1a 64-bit hash of the
  samples (a 1-bit pixel counted as a byte, row padding left out), printed in `out/check.txt`, want and got equal in
  all 19 files with images (the two pages of `shared` too). The PNG is decoded by the probe's own code
  (`read_png`: inflate and the five filters), not by a library. Poppler writes a grey image with its grey profile as RGB
  with the grey sample three times: the probe checks that R = G = B and compares one.
- **Objects:** each file has as many `/Subtype/Image` objects as were put in (1; in `shared` one object, listed twice
  by `pdfimages -list`, same object number).
- **Stencils:** `pdftoppm` at 72 and at 216 dpi (whole-number scales 1 and 3; a stencil pixel is 4 pt, so 4 and 12
  device pixels), page of exactly the stencil's size. Each device pixel is the fill colour where the stencil's bit is 1
  and white where it is 0: **0 of 720 and of 6480 pixels off by more than 1, largest difference 0**, in all three files
  (solid, pattern: green and blue in the cell's halves from the page's origin, as asked; opacity 0.5: 50 % of the
  colour on white, to within 1 of (c + 255) / 2). The stencil's top row is at the top.
- **Dates:** the file says `/CreationDate(D:20261124120000)` and `/ModDate(D:20261125120000-03'30)` (read).
  `pdfinfo -isodates`: `CreationDate: 2026-11-24T12:00:00Z`, `ModDate: 2026-11-25T12:00:00-03:30`; plain `pdfinfo`:
  `Tue Nov 24 12:00:00 2026 UTC` and `Wed Nov 25 15:30:00 2026 UTC`. **Poppler shows a date without zone as UTC**
  (it adds the `Z` itself; the file has none, read), and turns the zoned one into UTC without `-isodates`. So `pdfinfo` cannot
  tell a zone-less date from a UTC one; the bytes can (read above).
- `luma1_*`: poppler reads the 1-bit image as DeviceGray with 1 = white, which is what `EncodedFormat::Luma1` says.

## 3. Memory (run)
`krilla-patch memory LABEL 20 10`: 20 pages, each with one image of a random-noise stream of about 10 MB (Luma8,
1000 columns, filter 0, deflated at level 1 by flate2: the stream is as long as its samples), **200,185,326 bytes (190.9
MiB) in all**. A counting allocator (`src/memory.rs`) sums what the program asks for; a reallocation asks for the new block before the old one is given
back, as the default `realloc` does. The 20 streams are the caller's own buffers: made first, counted out as the
base, and kept alive to the end (krilla gets an `Arc` clone), so krilla's share is what is above them. Bytes asked for, not
resident.
The second row is a scratch copy of `vendor/krilla` in which one function of the patch is undone
(`SerializeContext::new_stream_chunk` makes its chunk with `Chunk::with_settings(settings)`, krilla 0.8.2's own call,
instead of room for the stream and 1024 bytes); `nochunk.py` makes it. All other patch hunks stay, so both rows
call `from_encoded`. Every figure is a multiple of the streams' sum (190.9 MiB):

| | Held when the pages are done | Peak while the pages are made | Peak in `finish` | The PDF |
|---|---|---|---|---|
| with the chunk hunk (the patch) | 1.000 (191.0 MiB) | 1.002 | **2.101** (401.0 MiB) | 1.000 |
| without it | 2.000 (381.9 MiB) | 2.050 | **3.100** (591.9 MiB) | 1.000 |

The figures count the streams themselves once. "Beyond the caller's own buffers" is the peak minus 1: **2.101 - 1 =
1.10 times the streams with the patch** (a copy in the chunk, 1.0, held from the page on; then the final buffer at 1.1
times the chunks) and **3.100 - 1 = 2.10 without** (the chunk is 2.0). So **spec 0001 §8's 1 + 1.1 and 2 + 1.1 are as
measured**; the 0.001 over is the objects of 20 pages. The chunk hunk takes one times the streams off the peak
(0.999: 190.8 MiB here); §8's 2,560 MiB is that for streams of 2,560 MiB (inferred: the figures are multiples).

## 4. What this run did not do
- No file of the real kind: made-up data. Not a fuzz of `from_encoded`'s refusals (that is `tests/krilla_patch.rs`).
- veraPDF does not see a broken image stream (run): three PDFs, with an image stream of broken zlib, one that inflates to 1 byte
  of 4, and one with PNG row filter 9, all pass `--flavour 2u`. The two wrong-on-purpose PDFs of §1 fail for metadata and colour
  only. Only the read-back (poppler) shows a broken stream.
