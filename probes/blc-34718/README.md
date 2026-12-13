# 34718 ("BLCR") probes

Keys and results only, no page images. Scratch layout: `/s/pylib` (numpy, Pillow), `/s/out` (outputs), `/m` = test-media
read-only, `/w` = `probes/ptc-34720` (for `mdiwalk.py`). Docker `python:3.12-slim` (arm64) for the numpy probes, `python3`
and `cc -O2` on the host for the rest, run from the scratch folder (they read `out/*.raw`).

| Probe | What it does | Run |
|---|---|---|
| `hdr.py` | header bytes, tags, tail of every 34718 strip | host `python3 hdr.py <test-media>` |
| `key.py` | key TIFF pages to packed `.npy`, black = 1; photometric and first rows | Docker |
| `exp.py` | per page `out/<name>.raw`: W, H, strip length (LE u32), strip, key as one byte per pixel (black 1). `s-3-p4` = sample-mdi-34718+34720-3 page 4; `s-1-p0` = sample-mdi-34718-1; `s-1-p1` = sample-mdi-34718+34720-1 | Docker |
| `loc.py` | builds each band's 122 flag bits from the key and finds them byte-aligned in the strip | Docker |
| `drive.py <page> <n>` | first band, contexts taken from the key: the first n codewords with context, k, word, pixels | host |
| `qi3.py` | first coded band of every page, key-driven: initial predictor values each context allows | host |
| `row.py`, `seg.py` | transitions of rows around one row; where one context occurs | host |
| `blc.c` | the decoder, free-running on its own pixels, every constant an option (controls); VERB=3 prints every band | `cc -O2` |
| `edge.c` | step 5: the contexts the key allows at the right edge of a row | `cc -O2`, host: `edge out/s-5-p3.raw 739 0 3384 0` |
| `ctlend.py` | controls on the end test | host, in the folder of `out/` |
| `cell.py`, `par.py` | where the key differs from the decode (pattern and position of the converter's dither) | Docker |
| `blct.py` | step 5: splits a `BLCT` strip (page raw files of exp.py) into sections, decodes its BLC images, zlib blocks and headers; numbers only | host `python3 -I -B blct.py <blc> <page>.raw...` |
| `resi.py` | a page's `RESI` layer against the key, with moved-image controls | host |
| `held34718.py` | held-out end test on files not in test-media, counts only | host |
| `dict_cfb.py` | step 6: the document's shape table out of the compound file in tag 37680 | host `python3 -I dict_cfb.py dictstream <file.mdi>` |
| `blct_prep.py` | step 6: all three pages' shapes, pointers and key components; counts only | host, in a scratch folder with `blc`, `dictstream`, `n0..n2.tif` (macOS `tiffutil -extract <i>`, then `-none`) |
| `blct_match.py`, `blct_dp.py` | step 6: each mark's shape against key components of its size; a placement of every line (true positions, where not ambiguous) | host, after `blct_prep.py` |
| `bpgr_fit.c`, `blct_truth.py` | step 6: fit of the top planes of the line streams to the true steps (found nothing) | host, with `streams.h` and `truth.h` |
| `bpgr.c`, `bpgr_streams.py` | step 6: free bit-plane run-length model on the twelve `BPGR` streams (parameters as statics) | host |
| `bpgr_dec.py` | **step 7: the `BPGR` decoder** (pages, `POSI`, streams); `-c` runs the controls | host `python3 -I -B bpgr_dec.py <file.mdi> -c` |
| `blct_draw.py` | **step 7: places every mark, draws the pages, wrong pixels against the key**; `-c` controls on all pages | host, in the folder of `pre2.pkl` (`blct_prep.py`) |
| `blct_dump.py`, `blct_place.c` | step 7: every place a mark's shape fits in the key's black | host: dump to pg0..2.bin, then `blct_place pg0.bin 30` |
| `bpgr_lcs.py` | step 7: where the true line values' raw bits stand in the streams; the search of the coder's numbers | host, with `pos0..2.pkl` of `blct_dp.py` |
| `allblack.py` | the six `10 0` bands against the key: 688,896 of 688,896 px black; drawn white, the pages still end exactly and 344,448 px more a page are off | host `python3 -I -B allblack.py blc.c <file.mdi> <key.tif> <scratch>` |
| `onecolour.py` | control for `10 0`: the end test with the fill of one-colour bands inverted, over test-media's `BLCR` pages (34 exact as they are, 27 inverted; 344 bands) | host `python3 -I -B onecolour.py ../census/census.c <test-media> <scratch>` |
| `blc_modes.py` | step 7: band modes, one-colour bytes and padding unit over all BLC images | host `python3 -I blc_modes.py <blc> <dictstream> <test-media>` |

`blc out/s-3-p4.raw VERB=3` is the settled rule set (defaults). Page numbers: `s-5-p1`..`p7`, `s-6-p0`..`p2` need file 5 and 6 added to `exp.py`'s list.
