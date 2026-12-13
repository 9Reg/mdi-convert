# krilla probe (throwaway)

Question: can `krilla` be mdi-convert's PDF writer (spec 0001 §6, §9)? Everything runs headless in
Docker: `sh probes/krilla/run.sh` (builds in `rust:1.98.1-bookworm`, validates with `verapdf/cli`).
Output goes to `out/` (gitignored). Files: `src/main.rs` (scene, krilla + tiny-skia), `inside.sh`
(steps in the rust container), `check.py` (bbox check), `patch_dates.py` (date experiment).

Versions: krilla 0.8.2 (latest on crates.io, 2026-11-22), tiny-skia 0.12.0, skrifa 0.42.1 (same as
krilla's), rustc/cargo 1.98.1, veraPDF 1.30.4 (`verapdf/cli:latest`, `--flavour 2u`), poppler 22.12.0
(Debian bookworm), qpdf, Liberation 2 from Debian `fonts-liberation2`.

## 1. PDF/A-2u: YES
Page 842x595; Liberation Sans + Serif, filled path, stroked cubic, diamond clip, 64x64 RGB(A, opaque)
gradient image, all in `out/main.pdf`, built with `Validator::A(Archival::A2_U)`.
```
== veraPDF main.pdf       PASS /data/main.pdf 2u
== veraPDF offset.pdf     PASS
== veraPDF plain.pdf      FAIL 6.2.4.3-2, 6.6.4-1   (same scene, no validator set: krilla does not
                          make PDF/A unless asked; cause of each rule not looked up)
```
So the validator setting is what makes it pass; with it krilla refuses to finish when a rule would
fail (e.g. no date, see 4). `pdffonts`: LiberationSans and LiberationSerif, CID TrueType, emb yes,
sub yes, uni yes. Image is from `Image::from_rgba8` (lossless, Flate); not inspected beyond veraPDF.

## 2. Exact glyph placement: YES
API: `Surface::draw_glyphs(start, &[KrillaGlyph], font, text, size, outlined=false)`. Each
`KrillaGlyph` has glyph id, `x_advance` (divided by size), offsets and `text_range` (byte range of
the char it stands for), so Unicode is carried per glyph. One glyph = one char here (no shaping).
Runs: (2) "Café – Größe €" with every advance x1.3 and the 'G' pulled 5 pt left; (3) "GLYPHS" advances
x2.5 (poppler then gives one word per glyph), 'Y' pulled 7 pt left; (0,1,4,5) natural advances.
- (a) `pdftotext -bbox` vs requested x: `python3 check.py out/expected.json out/bbox.html`:
  `worst |xMin error| = 0.000 pt` over 30 words (all runs; xMax also within 0.01). Example:
  `run3 'Y' xMin 103.03 want 103.03`, `run2 'G' xMin 120.44 want 120.44` (the pulled glyphs).
- (b) content stream (`out/ops.txt`): `[<000a>-216.65033<000b>-166.8457 ... <0005>194.42818<000f>...]TJ`
  i.e. TJ adjustments in 1/1000 em (negative = move right; the +194.4 is the pulled-left 'G'). So krilla
  emits one TJ with per-glyph adjustments, glyph ids as 2-byte CIDs. Round-trip is exact in floats
  (resolution 1/1000 em = 0.018 pt at 18 pt).
- Unicode: natural-advance runs come back exactly: `pdftotext` -> `Hello Wörld`; run 5 bbox words
  `Café – Größe €` match. The +30% run comes back as `C a fé – G rö ß e €`: poppler inserts spaces where
  the gap looks large (its layout heuristic, not in the PDF). With spaces removed it equals the original
  (`pdftotext -raw | tr -d ' \n'` in the run log). The ToUnicode CMap (`out/tounicode.txt`) maps every
  gid to the right code point (e.g. `<0010> <00DF>` ß, `<0011> <20AC>` €), independent of advances.
  Consequence for search: extractors that split on gaps may break words when EMF advances are wide.

## 3. Font not found: YES (design works)
krilla has no font lookup by name: `Font::new(bytes, index)` takes the bytes. mdi-convert's own lookup
picks the bytes; the substitute is just another embedded font. Run 4 draws "Requested: Arial Narrow
Missing" with Liberation Sans; same PDF, veraPDF PASS. The PDF carries only the name
`LiberationSans`; the requested EMF name is not recorded (the report must keep it).

## 4. Dates: PARTLY (krilla cannot; a post-patch passes)
`metadata::DateTime` has year..second and optional `utc_offset_hour/minute`; no zone-less form.
`Metadata` has only `creation_date`; krilla writes it to BOTH CreationDate and ModDate (Info) and to
`xmp:CreateDate` and `xmp:ModifyDate`; there is no modification-date setter. Zone absent -> written as UTC:
```
main.pdf    /CreationDate (D:20050301102231Z)  /ModDate (D:20050301102231Z)  xmp:CreateDate 2005-03-01T10:22:31Z
offset.pdf  /CreationDate (D:20261122140509+01'00) (same for ModDate)
```
veraPDF PASS for both (Info and XMP agree). Omitting the date: `finish()` returns
`Validation(MissingDocumentDate)`, so krilla/PDF/A-2u forces some date. A zone-less Created cannot be
claimed from krilla output (it says "Z", which is a wrong claim for a local time). Experiment
(`patch_dates.py`): edit `main.pdf` as text (qpdf --qdf, replace the 5 strings: zone-less Created,
Modified `+01'00`/`+01:00`, then `fix-qdf`): `out/patched-fixed.pdf` veraPDF PASS, Info and XMP agreeing
(Created `D:20050301102231` / `2005-03-01T10:22:31`, Modified with offset). Note a plain `qpdf` rewrite of
the patched file FAILED 6.1.7.1-2 (stream/endstream EOL), so patch by `fix-qdf`, or by byte edit with
a length-fixing step, not by a qpdf rewrite. Alternatives: (i) write UTC `Z`/`+00:00` and give up the
zone-less claim; (ii) ask krilla upstream for `modification_date` and an optional zone; (iii) patch.
No `MetadataDate` is written by krilla.

## 5. Creator/Producer: YES
`Metadata::creator("lumento RENEW 1.0").producer("mdi-convert 0.1.0")`. `pdfinfo`: Creator and Producer
exactly so; XMP `xmp:CreatorTool` = creator; PASS.

## 6. Pure Rust: YES
`cargo tree`: no `-sys`, `cc`, `cmake`, `pkg-config` crate. `cargo metadata`: build scripts only in
`crc32fast libm num-traits proc-macro2 quote` (feature probes, no C). Static build:
`cargo build --release --target aarch64-unknown-linux-musl` (native arm64 container, `rustup target add`
only; no cross linker needed):
`ELF 64-bit LSB executable, ARM aarch64, ... statically linked`. x86_64-musl not tried.

## 7. tiny-skia: builds pure Rust, renders
`out/tiny-skia.png` 1754x1240 at 150 dpi: the same paths, clip (via `Mask`), image (`draw_pixmap`), and
text: glyph outlines from `skrifa` (`OutlineGlyphCollection::draw` into a tiny-skia `PathBuilder`) at
the same per-glyph x positions. Non-white: 7.73% of pixels (sane). vs `pdftoppm -r 150`
(1755x1240; compared on the common 1754x1240): `differing >32 in any channel: 7198 of 2174960 = 0.331%`
(anti-aliasing and hinting at edges; image smoothing differs). Not pass/fail.

## Left unverified
x86_64-unknown-linux-musl; the 54 real pages; krilla's behaviour on huge glyph counts or fonts
with no cmap entry (the probe panics on an unmapped char); image alpha channel is opaque only;
veraPDF run once per file (no flavour auto-detect).
