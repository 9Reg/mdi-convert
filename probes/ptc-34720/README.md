# ptc-34720 probe: the study of MDI page code 34720

Throwaway Python probes from the first study of code 34720 (2026-11-23). Results: MDI-FORMAT §10;
running notes: `NOTES.md`; sources and method: `specs/PROVENANCE.md`.

They were run in Docker `python:3.12-slim`, with two mounts:

- `/m`: `test-media/` (read-only; 9Reg's MDI files, gitignored, never committed);
- `/s`: a scratch folder holding `pylib/` (numpy, Pillow, pypdf installed with `pip --target`) and `out/`.

`mdiwalk.py` (IFDs), `tiles.py` (bands and tiles), `rlgr.py` (the RLGR decoder, constants in `P`) and
`score.py` (does a substream decode cleanly to its end?) are the reusable parts; the rest are one-off
measurements. They read only MDI bytes, the 2006 reference JPEG (`orientjpg.py`, `dcmap.py`,
`pdfjpeg.py`), the papers' text (`pdftext.py`) and, once, a public archive.org TIFF (`pubtiles.py`,
see PROVENANCE). Not product code: the decoder is written in Rust, with hostile-input tests.

Step 4 (answer key = the mdi2tif TIFFs; NOTES "Step 4"): `refpix.py` (TIFF page -> scratch .npy),
`rlgr2.py` (RLGR with every constant a parameter, early-reject mode), `dcgrid2.py` (fit RLGR constants on
DC-only tiles against the key), `dcshow.py` (expected vs decoded), `dclevel.py` (DC -> grey level),
`actmap.py`/`flatmap.py` (band placement), `tilepix.py` (print key pixels), `dcbits.py`/`dctail.py`/
`dconly.py`/`dcfit.py`/`dcreg.py`/`dcreg4.py` (one-off views of DC-only tiles).

Step 5 (transform and coder; NOTES "Step 5"): `xr.py` (T.832 9.9 inverse transform: ICT4x4, both
overlap levels, interior only; `FLOAT` switches to real arithmetic), `local.py` (render a 3x3-tile
neighbourhood; env `OV`, `PREC`), `dcsolve.py` (solve every macroblock DC from the key), `stepfit.py`
(fit dequantiser/rounding on trusted tiles; env `XRFLOAT`, `DCNPZ`, `MAXST`), `dctarget.py` + `tails.py`
(exact DC targets and their bits), `rlfit.py` (fit rlgr2 constants on those targets). One-offs:
`dcrender.py`, `qfit.py`, `ramp.py`, `whitepat.py`, `qflat.py`, `flatq.py`, `samebits.py`. Env variables are
passed into Docker by the scratch `runx.sh` (copy of `run.sh` with `-e XRFLOAT -e MAXST -e DCNPZ -e OV -e PREC`).

Step 6 (coder; NOTES "Step 6"): `coder.py` (the decoder from the hand rules: one grammar, kr and k rules in
`P`, optional state reset `SEGS`; runs with plain `python3`), `statepath.py` (every exact parse of a target
tile with its per-symbol (k, kr)), `statediff.py` (first symbol where `coder.P` leaves every parse),
`splitfit.py` (fit k and kr rules separately on the parses), `kseq.py` (k sequences after the kr rule),
`kgrid.py` (numpy exhaustive k grid, Docker), `coderend.py` (end test on every substream of every page),
`coderkey.py` (Docker: decode vs solved DCs against the key). One-offs: `coderfit.py`, `endfit.py`.
`dctarget.py` takes the white-clip DC as a 4th argument (195 for 0xd567).

Step 7 (k and kr rules closed, LP layout; NOTES "Step 7"): `coder.py` now holds the 1268/1268 rule (keys
`DDC`, `KLS`, `KRDC`). Reusable: `kcache.py` (cache k sequences per target tile), `kfam.py` (Docker: score
k-rule families), `krdcx.py` (kr state allowed after the DC, per DC length), `ydecode.py` (decode every
substream of a page to a pickle), `cnthist.py` (count histograms), `yshow.py` (Docker: small-count Y streams
beside the solved DCs), `ydcpre.py` (Docker: DC prefixes of textured tiles vs solved DCs). One-off: `krfam.py`.

Step 8 (LP index, HP start; NOTES "Step 8"): `lastnz.py` (exact end test: last nonzero at count - 1; use it, not
`coderend.py`, to judge a coder), `lpfit.py` (Docker: fit each LP coefficient's 4x4 position and step against the key
from a `ydecode.py` pickle; layouts `fm`/`mb4`/`r2`), `hpstart.py` (where the HP stream starts), `segfit.py`
(segment rules on the tail test; superseded by `lastnz.py`). `coderend.py` takes tuples (`SEGS=(256,)`) and `COMP=0`.

Step 9 (HP coder and order; NOTES "Step 9"): `hpfit.py` (HP streams after a surely-right LP, exact end test; env
`MINPAD`, `LZMIN`, `WHOLE`). `coder.py` gained test keys `FZK`, `LUP`, `LKP`, `LRN`, `FNZA` (defaults unchanged).

Step 10 (HP leading-run rule, HP and LP positions; NOTES "Step 10"): `hplead.py` (per number of leading full runs, which
kp after the HP's first nonzero passes), `hprender.py` (Docker: every LP j and HP (group, coefficient) slot's 4x4
position and step by rendering against the key, HP block orders `mb`/`mbf`/`mbc`/`mbx`/`mbfx`/`z`/`zf`/`ras`/`rasf` and the found `hil`; env `GREY`, `KEYY`, `BLK`,
`LPX`; input: `ydecode.py ... 'SEGS=(256,)' 'SEGALIGN=1'` pickle, tag `hp`). `hpfit.py` gained env `NOEDGE`; `coder.py`
gained test keys `K1`, `NZKP` and new defaults (kp0 8, K1 1, KPMAX 160, FIRSTNZ 1, no DDC). The scratch runner
passes `MINPAD LZMIN WHOLE NOEDGE GREY KEYY LPX BLK` into Docker as well.

Step 11 (dequantiser, sign convention, order check on sample-mdi-34720-2; NOTES "Step 11"): `dqfit.py` (Docker: with the step-10
positions and Hilbert HP order fixed, every slot is a column of pixel contributions; dequantiser models `free`, `pos`, `sep`,
`sepg`, `sep3`, `cls`, `clsm`, `one` and extensions `+dc`, `+dz`, `+off` fitted per page, jointly and across pages; env
`MODELS`, `RND`, `MARGIN`, `NOCLIP`, `KFIT` (free 8x8 HP kernels vs xr's), `PERTILE` (constants per tile), `RESBIN`
(residual by key level), `SIGN`, `GREY`, `KEYY`). `xr.py` gained `SIGNS` (default on: inputs at the 8 positions where exactly
one of x, y >= 2 are negated). The scratch runner passes `RND MODELS KFIT PERTILE NOCLIP MARGIN RESBIN` into Docker as well.

Step 12 (DC step pinned to a ridge, no per-tile HP step; NOTES "Step 12"): `dcflat.py` (Docker: key level per DC on flat
DC-only areas, any number of pages; scores candidate steps), `ridge.py` (the (offset, step) pairs those levels allow, both
header values), `hptile.py` (per-tile Y stream features: counts, LP end, pad, HP head bytes, HP nonzeros per group),
`tailbits.py` (bits after the last codeword and LP -> HP pad bits of every stream passing the end test). `dqfit.py` gained
env `DCSCAN` (DC scale and pixel offset fixed, LP/HP refitted) and `PTILE=all` (per-tile fits with factors from all pages).
The scratch runner passes `DCSCAN PTILE` into Docker as well.
Coder track 1 (edge tiles, large DC steps; NOTES "Coder track 1"): `edgefit.py` (plain python3: end test with the tile's MB
count m, edge rule in env `MBR`, env `FULL`, `BIG`). `coder.py` gained test keys `KRCAP`, `OVR`, `ESC`/`ESCNF`, `SEGAL`,
`SEGRSTS`, `KRDCM` (defaults unchanged).
Step 13 (per-position factors on four grey pages, dark strokes; NOTES "Step 13"): `dqfit.py` gained env `DCFIX` (DC scale and
pixel offset fixed in every model), `CLEAN` (1: only centre tiles whose 3 x 3 neighbourhood has no DC step |d| >= 12; -1 the
others), `STROKE` (residual by key band, clean vs other tiles, per-tile list of dark tiles, per-|value| steps), `WIN` (key /
render window per tile) and model `fix` (a given table in env `FACT`). New: `kgain.py` (xr kernel norms per position), `greyscan.py` (grey pages). The scratch runner passes `FACT DCFIX CLEAN WIN STROKE`
into Docker as well.

Coder track 2 (0xd567, DC+LP length test; NOTES "Coder track 2"): `lastnz.py` gained env `COMP` (substream) and
`DCONLY=m` (DC-only streams of count m), `edgefit.py` env `COMP` and `MBC` (full-tile DC count), `coder.py` test keys
`KRDCC`, `KRDCF` and module attribute `LASTP` (defaults unchanged). New: `hpscan.py` (every byte offset as the HP
start, exact end test: finds the HP start without the DC+LP parse) and `lpend.py` (the DC+LP part must end at that start).

Coder track 3 (the regime after a large symbol; NOTES "Coder track 3"): `lp3.py` (the DC+LP length test on both
`hpscan.py` pickles at once: 0x4cd36 small / large DC step and 0xd567 Y; variants as dicts of `coder.P` overrides),
`krmax.py` (length-test pass rate by the largest kr the parse reaches). `coder.py` gained test hooks `KUPF`, `KRUF`,
`KRZF`, `MAGF` (absent by default; identity versions reproduce the baselines).

Step 14 (DC formula settled; NOTES "Step 14"): `darkscan.py` (plain python3: read-only, resumable walk of a mounted share for
pages whose flat areas tell DC formulas apart; its work folder holds real names, keep it in a scratchpad) and `darkkey.py`
(Docker, Pillow: key levels of those areas).

`lsize.c`: `lsize <list> <0-based line>` decodes a file's 34720 pages and prints the size each would be stored at (PNG rows, zlib 6; sizes only; `cc -O2 -I. lsize.c -lz`).

Coder track 4 (the entropy coder is complete; NOTES "Coder track 4"): `ptcdec.py` (the whole coder in one short function, no test
keys: the form to write the Rust decoder from), `allend.py` (strict end test on every substream of every page),
`ctl.py` / `kmx.py` (each constant moved), `heldout.py` (the same test on files nobody fitted on), `pixcmp.py`, `dipcheck.py`, `dcshow4.py`
(Docker: decoded DCs against the key), `mine.py`, `judge.py`, `grid4.py` (the fits). `coder.py` gained defaults `HT HUQ HDQ KRM`.

Render track 1 (the luma transform in closed form; NOTES "Render track 1"; all Docker, pages as `<base>:<page>`, keys from `refpix.py`): `planes.py` (coefficient
planes from `ptcdec.py`, run first), `rbase.py` (loader, masks, judge; run alone it scores the step-13 model), `rkern.py` then `rkshow.py` (every kernel by regression, no
model), `rlap.py` (first closed form, real scales), `rlin.py` (the scales from near-boundary pixels), `rfix.py` (exact scales and rounding), `rctl.py` (**the form to write the decoder from**, and
each constant moved), `redge.py` (plane edges), `rcur.py`, `rpatch.py`, `rround.py`, `rround2.py`, `rround3.py` (the integer rounding inside, not solved). No env variables.

Render track 2 (NOTES "Render track 2"; Docker, same inputs): `rekern.py` (edge kernels with no edge model, env `AX` 1 left / 0 bottom), `redge2.py` (**the edge rule**; whole-page and per-edge wrong
pixels with four controls; env `GREY` 0 also counts pixels beside chroma).
Inner rounding: `rcases.py` (near-decision cases), `rsamp.py` (level 2's samples), `rround4.py` (whole-page counts), and C, built on the Mac, run beside `out/`: `rcell.h` / `rcell.c`, `rpass.h` / `rpass.c`, `rlev1.c`.

Chroma track 1 (chroma and the colour transform; NOTES "Chroma track 1"; all Docker, pages as `<base>:<page>`, keys from `refpix.py`): `cplanes.py` (the three components to coefficient planes,
run first; `-c3.npz`), `cbase.py` (loader, masks, upsampling, judge), `ckern.py` (chroma kernels by regression, no model; env `C`, `HX`), `cpos.py` (the chroma HP positions), `cup.py` (the upsampling by regression), `crend.py`
(**the whole colour page in closed form: the form to write the decoder from**; env `CTL=1` controls, `EDGE=1` whole image, needs `redge2.py` of Render track 2), `cnear.py` (the misses are the inner rounding).

`rust-keys/`: the C programs behind the fixed hashes of the Rust decoder's tests, all over `ptcfull.h`, each built
with `cc -O2 -w`, no name printed. `coefs.c <media dir>`: a page's coefficients, FNV-1a-64 (the ignored media test's
first sum). `pixels.c <media dir> <shard> <shards>`: its pixels, and the count that differs from Microsoft's TIFF where
there is one. `vector.c <file>`: the pixels of the first 34720 page of one file (the made-up vectors).
