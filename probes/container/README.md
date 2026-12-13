# Counts for the raster spec review (2026-11-24)

Counts over `test-media/` (61 files, 280 pages), for MDI-FORMAT §1, §10, §12, §13.8, §15 and spec 0001 §8. Numbers only; `MEDIA` = the media folder.

| Probe | What it counts |
|---|---|
| `tiff.py` | tag types and counts, chain order, overlaps of every range, sizes |
| `cfb.py` | compound files of tags 37680 and 37686 (header fields, chains, directory) |
| `dict.py <cfb.py>` | which stream is `DICT`, its length |
| `blct.py <folder with ./blc>` | `BLCT` sections, pads, atlases (`blc` from `../blc-34718/blc.c`) |
| `dictatlas.py <folder with ./blc, cfb.py> <probes folder>` | `DICT`'s atlas, `BPGR` pads |
| `marks.py <probes folder>` | transforms, boxes, and the pixels that drawing a page's marks would touch |
| `window.c` (with `../ptc-34720/ptcfull.h`) | which bands' samples depend on one band's coefficients |

The seam and `1`-run counts of MDI-FORMAT §10 came from `ptcfull.h` with four counters added (169 pages, 1,300,006 substreams: 0 set pad bits, 0 `1` runs to the end, 0 chroma counts over 128 M).
