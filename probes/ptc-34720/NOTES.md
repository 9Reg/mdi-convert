# Study: MDI compression 34720 (running notes)

Privacy: shapes, numbers, offsets only. Sample files are referred to as fileN (sorted glob index of test-media/*.mdi), never by name.

## Sources fetched (papers/)
- PTC.pdf (Malvar DCC 2000), Malvar_SPIE04.pdf, US6771828B1.html (+ .txt extractions)

## Step 1: header map (all 34720 pages, 8 distinct geometries, ~45 pages)
Strip = 86-byte header + band offset table + bands. All LE.
| off | type | value | varies? |
|---|---|---|---|
| 0 | 8 ASCII | `PTC+MSHM` | const |
| 8 | u32 | 0x14 (20) | const |
| 12,16 | u32 | 0 | const |
| 20 | u32 | strip len - 86 | = payload length |
| 24 | u32 | 1 | const |
| 28..39 | u32×3 | 0 | const |
| 40 | u32 | strip len - 86 (again) | |
| 44 | u16,u16 | 2, 1 | const |
| 48, 52 | u32 ×2 (equal) | 0xd567 (54631) or 0x4cd36 (314678) | per file/producer, not geometry |
| 56 | u32 | 0 | |
| 60 | u32 | height | |
| 64 | u32 | width | |
| 68, 72 | u32 ×2 (equal) | 11811 / 15748 / 315 / 0 | resolution in px per metre (300 dpi = 11811, 400 dpi = 15748); 315 and 0 seen on some pages |
| 76 | u32 | 8 | bits per sample |
| 80 | u16,u16 | 3, 3 | channels? |
| 84 | u16 | 0x100 (256) | const; = tile width? |
| 86 | u32 × nBands | band start offsets, first = 0, relative to end of table | |

Bands: nBands ~= H/15.9 (2480->156, 2484->156, 3295->206, 3307->208, 3498->220, 3507->220, 4394->276, 4676->294); not a clean ceil(H/16) (+0 or +1), rule unknown.
Each band = ceil(W/256) tiles, each tile starts with u16 total length (tile walk sums exactly to band size, 0 bad tiles on all pages).
Tile header: u16 len, u16 b (len - b = 10..76), u16 c (16 on blank tiles, up to ~4000 otherwise).
Blank (white) tile = 33 bytes, identical everywhere: `21 00 17 00 10 00 9f ff..ff f0 00 .. 04 00 00 00 04 00 00 00`.

## Tile layout (measured, holds on every tile of every page: walk sums exactly)
- Header u16 @84 = tile width: 256 on pages, 128 for W=115, 192 for W=166 (= min(256, W rounded up to 64)).
- Band = 16 rows (a 605-row public image has 38 bands = ceil(605/16)); scanned pages show +1 band on some heights (rule unknown).
- Tile = u16 tileLen, then 3 substreams, each [u16 subLen incl. its 4-byte head][u16 count][subLen-4 bytes bits]. Order Y?, C1, C2.
- count: Y <= 4096 = 256x16 (tile pixel count); white Y count = 16 (16 macroblocks of 16x16 -> DC only); chroma count 0 on gray/white tiles, small (8..32) else.
- Hypothesis: 16x16 macroblocks, 4:2:0 chroma, count = number of coded coefficients (index of last nonzero + 1?) -> structure looks more like HD Photo (4x4 core transform + second stage on DCs) than the 2000 PTC paper's 8x8 LBT + 8x8 DCT (which needs 64x64 support). To test.
- White tile, Y bits (19 bytes): `9f ff*11 f0 00 00 00 00` = "1001" + 96 ones + zeros; 96 = 16 x 6.

## Existing decoders searched (2026-11-23)
- None found. GitHub repo search: only Hanra-s-work/MDI2IMG (wraps Microsoft's MDI2TIFF.exe; not a decoder) and Magnus010/mdi2pdf (tiny script). freestepdodge DOAX2 thread (2018): "no public spec, no app". DDG/Bing gave nothing on PTC+MSHM.
- Found: archive.org item `mdi_images_20240815` (public, Unsplash/anime images): MDI files with 34720 + their TIFF counterparts. Answer key with real pixels. Downloaded 3 small pairs into web/ia/.

## Removed (2026-11-23)
Findings that relied on the pixels of reference-34718-1.pdf were deleted on 9Reg's instruction (terms of the online converter), with the images, pixel dumps and the probes that read them. Only MDI-byte findings and 2006-JPEG findings remain below.

## Entropy coder (from MDI bytes only)
- Every substream decodes as Malvar-style integer adaptive RLGR (MS-RDPRFX RLGR1 shape: run mode k>0, '0' = full run of 2^k zeros, '1' + k run bits + sign + GR(kr) magnitude-1; GR mode k=0 with sign in LSB), `count` = number of coefficients, trailing zeros implicit at stream end.
- Test: last nonzero symbol ends inside the data and every later bit is 0 (probes/score.py, rlgr.py). Default RFX constants: 315/400 substreams pass; grid search (probes/grid3.py, out/grid3.txt): LS=3, k0=1, kr0=2, UP=2, DN 5..8 -> 396/400 pass (99%) on substreams with count<=64 of the reference-34718-1.mdi 34720 page. Large counts not yet scored.
- Y substream of a flat tile decodes to [DC, small LP values, zeros...]; DC ~31..34 on light paper, so first coefficient = DC of the tile's 16 macroblocks, rest = second-stage coefficients.
- Not PTC-2000 bit-plane coding: no bit planes, no 8x8 LBT support visible. Closer to HD Photo/RemoteFX lineage (16x16 macroblocks, integer RLGR).

## Orientation and DC test against the 2006 JPEG (reference-34720-1, permitted key)
- probes/orientjpg.py: corr(log Y-substream length, JPEG tile std) = 0.007 top-down vs 0.859 bottom-up (row offset 0). Bands are stored bottom-up: band 0 = bottom 16 rows; the extra band is padding above the top.
- probes/dcmap.py: first RLGR value of each tile's Y substream vs JPEG tile mean, 3809 tiles: corr 0.625 (kr0=1), fit mean = 0.27*DC + 192. Render: out/ref_dc_tiles.png (13x294 tile grid, text-block layout visible). Some DCs are negative: this file's header @48 = 0xd567 variant (white tile = 96-one unary) is not fully fitted yet; the RLGR constants above were fitted on a 0x4cd36 file.

## Open (step 4)
1. RLGR constants per variant (0x4cd36 vs 0xd567); score large-count substreams (probes/score.py criterion).
2. Coefficient order inside a tile: count <= 4096 = 256x16; guess 16 macroblocks x (1 DC + 15 LP + 240 HP), HD Photo-like; order unknown.
3. Transform: guess 4x4 core + second stage on 16 DCs per macroblock (HD Photo PCT, maybe with overlap filter); unverified.
4. Quantiser (header @48? count field?), colour transform (YCoCg-like? chroma counts 0 on grey), 4:2:0 chroma (chroma counts <= 1024).
5. A pixel-exact check needs Microsoft's converter output (another agent is producing it).

## Step 4: decode against the mdi2tif TIFFs (2026-11-23)
Answer key = `test-media/mdi2tif/<base>.tif` (Pillow), dumped by `refpix.py` to scratch `.npy`. Runs in Docker
`python:3.12-slim` with numpy/Pillow in a scratch `pylib/` (`/m` test-media, `/p` this folder, `/s` scratch).
Pages used: sample-mdi-34720-1 p0 (0x4cd36, H 3307 x W 4676),
reference-34718-1 p0 (0x4cd36), reference-34720-1 p0 (0xd567).

- **Band placement (settled).** `actmap.py`, reference-34720-1, 3796 tiles: corr(log Y length, TIFF block std)
  0.883 bottom-up with band b = rows H-16(b+1) .. H-16b (offset 0; +2 gives 0.896, -2 0.883, so 0 +/- 2),
  0.000 top-down. Bands are bottom-up, offset 0.
- **Overlap across tiles and bands (measured).** In DC-only tiles a one-level DC step between macroblocks
  shows as a ramp about 16 px wide centred on the 16-px boundary (`tilepix.py`, sample-mdi-34720-1 p0 b19 t1,
  b2 t17), and pixel rows of a tile differ near its top/bottom when the band above/below differs: the
  transform is lapped across macroblocks, tiles AND bands (two-level, JPEG XR-like: block level ramps of 4 px
  plus a macroblock level ramp). Per-tile pixel targets are therefore inexact near edges.
- **First Y value = DC of macroblock 0, absolute (settled for 0x4cd36).** Bits `1`,`0`,`0`, unary vk ones, `0`,
  1 bit b: DC = 2*vk + b + 1 (= RLGR run-mode symbol from k=1, kr=1). `dclevel.py` on lone-DC tiles (all later
  bits 0), sample-mdi-34720-1 p0 and reference-34718-1 p0, 655 tiles: grey = floor(128 + 3.75*DC) for DC 22..34
  (22->210, 23->214, 24->218, 25->221, 26->225, 31->244, 32->248, 33->251, 34->255 clipped), R=G=B, chroma
  counts 0. `dcreg.py inv` (1683 tiles): mb0 mean = 3.75*v0 + 127.75, rms 0.49. It is macroblock 0's DC, not the
  tile mean (a tile whose mb0 is one level above the rest has v0 = mb0's level).
- **Quantiser (partly).** 0xd567 white tile: DC = 2*97 + 0 + 1 = 195 -> 254, so step = 126.5/195 ~ 0.649;
  0x4cd36 step 3.75. Ratio 5.78 ~ header@48 ratio 314678/54631 = 5.760: header@48 is the quantiser (16.16
  fixed point: 4.80 and 0.834). Pixel step = header/65536 * 0.781 (= /1.28); if the DC carries JPEG XR's gain 16
  (two 4x4 stages), Q = 16*step = header*12.5/65536 = 60.0 and 10.4. Exact constant not pinned (one 0xd567 level).
- **Rest of a DC-only tile = DPCM of macroblock DCs, left to right (partly).** Tiles with one step (all mbs up
  to j at a, after at a+-1) decode exactly; adjacent +1/-1 pairs do not. `dcgrid2.py` (target = DC + diffs of
  round((grey at row 8, col 16i+8) - 128)/3.75)), 395 tiles with <= 2 nonzero diffs, sample-mdi-34720-1 p0:
  best 262/395 (66%) with rlgr2 Q = LS 3, kp0 8, krp0 8, UP 5, DN 5, UQ 2, DQ 1, MAP 'alt' (GR mag odd -> +),
  SEP 1 (run-mode magnitude and GR-mode values keep separate kr states; GR kr starts 0), KRS 1 (krp += vk>>1),
  coded value = q_i - q_(i-1). Hand checks: after the DC, k = 0 (kp 8 - DN), GR "10" = +1, "110" = -1, three
  zeros switch to run mode (UQ 2 from kp 2); the same tail bits decode differently after DC 23 and DC 34,
  so kr state carries over from the DC. Misses are mostly a nonzero right after a nonzero (the state update
  after a nonzero is still wrong) and possibly noisy targets (lapping). SEP/KRS are a fit, not understood.
- RFX-default constants (`rlgr.py` P) decode DC tails wrongly (`dcshow.py`: e.g. a lone -1 step -> +4).
- Source added: ITU-T T.832 (06/2019), PROVENANCE log. Read so far: 9.9.1-9.9.3 (start), 9.9.7, 9.9.8
  (ICT4x4, T2x2h, InvTodd, InvToddodd, InvPermute, OverlapPostFilter4x4/4/2x2/2, InvRotate, InvScale,
  T2x2hPOST, InvToddoddPOST). Text: scratch `src/T832.txt` (lines 6986-7160 overview+first level,
  7942 second-level combination, 8003 second-level transform, 8479-8960 basic ops; DC/LP/HP layout 6.5,
  quantiser 9.7-9.8 at ~p102-107).

### Open after step 4 (for the next agent)
1. RLGR: fix the state update after a nonzero (start from the dcgrid2 best Q; widen DN/DQ/KRT/KRS per mode);
   then fit the 0xd567 variant the same way (its DC uses the same parse: white = 195). Better targets need
   item 3 (render candidate DCs through the transform and compare whole tiles).
2. Coefficient order beyond 16 (LP/HP): not reached. Counts 6/10/12 < 16 exist (sample-mdi-34720-1,
   0xd567 pages): count is not always >= 16.
3. Transform: implement T.832 9.9 for luma (MbDCLP per MB: 16 DC/LP, then ICT4x4 levels + overlap) and test
   on DC-only tiles whose bands above/below are identical (e.g. sample-mdi-34720-1 p0 b19..b26 t1, same bits).
4. Colour/chroma: not reached (DC-only tiles with chroma counts 0 come out R=G=B).

## Step 5: transform and coder (2026-11-23)
Probes: `xr.py` (T.832 9.9 inverse transform, interior only, integer or real arithmetic), `local.py`
(3x3-tile local render), `dcrender.py`/`qfit.py` (whole-page DC-only render and score), `ramp.py`,
`whitepat.py`, `qflat.py`, `stepfit.py` (fit Q/rounding on trusted tiles), `dcsolve.py` (solve every MB's
DC from the key). Page: sample-mdi-34720-1 p0 (0x4cd36) unless named.

- **xr.py checked against the Recommendation itself:** OverlapPostFilter4 inverts Annex D's
  OverlapPreFilter4 exactly (2000 random vectors, 0 failures). Gains: ICT4x4 twice = 1/16 on the DC; the
  post filters have DC gain ~1.46 per level (pre filter 0.685), so a flat DC through both levels gains ~2.13.
- **Overlap: OVERLAP_MODE 2 (both levels) (settled).** sample-mdi-34720-1 p0 b24..b27 t1 (same 16 DCs in
  the bands above and below, one step 34->32 at mb 10): key row 8 across the step
  `255 255 255 255 255 254 254 254 253 253 252 252 251 250 250 249 249 248`; ov2 render
  `255 255 255 255 255 255 254 254 253 253 253 252 251 250 250 249 249 248` (2 of 18 off by 1); ov0 is a hard
  edge, ov1 a 4-px ramp. Lapping runs across tiles and bands (no hard tiling).
- **Orientation: the whole plane is bottom-up (plane row r = image row H-1-r), band 0 at the bottom,
  padding band(s) above the top.**
- **DC only, solved from the key (dcsolve.py):** with every MB's DC solved by iterating render/residual
  (real-arithmetic transform, 3.75 grey per DC step), 887 of 897 tiles whose 3x3 neighbourhood is DC-only
  render within +-1 grey everywhere (stepfit.py DCNPZ=1); 98.3% of their pixels exact, 134/887 tiles exact
  (real arithmetic, step 3.73..3.75, offset 0.06..0.69). So the DC-only model is right to +-1; the
  remaining +-1 is the decoder's arithmetic (rounding inside the lifting steps), not the structure.
- **The integer T.832 lifting (with its rounding offsets) is not the key's arithmetic as is:** with the
  RLGR-decoded DCs, best 74/183 trusted tiles exact (Q 223.75, rnd 4), and the misses are 4-px periodic
  bumps the key does not have; the key looks smoother (real-valued or higher-precision lifting).
- **RLGR vs solved DCs:** the rlgr2 best constants (dcgrid2) agree with the solved DCs on 80.4% of MBs and
  661/1706 DC-only tiles (39%).
- **Precision tried (stepfit.py, solved DCs, 887 tiles):** integer lifting with 2, 4 or 6 extra fraction
  bits (DC*Q*2^e, out >> 3+e): best 121 tiles exact, 97.5% pixels; real arithmetic 134 tiles, 98.3%.
  First-level-only overlap (ov 3, not in T.832): 86-94% pixels. The +-1 residue is systematic: the model is
  1 low at a ring of points ~3 px from the MB centre ((5,9), (6,10), (9,5), ... ~950 hits each) and 1 high
  at the middle of MB edges ((0,7), (7,0), (8,15), ...): a basis-shape difference, not noise. Open.
- **Plane edges:** xr.py has no edge filters, so band 0, the top band, tile 0 and the last tile are
  excluded from every fit (dcsolve's band-0 DCs are off by 4 there for that reason).
- **Exact DC targets for the coder:** `dctarget.py` writes (Y bits, [v0] + DPCM of the solved DCs) for
  1268 DC-only tiles of sample-mdi-34720-1 p0 (plane edges and clipped DC >= 34 excluded) to scratch
  `out/<base>-p0-dct.pkl`; `tails.py` prints the bits after the DC symbol grouped by target. rlgr2 with the
  dcgrid2 best constants decodes 533/1268 exactly; greedy krp0 9 -> 620, krp0 10 -> 645 (rlfit.py).
- **Coder after the DC, read by hand from `tails.py` (single nonzero +-1 at position p of 15, all exact):**
  GR mode first (k = 0): each zero is `0`; after 3 zeros, run mode k = 1. Run mode: `0` = full run of 2^k
  zeros, `1` + k run bits + sign bit (1 = negative) + GR magnitude (`0` = 1). k goes 1 -> 1 -> 2 -> 3 over
  the first three full runs (kp scaled by 8: start 9 after the 3 zeros, UP 5 or 6 per full run). Examples
  (bits after the DC, trailing zeros dropped): +1@4 `0001`, -1@4 `000101`, +1@5 `00011`, +1@8 `000001`,
  +1@9 `00000101`, -1@9 `000001011`, +1@11 `00000111`, -1@12 `00000010001`, +1@13 `0000001001`,
  -1@13 `00000010011`, +1@15 `0000001011`, -1@15 `00000010111`.
  **Not solved: the state after a run-mode nonzero.** +1@14,-1@15 is `000000101000001001` or
  `00000010100001001` (two tiles, one zero apart: state carries from the DC); +1@13 then 0,-1 is
  `000000100100001011`; -1@13 then 0,+1 `00000010011000101`; -1@13,+1@14 `000000100110001`. After the first
  nonzero's `1 001 s 0`, the tails `0001` (+1 next), `0001001`/`00001001` (-1 next), `00101` (0, +1),
  `0001011` (0, -1) are the cases a rule must explain.
- **Solved by hand (the cases above, 6 of 6):** the run-mode magnitude is GR(kr) with kr carried from the
  DC's adaptation, so `0` + kr zero bits = magnitude 1 (the variable 1..4 zeros after a sign are that
  codeword: kr 0..3 by tile), and after a run-mode nonzero k drops one step (3 -> 2), still run mode:
  `1 00 1` = -1 next, `1 00 0` = +1 next, `1 01 s` = one zero then +-1. E.g. +1@14,-1@15 =
  `000 000 | 1 010 0 | 000 | 1 00 1` (kr 2) or `... | 1 010 0 | 00 | 1 00 1` (kr 1). GR-mode zeros right
  after the DC are single `0`s, so GR mode does not use that kr (rlgr2 SEP=1, GR kr 0 is consistent).
- **kr after the DC (krdc.py, 1268 targets):** Z (zeros after the first run-mode nonzero's sign, next
  symbol nonzero) by DC unary length vk: vk 10..12 -> Z 2 (26 of 29, kr 1); vk 15 -> Z 3 (245 of 334, kr 2;
  the larger Z are full runs in between). With scaled kr states (LS 3): krp0 = 9 (DC coded with kr 1) and
  krp += vk >> 1 after the DC fit both (9+6 = 15 -> kr 1; 9+7 = 16 -> kr 2); rlgr2 with krp0 9, KRS 1.
- **rlfit.py from krp0 9 / KRS 1:** plateau 657/1268 (52%): LS 3, kp0 8, krp0 9, UP 5, DN 5, UQ 2, DQ 1,
  KRDN 0, KRT 1, MAP alt, SEP 1, krpg0 7, KRS 1 (scratch rlfit.log, rlfit2.log). rlgr2's rule space does not
  hold the coder: the next step is to write the decoder from the hand rules above (not by widening rlgr2) and
  list the first mismatching symbol of each failing tile.

### Open after step 5 (for the next agent)
1. Coder: decode the 1268 targets (scratch `out/sample-mdi-34720-1-p0-dct.pkl`; `tails.py` view) with a
   decoder written from the hand rules (GR zeros `0`; run mode after 3 zeros; k 1,1,2,3 over full runs;
   -1 step after a nonzero; run-mode magnitude GR(kr), kr from the DC: krp0 9, += vk >> 1). Find the GR-mode
   nonzero and kr update rules from the first mismatches. Then 0xd567 (reference-34720-1): needs
   `refpix`-dumped key (exists), `dcsolve.py` with step ~0.65, `dctarget.py`.
2. Transform residue +-1: fixed pattern per macroblock (stepfit.py error table). Try the overlap filters
   with exact irrational constants, or the order of first-level filter vs. ICT; add T.832's edge filters
   (9.9.3.2 left/right/top/bottom and corners, lines 7143-7419; 9.9.6 second level, lines 8045-8478).
3. LP/HP order and 4. colour/chroma: not reached.

## Step 6: coder (2026-11-23)
Targets: the 1268 DC-only tiles of sample-mdi-34720-1 p0 (`dctarget.py` pickle, solved DCs). New probes:
`coder.py` (decoder written from the hand rules, explicit state, `trace`), `statepath.py` (every exact parse
of a tile under a grammar, with the per-symbol (k, kr) each parse needs), `statediff.py` (first symbol where
`coder.P`'s state leaves every parse), `splitfit.py` (fit the k rule and the kr rule separately against the
parses), `coderfit.py` (coordinate search with random restarts on `coder.P`), `coderkey.py` (Docker: is the
coder or the solved target closer to the key where they differ).

- **The targets are right.** `coderkey.py` with an early coder (855/1268): on all 413 tiles where the decode
  and the solved DCs differ, the decode renders worse against the key (413 worse, 0 equal, 0 better).
- **GR mode is not Golomb-Rice of a mapped value: it is the run mode with k = 0 (settled).** One grammar for
  every symbol: `0` = a run of 2^k zeros (one zero when k = 0); `1` + k run bits + sign (1 = negative) +
  magnitude GR(kr) (`unary vk, 0, kr bits`, mag = (vk << kr | bits) + 1). So a lone +1 at k = 0 is
  `1 0 0` + kr zeros, -1 is `1 1 0` + kr zeros (the step-4 "10 = +1, 110 = -1" was this with the trailing
  zeros cut). `statepath.py`: with per-symbol (k, kr) free in 0..4, all 1268 targets parse exactly (bits
  past the stream's end read as 0, as at the end of every tile). Under the old GR grammar 240 did not.
- **kr rule (settled on these targets, 1267/1268).** `splitfit.py kr` over LS 2..5, krp0, KRDN, six update
  shapes: best LS 4 (krp scaled by 16), krp0 19 (kr 1 for the DC), after each nonzero symbol (the DC
  included): vk == 0 -> krp -= 1, else krp += vk (`full`; `rfx` = +vk only when vk > 1 and `m1` = +vk-1 with
  krp0 20 tie: vk = 1 is rare here). LS 5 / krp0 51 / KRDN 1 ties (same rule at finer scale is not
  separable on these data). Check: DC vk 15 -> krp 34, kr 2; vk 10..12 -> 29..31, kr 1 (matches krdc.py);
  three vk = 0 symbols then take kr 2 -> 1 (34 -> 31), seen by hand in `statediff.py` groups.
- **k rule (partly): best 1239/1268 exact** with LS 4 for k as well: kp starts 16 (k 1 for the DC); zero at
  k = 0: kp += 6; full run at k > 0: += 11; nonzero at k = 0: -= 4; nonzero at k > 0: -= 15; clamp 0..80
  (`coderfit.py` random restarts reached 1175, a local grid around it 1239: scratch `klocal.log`). Check by
  hand: kp 16 -> 1 after the DC, three zeros 7, 13, 19 (k 1 on the third, as read in step 5), full runs
  30 (k 1), 41 (k 2), 52 (k 3): the 1, 1, 2, 3 of step 5. The 29 misses (`statediff.py`) are all the k
  state after a nonzero followed by zeros (the coder's k is one too high after `+-1, zero, run` or one too
  low after `nonzero at k 0, zeros`): the linear four-constant rule is close but not the rule.
- **The linear k rule has an internal conflict (measured by hand on two tiles).** After the DC (kp 16) two
  zeros must stay below 16 and three reach it (so DN > 2 UQ unless the clamp at 0 hides it), while the tile
  `DC, 0 0 0, -1 (k 1), +1 (k 0), 0 0 0, -1 (k 1), 0 0` needs k 1 after the last two zeros (DN <= 2 UQ + 2
  from kp 18). Only DN 16 (clamping to 0 after the DC), UQ 7, DQ 4 meets both, and that set scores 1111,
  UP 10 / DQ 5 1151 (scratch `qscore.py`): lower than 1239. So k depends on something the four constants
  do not hold (candidates: the decrement depends on the run length or on k; a separate state for k = 0).
  `kgrid.py` (numpy, every set kp0 16..31, UQ 0..20, UP 0..24, DQ 0..24, DN 0..32, against the parses that
  the kr rule leaves; 768 tiles with <= 8 k sequences): **no four-constant set fits all.** Clamp at 0
  (scratch `kgrid0.log`): best 761/768 = the coder.P set (kp0 16, UQ 6, UP 11, DQ 4, DN 15); next 757, 756
  (UQ 7, UP 10, DQ 6, DN 16). No clamp (`kgridneg.log`): best 701/768. The linear four-constant k rule is
  ruled out; the rule has another input (run length, k, or a separate k = 0 state).
- **Self-consistency on whole pages (`coderend.py`, current `coder.P`; a substream passes when its last
  nonzero ends inside the data, every later bit is 0, < 16 bits follow).** sample-mdi-34720-1 (all pages):
  7558 ok / 12412; reference-34720-1 (0xd567): 5317 / 11349; reference-34718-1: 2810 / 4171. By count:
  counts < 16 pass 75-95%, counts 256..4095 almost never (reference-34720-1: 2057 of 2058 with counts
  1024..2047 fail). So the coder is not yet right on long streams (LP/HP) or long streams are segmented.
  A state reset after the 16 DCs (`coder.P` key `SEGS=(16,)`) raises Y counts 17..400 from 37 to 46 of 83
  and chroma from 1028 to 1187 of 2492 (sample-mdi-34720-1 p0; scratch `segtest.py`): suggestive only.
  `endfit.py` (coordinate search on that test) drifts to UP 3 (1335/1500 short streams): the end test alone
  is too weak to fit k on; use it only together with exact targets.
- **Byte counts are not tight.** reference-34720-1 white DC-only Y tiles: the DC symbol (`100`, 97 ones,
  `0`, `1` = 195) ends at bit 102 of 152 (19 bytes; 50 zero bits after). A count-8 chroma stream `101` sits in
  2 bytes. Any end test must allow slack; it cannot require the last byte to hold the last 1 bit.
- **Count structure (sample-mdi-34720-1 p0, reference-34720-1 p0, TW 256 = 16 MBs, 4096 Y coefficients
  per tile).** Y counts: 16 (DC-only; 1980 tiles), else up to 3326 (0x4cd36) / 2047 (0xd567). Common 0xd567
  counts step by 4 (2047, 2043, 2039, ..., 1999: all 3 mod 4); common 0x4cd36 counts step by 5 (3324,
  3319, 3314, ...; 1114, 1109). Chroma counts: 8 is the most common non-zero count on 0xd567 (1976 Cb,
  2611 Cr), max 1023 = 1024 - 1: chroma holds 1024 coefficients per tile (128 x 8, 4:2:0), and 8 chroma DCs
  per tile (not 16). Not yet explained: these regular steps are the clue to the coefficient order.
- **0xd567 has almost no DC-only luma tiles:** `dcsolve.py reference-34720-1 0 0.649 10` (scratch
  `dcsolve-ref.log`: 309 MBs still changing at iteration 10, step 0.65 grey is below the key's rounding)
  and `dctarget.py ... 195`: 32 DC-only tiles, 2 with every DC below the white clip. DC targets cannot fit
  the 0xd567 coder; its count-8 chroma streams (DC-only chroma) can: 3915 of 4587 pass the end test with
  the 0x4cd36 constants; the common failing patterns repeat a 6-bit unit (`011010` x 4), so chroma DCs may
  not be DPCM or may start with another first-symbol rule.

### Open after step 6 (for the next agent)
1. k rule: the four-constant linear form is ruled out (`kgrid.py`, best 761/768). Try a k-state update that
   depends on the run length r of the partial run or on k (DN per k), or a separate kp for k = 0; test with
   `statediff.py` (prints the first symbol where `coder.P` leaves every parse, grouped) and `kseq.py`
   (k sequences per tile after the kr rule). kr rule: done (1267/1268; the one miss not yet looked at).
2. 0xd567: fit on count-8 chroma streams and on Y DC prefixes of every tile (first 16 symbols vs dcsolve's
   DCs, tolerant of +-1); check whether chroma DCs are DPCM (`coderend.py`, `coder.decode`).
3. Long streams: decide segmentation (DC | LP | HP, state reset or carried) with `coderend.py` per count
   bucket; then the coefficient order from the count steps (4 on 0xd567, 5 on 0x4cd36) and whole-tile
   scoring with `xr.py` (`recon(dclp, hp)` takes LP in dclp[:, :, 1:16] and HP in `hp`).
4. Transform residue, edge filters (T.832 lines 7143-7419, 8045-8478), colour: not reached.

## Step 7 (2026-11-23)
Targets as in step 6 (1268 DC-only tiles, sample-mdi-34720-1 p0, `dctarget.py` pickle). New probes:
`kcache.py` (cache every k-event sequence per tile that the kr rule leaves), `kfam.py` (numpy, Docker: score
k-rule families over the cache: `lin`, `dnk` DN per k, `upk` UP per k, `dnr` DN by run length, `zc` partial-run
zeros credited, `ddc` own decrement after the DC), `krdcx.py` (which kr state right after the DC each tile
allows, per DC unary length), `krfam.py` (kr variants: zero symbols decrementing kr, DC offset). Sources: four
Microsoft RLGR patents (PROVENANCE Log, 2026-11-23); they give the shape (scaled linear counters, L = 16,
kR: p 0 -> -B3, p 1 -> none, p > 1 -> +p), not the constants.

- **The step-6 targets are right on all 29 step-6 misses** (`coderkey.py`, step-6 coder: 29 differ, coder
  worse on 29, scratch `coderkey29.log`). `kgrid0.log`'s best 733 is not a measure: kgrid.py skips tiles with
  more than 8 k sequences; `kfam.py lin` (no skip) reproduces step 6's 1239 as the linear optimum.
- **Families that do not close it** (scratch `kfam1.log`): DN by run length 1239, partial-run zero credit 1239,
  DN per k 1239, UP per k 1242.
- **k rule (settled, 1267 of the 1267 tiles that had a kr-consistent parse; 1268/1268 with the kr fix below):
  the DC has its own decrement.** `kfam.py ddc 0` (scratch `kfam2.log`, `kfam3.log`): kp starts 16 (k 1 for the
  DC); after the DC kp -= DDC with DDC >= 15 (kp 0 or 1: k state reset to 0 after the DC); then zero at k 0:
  += 6; full run at k > 0: += 10; nonzero at k 0: -= 4; nonzero at k > 0: -= 14; clamp 0..80; k = kp >> 4.
  The 26 sets that reach 1267 all have UQ 6, UP 10, DQ 4, DN 14 (unique); only DDC varies (15..40). Without the
  clamp at 0 (`ddc -100`) best 1102: the clamp is real. `coder.P`: DDC 16.
- **kr rule (settled, 1268/1268): kr has its own scale, L = 8 (LS 3), and the DC sets it.** The one step-6 kr
  miss (DC unary 11) needs krp 22 right after the DC at LS 4 while unary 14/15 DCs need 33/34 (`krdcx.py`): not
  krp0 + vk at LS 4. At LS 3 with KRDN 1 every DC length gives one line: krp after the DC = vk + 3 (vk 10: 12..15
  allowed, 11: 14, 12: 15, 14: 17, 15: 18, 16: 19..23; 1268 tiles). Then vk == 0 -> krp -= 1, else += vk; kr =
  krp >> 3. The DC itself is read at kr 1 (krp0 8). Zero symbols do not move kr (`krfam.py`: DZ 0 best).
  `coder.P` (KLS 3, KRDC 3, krp0 8, LS 4, kp0 16, DDC 16, UQ 6, UP 10, DQ 4, DN 14) decodes **1268/1268** targets.
  Not separable on these data: whether the DC "sets" krp = vk + 3 or adds vk - 5 to krp0 8 (same numbers).
- **End test with the step-7 coder (`coderend.py`, all 34720 samples, scratch `coderend7.log`):** 123581 ok of
  296,000-odd substreams; counts < 8 pass 100%, 8..127 pass 75-85%, counts >= 256 still mostly fail (b9:
  1505/17605 pass, b12: 8063/79101). One state from the start of the stream is not right past the LP band.
- **Count < 16 exists:** Y count 6 occurs 18 times on sample-mdi-34720-1 p0 (`cnthist.py`): the right-edge
  tile has fewer macroblocks (W not a multiple of 256), so count is per tile width, not always 16.
- **LP layout (partly, from `yshow.py` on Y counts 17..64, sample-mdi-34720-1 p0, 10 tiles):** the first 16
  symbols are the 16 DCs exactly (DPCM; 6 of 10 equal dcsolve's DCs on every MB), count = index of the last
  nonzero + 1, and the next coefficients are **frequency-major**: index 16 + 16 (j - 1) + mb for LP
  coefficient j = 1..15 of macroblock mb (16 + 15 x 16 = 256 = end of DC+LP). Evidence: single nonzeros at
  21, 26, 20, 32 (one coefficient of one MB); a tile with count 48 whose 16 values 32..47 are all -1 (one LP
  coefficient across every MB) has every decoded DC 1 above dcsolve's (dcsolve fits a DC-only model, so an LP
  basis with a non-zero centre mean shifts its DC: expected, not an error); another with (16, -1), (32, -1),
  (48, -1) = j 1, 2, 3 of MB 0 and MB 0's DC 1 off. Count 192 (13 tiles) = 16 + 11 x 16 fits the same order.
  On textured tiles (count > 16) the decoded DC prefix is within +-1 of dcsolve's on 9464 of 28144 MBs
  (`ydcpre.py`): dcsolve is not a target there; the LP/HP must be rendered and scored (`xr.recon`).
- `ydecode.py`: every substream of a page decoded with `coder.P` into scratch
  `out/sample-mdi-34720-1-p0-dec.pkl` (208 bands; 25 decode errors, all in long streams).

### Open after step 7 (for the next agent)
1. LP scan and scale: build dclp from `ydecode.py`'s pickle (DC = cumsum of symbols 0..15; LP j at
   16 + 16 (j - 1) + mb), render with `xr.recon(dclp, ov=2)` (real arithmetic, DC scale step/G as in
   `coderkey.py`/`local.py`), score tiles whose 3x3 neighbourhood has Y count <= 256 (no HP), and fit for each
   coded j the xr input index (1..15; xr's ICT4x4 applies INVPERM to its input, so first render one unit
   coefficient per input index to see which spatial pattern each index is) and the LP step relative to DC.
   T.832's LP scan is adaptive; check whether 34720's is fixed (same j -> index on every tile).
2. Segmentation past 256: the end test fails on counts >= 256. Test a state reset at 256 (`coder.P` key
   `SEGS=(256,)`, kpS/krpS, also the DC-style rule at the segment start: DDC, KRDC) with `coderend.py` per
   count bucket (`coderend.py /m sample-mdi-34720-1 SEGS=...` needs a tuple parser: `ydecode.py` already
   evals overrides), then HP order: 3840 = 16 MBs x 15 blocks x 16, or 16 x 16 x 15; the count steps (5 on
   0x4cd36: 3324, 3319, ...; 4 on 0xd567) are the clue.
3. 0xd567 (count-8 chroma, Y DC prefixes), colour and chroma, the +-1 transform residue and edge filters:
   not reached (step-6 list items 2 and 4 stand).

## Step 8 (2026-11-23)
Page: sample-mdi-34720-1 p0 (0x4cd36) unless named. Scratch rebuilt (Docker runner, `pylib/`, key `.npy`,
`dcsolve.py ... 3.75 10` = step 5's numbers: 80.42% MBs, 661/1706 tiles; `dctarget.py` 1268 tiles; `coder.py` 1268/1268).
New probes: `lpfit.py` (Docker: LP index/step fit against the key, layouts `fm`/`mb4`/`r2`), `lastnz.py` (exact end
test), `segfit.py` (segment-rule grid on the tail test), `hpstart.py` (HP start offset search). `coder.py` gained
`SEGRST`, `SEGDC`, `SEGALIGN`, `FIRSTNZ` and the kr mode `tab:`; `coderend.py` parses tuples and takes `COMP=0`.

- **The tail test misleads; use the exact end test.** `coderend.py`'s test (no 1 bit after the last nonzero, < 16
  bits slack) rewards decoders that eat bits too fast: resets at sub-band edges 16/32/48/64/128/192/256 raised its
  pass rate (b7 594 -> 149 fails, scratch `segs1.log`, `segfit1-3.log`) but on `lastnz.py` (last nonzero at exactly
  count - 1, the step-7 meaning of count) the same resets drop DC+LP tiles from 38/82 to 1..17/82. Resets inside
  DC+LP are ruled out; DC and LP are one stream with one state.
- **k clamp (settled): KPMAX >= 112, set 128.** 80 capped k at 5; DC+LP tiles 38/82 -> 66/82 at 112, 128, 160, 1000
  alike (`lastnz1.log`). Hand check: two tiles whose bits after the DC are `000000000000 1 001111 1` and
  `... 1 001011 1` (counts 187, 183) need k 6 for the partial run (run 15 vs 11 = the count difference 4).
- **kr update (settled on DC+LP): vk = 0 -> krp - 1; vk >= 1 -> krp + (vk - 1)** (`KRMODE='tab:0,1,2,3,4'`;
  step 7's +vk could not be told apart on DC data). DC+LP-only Y streams **81/81** exact; `full` 66, `half` 76 of
  the same set; DC targets still 1268/1268 (`lastnz3-5.log`). `coder.P` now holds KPMAX 128 and this kr mode.
- **LP layout fm confirmed on one tile by hand:** nonzeros at 31, 47, 63, 111, 127, 159, 175, 207 = MB 15 of
  j 1, 2, 3, 6, 7, 9, 10, 12 (an object at the tile's right edge); edge tile t18 (W 4676 = 18 x 256 + 68) has fewer MBs.
- **LP index and step (partly, `lpfit.py ... strict fm k128`, scratch `lpfit3.log`).** Unit coefficients through
  `xr.recon`: xr input index i is the 4x4 raster position, x frequency i % 4, y frequency i // 4 (so T.832's
  raster position, after its InvPermute). Only 13 centre tiles have a 3x3 neighbourhood with counts <= 256 and no
  chroma; on them: j 1 -> i 1 (x1 y0), step 0.966 DC steps; j 2 -> i 4 (x0 y1), 0.977 (runner-up SSE x1.23, x1.13);
  j 3 -> i 5 (x1 y1) but step -2.47 and j 5, 12, 14 also land on i 5: too few nonzeros for j >= 3. The global map
  is best on 20 of 21 (tile, j) cases (same index on every tile: fixed, not T.832's adaptive scan, as far as
  measured). Pixels within 1: DC only 90.0% -> DC+LP 99.0%, 7 of 13 tiles within 1 everywhere. (With the old
  coder, `lpfit1.log`/`lpfit2.log`, the fit was noise: those LP decodes were wrong.) The `hp` mode (neighbours with
  HP, their HP left out, 3 px border dropped; 19 tiles, `lpfit4.log`) does not hold: DC+LP renders no better than
  DC only (88.5% vs 88.9% within 1) and the map is best on only 15 of 53 cases; only j 2 -> i 4 (0.90) repeats.
  So unrendered HP next door reaches further than the 2 px of the second-level overlap; LP fitting needs HP decoded.
- **HP start (settled): a fresh stream on the next byte boundary after the LP's last bit.** `hpstart.py`: decoding
  count - 256 symbols from byte offsets -3..+3 around the LP end, exact passes 74, 66, 82, **313**, 65, 58, 52 of
  1872 (the ~65 elsewhere is chance). The pad bits before that boundary are 0 on most tiles (7 pad bits: 122 of
  199 zero, chance 1/128), so the LP decode is right on most HP tiles. Best rule there: `SEGS=(256,) SEGALIGN=1`
  with the start state kp0 16, krp0 8 and the DC rules on its first symbol: 305/1635 (counts 2048..4095) exact
  (`lastnz6.log`, `lastnz8.log`); align 16 183, kpS 0 145, krpS 0 or 16 77/58, SEGDC 0 127; further aligned
  sub-segments (pyramid 512/768/1024/2048/3072, every 256, 1024 or 2048) all lower (`lastnz7.log`).

### Open after step 8 (for the next agent)
1. HP coder: start known (byte-aligned fresh stream), rule not. Fit it on HP tiles whose LP pad bits are 0 and
   >= 3 (LP surely right; ~700 tiles of p0) with `lastnz.py`-style exact passes; candidates: the DC rules firing
   on the first nonzero (`FIRSTNZ=1`, added, not run), other UQ/UP/DN/DQ/kp0 inside HP only, a sign/magnitude
   variant. Then the HP order (count steps 5 on 0x4cd36, 4 on 0xd567; 3840 = 15 x 256) by rendering.
2. LP j >= 3 index and step: more tiles once HP decodes (then `lpfit.py ... hp fm` uses neighbours with HP);
   check the fm layout against `mb4`/`r2` (in `lpfit.py`, not yet run with the new coder).
3. 0xd567: `coderend.py` cannot judge it (white DC tiles carry ~50 bits of slack); use `lastnz.py` there.
4. Step-7 list item 3 stands (colour, chroma, transform residue, edge filters).

## Step 9 (2026-11-23)
Page: sample-mdi-34720-1 p0 (0x4cd36). New probe `hpfit.py` (plain python3): HP streams whose LP pad bits are 0 and
>= 3 (`MINPAD`), HP decoded alone from the byte after the LP, `lastnz.py`'s exact end test; env `LZMIN` keeps streams
with at least that many leading 0 bits, `WHOLE=1` decodes the whole stream. 720 of 1872 HP tiles kept; 665 have HP
count (count - 256) 2048..4095. `coder.P` defaults unchanged (DC+LP-only streams still 81/81, `lastnz.py`); new test
keys `FZK`, `LUP`, `LKP`, `LRN`, `FNZA` (coder docstring). One-off views in scratch only (density, phase, k-sequence
search). Logs: scratch `hpfit1-16.log`.

- **HP order (measured from the passing decodes, not yet rendered): four groups, 3 + 4 + 5 + 3 coefficients, each
  block-major over the tile's 256 4x4 blocks.** Nonzero density of 190 passing decodes per 256: bands 0-2 one level,
  3-6 higher, 7-11 lower, 12-14 almost empty (bands 12-14: 351 nonzeros of 74,000). Inside 0..767 density repeats
  with period 3 (i % 3 == 0 densest, 5984 / 2665 / 1359), in 768..1791 period 4 (14330 / 4637 / 868 / 937), in
  1792..3071 period 5 (9277 / 1242 / 996 / 91 / 85), 3072..3839 empty. So index = group start + block x group size +
  coefficient. This explains the count steps: the last nonzero is coefficient 0 of group 2 (count - 257 = 1792 +
  5 x block), common HP counts 3063, 3068, 3058 = blocks 254, 255, 253; on 0xd567 (steps 4) the last nonzero would
  sit in group 1. Which 4x4 position each coefficient is, and the block order (raster or MB-major), are open.
- **HP start state confirmed: kp0 16, krp0 8.** kp0 0/8/24/32/48/64/96 give 20..92 against 175; UP 10 sharp (9: 15,
  11: 6); a reset at the group boundaries 768/1792/3072 lowers it (25..46); state carried from the LP lowers it (35..80).
- **First nonzero: the DC rules fire on the HP's first nonzero (`FIRSTNZ=1`), DDC exactly 16** (14: 90, 16: 539,
  32: 199, with FZK 20 below). KRDC 0..6 alike.
- **A leading full run changes the state differently: kp after the first symbol's full run is 20 or 21
  (`FZK=20`): 190 -> 519/720; with KPMAX >= 144 (k reaches 9 in HP): 539/720** (FZK 18/19: 194, 22/23: 199,
  `LUP=4` for every leading run: 264). By first bits: HP streams starting with 1 pass 97/105; with 1..6 leading 0
  bits 225/240 pass; with >= 7 leading 0 bits 2/111.
- **Streams with >= 8 leading zero runs are right except for 16 extra zeros.** Phase of the period-3/4/5 pattern:
  those decodes sit 16 positions late (shift 28 vs 12 on passing ones, 79 tiles); decoding count + 16 symbols passes.
  Making the 8th leading run 16 zeros instead of 32 (`LRN`, or the 7th 0) passes 85/87 of them (`LZMIN=8`). So the
  leading-run k sequence is k 1,1,1,2,3,3,4,4,5,6,6,7,8 (runs 2,2,2,4,8,8,16,16,32,64,64,128), FZK's is
  1,1,1,2,3,3,4,5,... A linear kp from symbol 2 fits every bound only with UP 10 and kp 18 or 19 after the first run
  (kp 16 = k 1 for the first), but FZK 18 scores 206 (`FNZA`, kp after the first nonzero from k alone, does not rescue it:
  58..205): the fraction kept past the first nonzero matters, so the rule is not found yet.
- **Together (FZK 20, 8th leading run 16, KPMAX 1000): 633/720 on p0 (b12 600/665); on sample-mdi-34720-2, every
  page, 412/592 against 34/592 with `coder.P`** (scratch `hpfit17.log`): the shape holds on a second sample; it is a
  measured patch, not the rule.

### Open after step 9 (for the next agent)
1. HP leading-run rule: find one rule giving the k sequence 1,1,1,2,3,3,4,4,5,6,6,7,8 for runs before the first
   nonzero AND FZK 20's state after the first nonzero for streams with 1..6 leading runs (539/720 with FZK 20; FZK 20 plus
   the 8th leading run forced to 16, `LRN=(None,)*7+(16,)`, 633/720). Try: kp 18 after the first run plus a different DDC on the first nonzero; UP per k in
   the leading region; a kp reset at the first nonzero to a value from the run count. `hpfit.py` + `LZMIN`.
2. Then the rest: tiles with HP count < 2048 (edge tiles, count 1405 x 33 on p0: their LP/HP sizes depend on the
   MB count, not 256/3840) and second page/sample confirmation.
3. HP order by rendering (`xr.recon` against the key): group g's coefficient c -> 4x4 position, block order. Not run.
4. Step-8 items 2-4 stand.

## Step 10 (2026-11-23)
Pages: sample-mdi-34720-1 p0 (0x4cd36) unless named; sample-mdi-34720-2 p0, p1 for confirmation. Scratch rebuilt
(Docker runner, `pylib/`, key `.npy`, `dcsolve.py ... 3.75 10`: 80.42% MBs, 661/1706 tiles; `dctarget.py` 1268 tiles;
`coder.P` before this step: 1268/1268 DC targets, 81/81 DC+LP streams). New probe `hplead.py` (per number of leading
full runs r, which kp after the first nonzero lets the HP stream pass); `hpfit.py` gained env `NOEDGE`; `coder.py`
gained test keys `K1`, `NZKP`. Logs: scratch `hplead1-3.log`, `hpfit-*.log`.

- **HP leading-run rule (settled on the end test): kp0 8 and the first symbol coded with k >= 1 (`K1=1`), no DDC:
  every nonzero takes DN 14, every full run UP 10.** `hplead.py` with the leading k sequence 1,1,1,2,3,3,4,4,5,6,6,7,8
  (kp after the first run 18): the kp after the first nonzero that passes is exactly 10r - 6 for r = 1..13 leading runs
  (4, 14, 24, ..., 124; each value and the next odd one, never others; 16..92 streams per r) and 0 for r = 0. That is
  kp before the nonzero 10r + 8 minus DN 14, and 16 - 16 for r = 0, so one rule covers both: the stream starts at kp 8
  (k 0) but its first symbol is coded at k 1; a first full run then gives 8 + 10 = 18, a first nonzero 8 - 14 -> 0.
  On the DC stream the same rule equals kp0 16 + DDC 16 (DC first symbol nonzero: 0 either way), so DDC goes.
  Scores (HP alone, `hpfit.py`): p0 671/720 (old patch FZK 20 + 8th run 16: 633; FZK 20: 539; `coder.P` before: 175);
  sample-mdi-34720-1 all pages without edge tiles (`NOEDGE=1`) 858/930 (patch 813); sample-mdi-34720-2 all pages 465/592
  (patch 412), without edge tiles 416/465 (patch 375). Replaces `FZK` and `LRN`.
- **KPMAX 160 (k up to 10): 136: 606, 144: 650, 160..1000: 671.** DC and LP are blind to it (1268, 81/81 at 128..1000).
- **KRDC fires on the first nonzero (`FIRSTNZ=1`):** p0 671 vs 666 without; sample-mdi-34720-2 465 vs 421; KRDC 3 best
  there (0: 453, 2: 454, 4: 448, 6: 429).
- **`coder.P` defaults changed:** kp0 8, K1 1, KPMAX 160, FIRSTNZ 1, DDC removed. Re-checked: DC targets 1268/1268,
  DC+LP-only streams 81/81 (`lastnz.py ... 17 255`), HP 671/719 (`hpfit.py` now keeps 719: one LP decode changed with
  KPMAX); the whole stream with `SEGS=(256,) SEGALIGN=1` gives the same 671.
- **sample-mdi-34720-2 p1's misses are mostly edge tiles:** its DC+LP streams pass 112/135 at count 128..255 because
  count 143 fails on 14 of 60 and 192 on 9 of 16, and 14 and 9 of those tiles are the band's last (right-edge, W 2539 =
  9 x 256 + 235) tile. HP without edge tiles: p0 314/348, p1 102/117. Edge tiles stay open.
- **Rendering (`hprender.py`, Docker; input `ydecode.py ... 'SEGS=(256,)' 'SEGALIGN=1'`, tag `hp`).** Usable tiles: decode
  passes the exact end test (count 16 as is), not the band's last tile. Centre tiles: HP present, all 8 neighbours usable.
  Every slot (LP j 1..15, HP group g coefficient c) gets its 4x4 position i (xr input index) and scale by coordinate
  descent against the key. The page is in colour (40% of key pixels have |R - B| > 2) and chroma is not decoded, so the
  key's luma matters: DC-only SSE on the 298 centre tiles (1.13M pixels) with G 1.27e9, (R + 2G + B) / 4 2.33e8, BT.601
  2.44e8; `KEYY=cocg` used below. Pixel scores on colour tiles stay low (19% within 1) because chroma is missing; the
  16 grey centre tiles (`GREY=1`, 35826 pixels): DC only 84.1% within 1, DC + LP + HP 97.3% (scratch `hprender5.log`).
- **LP positions (settled by rendering): LP j 1..15 -> xr index 1, 4, 5, 2, 6, 8, 9, 3, 7, 10, 12, 13, 11, 14, 15**
  (j 3..15 new). The same 15 positions win on G, cocg and 601 keys (298 colour centre tiles; runner-up SSE drop under 6%
  of the winner's for every j) and on the 16 grey tiles (j 1, 4, 8 runner-up under 2%; the others have few nonzeros).
  It is a permutation of 1..15: every j a different position. Signs: the fitted scale is negative exactly where one of x,
  y is >= 2 and the other < 2 (i 2, 3, 6, 7, 8, 9, 12, 13), positive elsewhere; so those positions are negated against
  xr.py's basis (a convention of the transform as written, to be folded in). Step on grey tiles: |scale| 0.84..1.57
  DC steps (j 1 0.89, j 4 0.95; the larger ones on few nonzeros): about the DC step (step 8: j 1 0.97, j 2 0.98).
- **HP coefficient order = the LP order, group by group** (colour tiles, cocg): g 0 c 0..2 -> i 1, 4, 5; g 1 -> 2, 6, 8, 9;
  g 2 -> 3, 7, 10 then (weak) 2/12, 10; g 3 -> 11, 14, then (weak) 4/9. The strong slots (SSE drop > 1e5) all land on
  the LP order's positions: LP j 1-3 = {1, 4, 5}, j 4-7 = {2, 6, 8, 9}, j 8-12 = {3, 7, 10, 12, 13}, j 13-15 = {11, 14,
  15}: the 3 + 4 + 5 + 3 groups are the same scan cut in four. The three weak slots (g 2 c 3, c 4, g 3 c 2; SSE drops
  2e3..1e4, the near-empty bands of step 9) were weak with the wrong block order; with the Hilbert order below they
  land on 12, 13, 15 as the scan predicts. Same signs as the LP.
- **HP block order, first pass: MB-major (16 blocks per MB, MBs left to right), not a 64 x 4 raster over the tile**
  (the in-MB order is the Hilbert curve below; mbf was only the best of the simple orders).
  SSE (1 sweep, cocg, scratch `hprender6.log`): mbf 1.609e8, mb 1.623e8, mbc 1.667e8, ras 1.686e8, rasf 1.686e8
  (ras's HP slots add almost nothing, so ~1.69e8 is the LP-only level); with ras the HP slots drop SSE by < 2e4 each, with mb/mbf by up to 2.4e6. Inside the
  MB, rows top-down in the image (`mbf`) beat bottom-up (`mb`) on every strong slot (H 1,0: 2.45e6 vs 1.91e6).
- **HP block order inside the MB: a Hilbert curve over the 4x4 blocks** (env `BLK`, scratch `hprender8.log`): with the
  LP fitted and one HP slot at a fixed position, each in-MB block index r (0..15, block k = 16 mb + r) is placed on each
  of the 16 blocks and scored alone. Four slots (g 1 c 0 at i 2, g 2 c 0 at i 3, g 0 c 0 at i 1, g 1 c 1 at i 6) pick the
  same block for every r, in plane orientation (x right, y up from the band's bottom row):
  r 0..15 -> (0,0) (1,0) (1,1) (0,1) (0,2) (0,3) (1,3) (1,2) (2,2) (2,3) (3,3) (3,2) (3,1) (2,1) (2,0) (3,0).
  SSE drop per r 0.7e6..2.9e6, runner-up/winner 0.02..0.68 (g 0 c 0 under 0.05 on every r). Order `hil` in `hprender.py`.
- **Scored with the Hilbert order (settled by rendering): HP index h = group start + size x (16 mb + r) + c, block r on
  the Hilbert curve, coefficient c of group g at scan entry (0, 3, 7, 12)[g] + c of the LP scan (scan 1, 4, 5 | 2, 6, 8, 9 | 3, 7, 10, 12, 13
  | 11, 14, 15).** Colour centre tiles (298, cocg key, 2 sweeps, scratch `hprender9.log`): SSE 2.33e8 DC only, 1.61e8
  with mbf, **2.63e7 with `hil`**; every one of the 15 HP slots lands on its scan position (runner-up/winner 0.001..0.16;
  the last, g 3 c 2, has an SSE drop of only 888). Grey centre tiles (16, key G, `hprender10.log`): SSE 54191 (mbf) ->
  11220 (hil), pixels within 1 97.3% -> 98.6% (exact 68.6%; DC only 84.1% / 59.6%).
- **HP step about 1.2..1.4 DC steps, LP about 0.6..1.2 (not settled).** HP |scale| on colour tiles: g 0 1.34..1.45,
  g 1 1.08..1.33, g 2 0.78..1.47, g 3 0.97..1.08; on grey tiles 1.33, 1.39, 1.16 (the three slots with data). LP |scale|
  with the HP rendered: colour 0.61..0.95, grey 0.66..1.62 (j 1 0.89). The fit is per slot on a colour page whose chroma
  is not decoded, so these are not a dequantiser rule yet; the per-position spread (x or y >= 2 smaller on colour) may
  be the transform's per-position gain or chroma leakage.

### Open after step 10 (for the next agent)
1. Dequantiser: one HP step and one LP step relative to the DC (or a per-position table), fitted on grey tiles of a grey
   page (sample-mdi-34720-2, or a grey area); `hprender.py` with `GREY=1` gives 16 centre tiles on sample-mdi-34720-1 p0
   only. Then fold the sign pattern (negative where exactly one of x, y >= 2) into xr.py's basis and re-score pixels.
2. Colour: chroma streams (C1, C2: 4:2:0, 1024 coefficients per tile, step 6) and the colour transform; the colour
   tiles score 39.5% within 1 on the cocg key with Y alone (`hprender9.log`), so the key cannot judge Y finer there.
3. Edge tiles (right edge: HP count 1405 x 33 on p0, sample-mdi-34720-2 counts 143/192 failing DC+LP): their LP/HP
   layout with fewer MBs; then 0xd567. Not started.
4. HP coder: 671/719 pass on p0; the ~7% left (and 89% on sample-mdi-34720-2 without edges) not looked at: some are
   wrong LPs that pass the 3-bit pad filter by chance (MINPAD 6 on sample-mdi-34720-2 p0: 149/155).
5. Confirm the HP order and LP positions on sample-mdi-34720-2 by rendering (run `ydecode.py` with SEGS, `dcsolve.py`,
   `hprender.py ... hil`); not run.

## Step 11 (2026-11-23)
Pages: sample-mdi-34720-2 p1 (0x4cd36, a grey page: 0.55% of key pixels with |R - B| or |R - G| > 2) and the 16 grey
centre tiles of sample-mdi-34720-1 p0 (0x4cd36); sample-mdi-34720-2 p0 (colour; 1 grey centre tile) for the order check.
Scratch rebuilt (Docker runner, `pylib/`, key `.npy` for the three pages, `dcsolve.py ... 3.75 10`: sample-mdi-34720-1 p0
80.42% MBs / 661 of 1706 tiles, sample-mdi-34720-2 p0 79.25% / 209 of 463, p1 81.30% / 737 of 1365; `dctarget.py`
1268 tiles; `ydecode.py ... 'SEGS=(256,)' 'SEGALIGN=1'` pickles for all three). `coder.P` unchanged and re-checked: DC
targets 1268/1268, DC+LP-only streams 81/81 (`lastnz.py ... 17 255`), HP 671/719 (`hpfit.py`). New probe `dqfit.py`;
`xr.py` gained `SIGNS` (default on, below). Logs: scratch `dqfit1-4.log`, `kfit1.log`, `pertile1-2.log`, `noclip1.log`,
`resbin1.log`, `hprender-*.log`.

- **Sign convention folded into xr.py (`xr.SIGNS`, default True): the inputs at the 8 positions where exactly one of x,
  y is >= 2 (i 2, 3, 6, 7, 8, 9, 12, 13) are negated before the transform, in the DC/LP array and in every HP block.**
  With it every fitted step is positive: all 30 slots on sample-mdi-34720-2 p1 (`hprender.py ... hil`, fit with free
  sign), all 15 LP slots on sample-mdi-34720-2 p0 (colour, cocg). Seen per axis: 34720's basis at frequencies 2 and 3
  is T.832's negated (so a product of two such axes is unchanged). Pixels before / after (free per-slot steps, same
  positions): sample-mdi-34720-1 p0 grey 98.6% / 98.6% within 1 (68.6% / 68.8% exact); sample-mdi-34720-2 p1 95.2% /
  95.3% (23.5% / 23.5%): a convention, it changes no pixel. `hprender.py`, `lpfit.py`, `local.py` and `dqfit.py`
  now see the folded basis (`xr.SIGNS = False` gives the old one); DC-only probes are blind to it.
- **`dqfit.py`:** positions and HP order fixed to step 10's (LP j -> scan[j - 1]; HP (g, c) -> scan[(0, 3, 7, 12)[g] +
  c]; blocks MB-major on the Hilbert curve); each slot is one column of pixel contributions on the centre tiles (same
  tiles and key as `hprender.py`), so any dequantiser linear in the coded value is a grouping of columns, scored from
  their Gram matrix; nonlinear factors by grid. Steps are in DC steps (3.75 grey / xr's DC gain).
- **Dequantiser (working rule; fitted on sample-mdi-34720-2 p1, 32 grey centre tiles, 130175 pixels, plus the 16 grey
  tiles of sample-mdi-34720-1 p0, 35826 pixels): coefficient = coded value x DC step x s x f(x) f(y), with s = 1 for LP
  and s = 1.4615 for HP, f = (1, 1, 0.80, 0.92) for frequency 0, 1, 2, 3 of each axis.** 1.4615 is not fitted: it is the
  DC gain of one overlap level in xr.py (G(ov 2) / G(ov 1) = G(ov 1) / G(ov 0) = 1.4615); DC and LP pass both overlap
  levels, HP only the second, so the rule reads "one step for every band, in the units of the band's own path". The
  free HP / LP ratio comes out 1.463 (`sep`, 4 constants: LP 0.998, HP 1.461) and the overall scale with the ratio
  fixed 0.999 (`sepg`). SSE (two pages together; sample-mdi-34720-2 p1 within 1 / sample-mdi-34720-1 p0 within 1):

  | model | constants | SSE | vs free | p1 w1 | p0 w1 |
  |---|---|---|---|---|---|
  | free (one step per slot) | 30 | 326491 | 0 | 95.32% | 95.94% |
  | pos (a 15-entry table shared by LP and HP, HP = 1.50 x LP) | 16 | 329403 | +0.9% | 95.37% | 95.59% |
  | sep (LP, HP steps; f2, f3) | 4 | 353767 | +8.4% | 95.06% | 95.98% |
  | sepg (f2, f3; HP = 1.4615 LP) | 2 (+1 scale = 0.999) | 353771 | +8.4% | 95.06% | 95.97% |
  | clsm (factor by how many of x, y >= 2: 1, 0.88, 0.68) | 4 | 362782 | +11% | 94.97% | 95.66% |
  | one (LP 0.872, HP 1.405) | 2 | 448857 | +37% | 94.10% | 94.33% |

  `pos` fits within 1% of the free fit, so the per-position factor belongs to the position, not to the band: LP and HP
  share it. Table (`pos`, LP units, rows y 0..3, columns x 0..3): `- .97 .79 .96 | .95 1.03 .91 1.01 | .75 .84 .65 .64 |
  .98 .90 .67 .79`; separable f(x) f(y) misses mostly (2,1) .91 vs .80, (3,2) .64 vs .74 and (3,3) .79 vs .85. The free
  fit's own steps on sample-mdi-34720-1 p0 (16 tiles, LP only plus 3 HP slots) agree on the well-covered positions (i 1
  .93/.97, 5 1.04/1.03, 9 .88/.84, 10 .65/.65, 14 .72/.67) and not on i 2, 3, 4 (.98, 1.64, 1.23: few nonzeros).
- **The factors are gains of xr's basis, not a different basis shape** (`KFIT=1`, sample-mdi-34720-2 p1): each HP slot's
  8x8 pixel kernel fitted freely (64 unknowns, others at `pos`) gives the same gain as xr's kernel (i 1 1.43 vs 1.46,
  i 4 1.42 vs 1.42, i 5 1.60 vs 1.55, i 2 1.07 vs 1.17) and only 1..3% more SSE drop on the three strong slots (6..18%
  on the next four, noise on the weak ones). So xr's basis is right and the factor is a per-position weight (or a scale
  difference in the encoder's transform that xr's lifting does not have); its source is open.
- **Per tile (`PERTILE=sep`): on sample-mdi-34720-2 p1 the rule holds tile by tile** (LP median 0.99, HP median 1.46,
  10..90% 1.43..1.58 over 32 tiles). **On sample-mdi-34720-1 p0 it does not:** HP 1.37..1.44 on 4 tiles but 1.15..1.22
  on 8 adjacent tiles (bands 189..196, tile 1) and 1.29 on 3 (bands 1..3, tile 1), with LP 0.94..1.04 on all; the same
  with only key 12..243 pixels (`MARGIN=12`), so not a clipping bias. That is why p0's own free fit (98.6% within 1)
  beats the shared rule there (96.0%). A per-tile or per-area HP step (as T.832's per-macroblock quantiser index) is a
  working hypothesis, not looked for in the bytes.
- **DC step 3.73, not 3.75 (working):** a free DC scale comes out 0.995 on sample-mdi-34720-2 p1 and 0.998 on
  sample-mdi-34720-1 p0 (`+dc`); with it (`sepg+dc`) exact pixels go from 23% to 84% on p1 and 65% to 75% on p0,
  within 1 95.6% / 96.1%. p1's centre tiles are mostly white paper (key 250..255: 89934 of 130175 pixels), where the
  DC is about 34 and 0.5% is 0.6 grey. Rounding is nearest: truncation (`RND=0`) loses 20 points of exact pixels. A free
  pixel offset or a dead-zone term per band (`+off`, `+dz`) does not hold across the two pages.
- **sample-mdi-34720-2 p1's dark pixels are not rendered** (`RESBIN=free`): rms of key - render 1.05 at key 250..255,
  1.58 at 244..250, but 5.1 at 224..244 and 7.5..11 below (2834 pixels, the strokes on white); sample-mdi-34720-1 p0's
  grey tiles (key 160..250) have rms 0.5..0.9. So the p1 numbers above rest on the paper and the edges of the strokes;
  what goes wrong inside the strokes is open (wrong HP values that pass the end test, large magnitudes, or clipping
  inside the transform).
- **Scan and HP order confirmed on sample-mdi-34720-2 by rendering (`hprender.py ... ras,mbf,hil 2`; free position and
  sign per slot):** p1 (grey, key G, 32 centre tiles): SSE 3.00e6 ras, 2.83e6 mbf, **3.07e5 hil**; p0 (colour, key
  cocg, 79 centre tiles, 323047 pixels): 3.19e7 ras, 3.09e7 mbf, **5.16e6 hil**. With `hil` every LP j 1..15 and every
  HP (g, c) of both pages lands on its scan position (1, 4, 5 | 2, 6, 8, 9 | 3, 7, 10, 12, 13 | 11, 14, 15), runner-up /
  winner at most 0.11 (p1) and 0.07 (p0); all steps positive with `xr.SIGNS`. The free HP steps of the colour page match
  the grey page's slot by slot (g 0: 1.43, 1.40, 1.54 vs 1.46, 1.41, 1.63; g 1: 1.15, 1.28, 1.18, 1.34 vs 1.12, 1.29,
  1.10, 1.31). sample-mdi-34720-1 p0 grey re-run with the folded basis: 98.56% within 1, 68.56% exact, steps positive.

### Open after step 11 (for the next agent)
1. Source of the per-position factors (f2 0.80, f3 0.92, or the `pos` table): a weight table in the format, or a scale
   of the encoder's transform; T.832 has neither. The separable rule is 8% above the free fit (`pos` 1%); try a rule from
   the transform's own lifting gains before calling it a table.
2. HP step per tile: 1.46 on every tile of sample-mdi-34720-2 p1, 1.15..1.30 on 11 of 16 grey tiles of sample-mdi-34720-1
   p0 (bands 189..196 and 1..3, tile 1; `pertile2.log`). Look for a per-tile or per-MB quantiser choice in the bytes
   (T.832 has per-MB LP/HP quantiser indices) before treating it as noise.
3. DC step 3.73 vs 3.75 (0.5%, `+dc`): pin it against 0x4cd36 = 314678 (4.8016 in 16.16) and xr's DC gain.
4. Dark strokes on white (sample-mdi-34720-2 p1, key < 244: rms 5..11 levels, `resbin1.log`): not rendered; check those
   tiles' HP values (end test passes) and clipping inside the transform.
5. Still open from step 10: colour (chroma streams, colour transform), edge tiles, 0xd567, the HP coder misses.

## Step 12 (2026-11-23)
Pages: sample-mdi-34720-2 p1 and the 16 grey centre tiles of sample-mdi-34720-1 p0 (as step 11); for the flat-area pin
every 0x4cd36 page with a key (10 pages of 5 files) and 10 0xd567 pages of 5 files. Scratch rebuilt as in step 11 and
re-checked before new work, all equal to step 11: `dcsolve.py ... 3.75 10` 80.42% / 661 of 1706 (sample-mdi-34720-1 p0),
79.25% / 209 of 463 (sample-mdi-34720-2 p0), 81.30% / 737 of 1365 (p1); DC targets 1268/1268; DC+LP streams 81/81; HP
671/719; `sepg` row SSE 353771 (333059 + 20712), within 1 95.06% / 95.97%. New probes `dcflat.py`, `ridge.py`, `hptile.py`,
`tailbits.py`; `dqfit.py` gained env `DCSCAN` and `PTILE`. Logs: scratch `dcflat1-4.log`, `dcscan1-4.log`, `ridge0-1.log`,
`pertile1-2.log`, `hptile1.log`, `tailbits1.log`.

- **Flat areas fix the DC-to-pixel map up to one trade-off (settled):** `dcflat.py` takes every macroblock whose 3x3
  neighbourhood is DC-only with one decoded DC d and reads the key's central 8x8. On the ten 0x4cd36 pages, 3427072 pixels
  at d 22..34 (no flat area darker than d 22 exists in the media): **every d has exactly one key level** (22 210, 23 214,
  24 218, 25 221, 26 225, 27 229, 28 233, 30 240, 31 244, 32 248, 33 251, 34 255); on 0xd567, d 189 -> 251 (197568 px,
  98.7%), 195 -> 254 (2944 px, 100%), 196 -> 255 (lone-DC tiles). **3.75 with nearest rounding is ruled out** (d 22, 25,
  26, 30 and 33 come out one level high: 58% of flat pixels). With pixel = round(128 + c + d s) and s proportional to the
  header at 48 (both header values at once), the levels allow a narrow ridge from (c 0, s 3.73438..3.73666) to (c -0.5,
  i.e. truncation, s 3.75000..3.75143) and on to (c +0.5, s 3.71875..3.72000); the flat data cannot pick a point on it
  (`ridge.py`; window 0.0012..0.0023 wide along the ridge). Step 4's floor(128 + 3.75 d) is the ridge's c -0.5 end.
- **Two simple arithmetics lie on the ridge (working; neither settled):** (A) nearest rounding, s = header x 7/9 / 65536
  (3.734582; 0xd567 0.648358); (B) truncation, s = header / 65536 / 1.28 = header x 25/32 / 65536 (3.751254; 0xd567
  0.651252). Both render all 3.43M 0x4cd36 flat pixels and the 0xd567 levels exactly. Against xr's DC gain G = 0.13350653
  (= 1/16 x (19/13)^2, two overlap levels): (A) Q = s / G = 27.973 = header x 5.826, (B) Q = 28.098; **an integer Q x G
  is ruled out** (Q 28 needs c about -0.1 on 0x4cd36 and gives a non-integer 4.86 on 0xd567), and no power of two or
  plain G product of the header lands on the ridge. The fitted 0.995..0.998 of step 11 is this ridge seen with c = 0:
  the free scale moved along it. A third, numerological, point at c 0: s = header x (1 + sqrt 2)^2 x G = 3.736288 (inside);
  it and (A) differ only at d +-17 (191 vs 192).
- **Pixels with the pinned step (`DCSCAN`, LP/HP constants refitted, DC fixed; sample-mdi-34720-2 p1 / sample-mdi-34720-1
  p0 grey tiles):** `sepg` (A) exact 88.73% / 85.49%, within 1 95.54% / 96.14%; (B) exact 88.89% / 87.05%, within 1
  95.56% / 96.07%; old 3.75 nearest 23.46% / 64.64%, within 1 95.06% / 95.97%. `free`: (A) 89.08% / 85.91%, w1 95.83% /
  96.20%; (B) 89.21% / 86.96%, w1 95.81% / 96.11%. Along the ridge (`ridge1.log`) p1 does not move (88.98..89.05%
  exact) and p0 goes from 84.8% (c +0.3) to 86.9% (c -0.5) exact while its SSE goes the other way (18618 -> 20378), so
  the textured tiles do not decide it either: the residual is the LP/HP model, not the DC.
- **No per-tile HP step (settled for these pages): step 11's 1.15..1.30 on sample-mdi-34720-1 p0 is an artefact of
  fitting the per-position factors on that page alone.** Step 11's `PERTILE=sep` took f2, f3 from p0's own fit (0.90,
  1.20 here: p0's centre tiles are LP with three HP slots, so its factors are set by the LP). With the factors fitted on
  both pages (`PTILE=all`, f 0.80, 0.92; `pertile2.log`) p0's 16 tiles give HP 1.31..1.44 (median 1.37, 10..90%
  1.32..1.44), the 11 "low" tiles 1.31..1.42, beside p1's 1.46 (unchanged, 1.43..1.58). Slot by slot the free steps
  already agreed across the pages (p0 / p1: i 1 1.32 / 1.46, i 4 1.38 / 1.41, i 2 1.16 / 1.12): the low tiles' HP is
  slot i 2 = (x 2, y 0), whose step is 1.4615 x f2.
- **The 11 low tiles are two measurements, not eleven (`hptile.py`, `hptile1.log`):** all have count 1661 (HP 1405) and
  their HP streams are byte-identical in two groups (bands 190..196: four +1 at HP g 1 c 0 = i 2, macroblock 9, blocks
  10, 11, 12, 15; bands 1..3: the same plus four +1 at i 1; band 189: one +1 at i 1 and the four at i 2), i.e. one
  repeated vertical feature. Every HP value on p0's centre tiles is +-1 (1..8 per tile).
- **Ruled out in the bytes (`tailbits.py`, `tailbits1.log`; sample-mdi-34720-1 p0, sample-mdi-34720-2 p0, p1):** no field
  is left for a quantiser choice per tile or per macroblock. The tile is a u16 length and three (u16 length, u16 count,
  bits) substreams, consumed exactly (113564 tiles, MDI-FORMAT §10); the strip header has no per-band field. On every Y
  stream that passes the exact end test (1470, 642 and 968 streams) the bits after the last codeword are 0..7 zero bits
  to the byte (nonzero tails occur only with tails of 9 bits or more: 21, 1 and 2 streams, i.e. wrong decodes that pass
  by chance); the LP -> HP pad bits are uniform 0..7 and zero on every tile (21 and 4 nonzero on p0 / colour p0, the
  same kind). In-stream symbols: the coder parses the DC targets 1268/1268, the DC+LP streams 81/81 and HP 671/719 with
  no symbol between the DC, the LP and the HP segments, so a per-macroblock index (T.832's LP/HP QP index in the
  macroblock header) would have shown as a misparse at every macroblock of a passing stream. A per-tile or per-MB step
  hidden in the coded values themselves (a mapping, not a field) is not excluded, but nothing in the fits asks for one.
- **Left from step 11's per-page gap:** p0's own `free` fit (98.6% within 1) still beats the shared rule (96.0%); with
  the HP step shown page-wide, the difference sits in the LP per-position factors (p0 alone 0.90, 1.20 against 0.80,
  0.92), i.e. open item 1.

### Open after step 12 (for the next agent)
1. DC map: a point on the ridge (`ridge.py`). Needs flat areas darker than d 22 on 0x4cd36 (none in the media: the
   ten pages hold d 22..34 only) or a decision by the LP/HP model once it is better than now; (A) header x 7/9 nearest
   and (B) header / 1.28 truncation are the two simple candidates (`DCSCAN=sepg:0.99588849,1.00033473:0,-0.5`). (B)
   gives 1.6 points more exact pixels on sample-mdi-34720-1 p0, equal on sample-mdi-34720-2 p1. d +-17 would separate
   (A) from the c 0 point (1 + sqrt 2)^2 x G; no flat area at d 17 exists.
2. Per-position factors (step 11 item 1), now also the cause of the per-page gap above: LP factors differ between the
   pages when fitted alone (p0 0.90, 1.20; p1 0.80, 0.92); fit them on more grey pages before calling them a table.
3. Dark strokes on white (step 11 item 4), colour, edge tiles, 0xd567 constants, HP coder misses: not started here.

## Step 13 (2026-11-23)
Pages: the ten 0x4cd36 pages with a key (`greyscan.py`, scratch `greyscan1.log`: header u32 at 48, key colour share = pixels with |R - B| or |R - G|
> 2, tiles with empty chroma streams); grey enough for a fit: sample-mdi-34720-2 p1 (0.55%), sample-mdi-34720-1 p1 (5.4%,
new here), and the grey tiles of sample-mdi-34720-1 p0 and sample-mdi-34718+34720-1 p0 (new here); the other 0x4cd36 pages
hold 0..19 grey tiles with HP. Scratch rebuilt from pass 9's (keys and `ydecode.py ... 'SEGS=(256,)' 'SEGALIGN=1'` pickles
of all twenty keyed pages; `-dc.npz` holding step 3.75 for the new pages). Re-checked before new work, all equal to step
12: DC targets 1268/1268, DC+LP streams 81/81, HP 671/719, `sepg` SSE 353771 (333059 + 20712), within 1 95.06% / 95.97%.
`dqfit.py` gained env `DCFIX` (DC scale and pixel offset fixed in every model; (B) header / 1.28 truncation is
`DCFIX=1.00033473:-0.5`, (A) header x 7/9 nearest `0.99588849:0`) and model `fix` (a given table in env `FACT`, one
scale). DC step (B) unless said. Logs: scratch `pass10/`.

- **Per-position factors: one table holds across the grey pages (working, now on four pages).** `dqfit.py` (B), all centre
  tiles (scratch `facta1.log`): sample-mdi-34720-1 p1 (80 centre tiles, 327294 pixels, new) gives the same `pos` table as
  sample-mdi-34720-2 p1 entry by entry (rows y 0..3: `- .94 .79 .89 | .92 1.08 .92 1.01 | .80 .95 .66 .67 | 1.01 .96 .65 .78`
  against `- .97 .78 .93 | .95 1.03 .91 1.01 | .75 .84 .65 .63 | 1.00 .90 .66 .79`), HP / LP 1.54 against 1.50;
  reference-34718-1 p0 (5 centre tiles, 2583 pixels, new) 1.52 and the same shape on its covered entries. sample-mdi-34720-1
  p0 alone was the outlier (HP / LP 1.24, entry (3, 0) 1.60). Per page, own fit / table fitted on sample-mdi-34720-2 p1
  (cross), SSE and within 1: sample-mdi-34720-1 p1 `free` 136552 96.89% / `pos` cross 141658 96.67% / `sepg` cross 150696
  96.70%; reference-34718-1 p0 912 97.87% / 1010 97.41% / 1034 97.60%; sample-mdi-34720-1 p0 11752 97.28% / 20314 95.68% /
  20397 96.08%. All four pages together (`fit all`): `free` 420332, `pos` 423955 (+0.9%), `sepg` 455608 (+8.4%, f2 0.82,
  f3 0.94), `one` (no position factor; scratch `facta2-fixn.log`) 559323.
- **sample-mdi-34720-1 p0's gap is its large-DC-step tiles, not its factors (settled for this page).** `dqfit.py` env `CLEAN=1`
  keeps the centre tiles whose 3 x 3 neighbourhood has no DC step |d| >= 12 (coder track 1: such tiles parse right, 2577 of
  2582), `CLEAN=-1` the others (scratch `facta2-clean.log`, `facta2-big.log`). sample-mdi-34720-1 p0 keeps 5 of 16 tiles
  (17984 pixels): `free` own 2424 (99.70% within 1, 93.99% exact), `pos` fitted on sample-mdi-34720-2 p1 2505 (+3%,
  99.64%), `sepg` cross 2487 (99.67%); its own `pos` table is the shared one again (HP / LP 1.40 on 5 tiles; (3, 0) 0.69).
  The 11 dropped tiles are step 12's eleven "low" tiles (byte-identical HP streams, bands 189..196 and 1..3): their own
  `pos` fit is the outlier (HP / LP 1.22, (3, 0) 1.61). sample-mdi-34720-2 p1 keeps 20 of 32 tiles (81469 pixels): 99.29%
  within 1, 93.97% exact (`free`), against 90.0% / 81.1% on the 12 others. sample-mdi-34720-1 p1 and reference-34718-1 p0
  are all clean. Table on clean tiles, all four pages (`pos` all, HP / LP 1.52): `- .94 .79 .94 | .93 1.05 .87 1.00 | .80
  .94 .68 .68 | 1.01 1.10 .69 .83`; per page `pos` cross (from sample-mdi-34720-2 p1) is +0.6..3.4% over the page's own
  `free`; `sepg` (f2 0.84, f3 1.02 on clean tiles) +3..15%.
- **No rule from xr's own gains (ruled out):** the L2 norm of xr's pixel kernel per position (`kgain.py`, scratch
  `kgain1.log`; ov 0: 1, 1.068, 1, 0.938 | 1.068, 1.020, 0.938, 0.983 | 1, 0.938, 1, 1.068 | 0.938, 0.983, 1.068, 1.020;
  also ov 1, ov 2, HP path and LP path), to the power +-1, +-2, matches the table no better than a constant (rms 0.117..0.316
  against 0.131); `fix` with FACT = norm or 1 / norm, HP = 1.4615 LP, gives SSE 579084 and 622472 on the four pages, worse
  than no position factor (`one` 559323). xr's kernels at (2, 0), (0, 2), (2, 2) have the DC's norm (1.000) where the table
  has 0.79, 0.80, 0.68, so no scale of this transform makes the factor. The projections of xr's 4 x 4 kernels on the
  orthonormal DCT-II basis are the norms again (1.067, 1.000, 0.937, ...), so an orthonormal-DCT encoder is ruled out too.
- **Lead, not a finding:** f2 = 0.80 is the LBT scale factor c = 4/5 (and b = 3/4 sits near (0, 2) 0.75..0.80) of Malvar's PTC
  paper (S7, Table 1: direct a, b, c = sqrt 2, 3/4, 4/5; inverse their reciprocals), the family the `PTC+MSHM` marker names.
  That LBT is 8-point; which coefficient each factor scales in a 4 x 4 version, and whether the table is a product of such
  factors, was not worked out.
- **DC step (A) against (B) for the factors:** with (A) (`DCFIX=0.99588849:0`, scratch `facta2-A.log`) the tables are the
  same to +-0.01 (sample-mdi-34720-2 p1 `- .97 .78 .93 | .95 1.03 .91 1.01 | .75 .84 .65 .63 | 1.00 .90 .66 .79`, HP / LP 1.50;
  sample-mdi-34720-1 p1 HP / LP 1.54), `pos` all four pages 422748 against (B) 423955, `sepg` 454484 against 455608 (f2
  0.82, f3 0.94 both). The factors do not choose the ridge point.
- **Dark strokes on white (sample-mdi-34720-2 p1): the misses are the large-DC-step tiles (settled for this page).**
  `dqfit.py` env `STROKE=<model>` (scratch `stroke1-6.log`; (B), `sepg` unless said). Of the 2834 pixels with key < 244 on the 32
  centre tiles, 1788 sit in the 12 tiles whose 3 x 3 neighbourhood holds a DC step |d| >= 12 (all but 3 pixels in bands 16..25, tiles 2..5: one
  dark area). Those tiles miss everywhere, not only in the strokes: key 244..250 rms 3.08 (0.49 on clean tiles), 250..255
  rms 1.30 (0.34), 224..244 rms 7.58 (1.99): wrong coefficients from a wrong parse (coder track 1), not a render error.
  On the 20 clean tiles: key 224..244 951 pixels rms 1.99, within 1 81%; 192..224 65 px rms 4.69; below 192 30 px rms 7..21.
  The deep misses are two tiles (b15 t5 20 px rms 7.0; b200 t1 17 px rms 11.8, an isolated dot: key 50, render 70; key /
  render windows with env `WIN`, `stroke3.log`): the render is too light at the dot's centre by 10..20 levels and right on its
  rim. `free` (one step per slot) brings b200 t1 to rms 8.4 (render min 62) and key 224..244 to 1.79: part of it is the
  per-position model, the rest is open (two dots, 37 pixels).
- **Ruled out inside the strokes (clean tiles):** large magnitudes (max |LP| 6, max |HP| 5 on every clean dark tile; HP |v| >=
  9 does not occur); a magnitude-dependent dequantiser or saturation (a step per |value| class 1, 2, 3..4, 5..8, >= 9, factors
  fixed: LP 1.04, 1.04, 1.00, 1.01, 0.96; HP 1.01, 1.08, 0.97, 0.94; sample-mdi-34720-1 p1 LP 0.95, 0.93, 0.97, 1.10, HP
  0.97: flat within the noise); a clip inside the transform near white (env `MARGIN=-1` keeps key 0 / 255 pixels, `stroke4.log`:
  pixels the transform renders at 255..258, 258..262 and above 262 before the output clip are 255 in the key in 90%, 86%,
  93% (sample-mdi-34720-2 p1) and 57%, 100%, 100% (sample-mdi-34720-1 p1), output - key mean +0.0..+2.5); the clean renders
  never go below 64, so a clip at 0 is not reached.

### Open after step 13 (for the next agent)
1. Source of the per-position table: one table holds on four grey pages (clean tiles), not separable (`sepg` +3..15%); no
   power of xr's kernel norms fits. Lead: Malvar's LBT scale factors (S7 Table 1: 3/4, 4/5; f2 = 0.80) applied to particular
   coefficients of a 4 x 4 version; work out which coefficients a, b, c scale in the 4-point case and whether the 2D table is
   their product. Fit the table on clean tiles only from now on (`CLEAN=1`).
2. The large-DC-step tiles: every render fit should use `CLEAN=1` until the coder parses them (coder track 1, open item 1);
   they are also where sample-mdi-34720-2 p1's strokes miss.
3. Two isolated dark dots on clean tiles (sample-mdi-34720-2 p1 b15 t5, b200 t1; 37 pixels) still miss by 10..20 levels:
   left, too small to fit.
4. DC ridge point (step 12 item 1): the factors do not decide it ((A) and (B) give the same table and SSE within 0.3%).
5. Still open from step 11: colour, edge tiles, 0xd567 constants.

## Coder track 1 (2026-11-23)
Scope: the coder only (the exact end test, `lastnz.py`'s meaning), no rendering; run beside step 12 (render track).
Scratch rebuilt (Docker runner, `pylib/`, key `.npy` and `dcsolve.py ... 3.75 10` for sample-mdi-34720-1 p0: 80.42% MBs,
661/1706 tiles; `dctarget.py` 1268 tiles). `coder.P` unchanged and re-checked: DC targets 1268/1268, DC+LP-only streams
81/81 (`lastnz.py ... 17 255`), HP 671/719 (`hpfit.py`). New behaviour only behind test keys (defaults unchanged).
New probe `edgefit.py` (plain python3): the end test per tile with the MB count m as a parameter (DC+LP = 16 m
symbols, then the HP as a fresh byte-aligned stream, `SEGS=(16 m,) SEGALIGN=1`; count == m counts as DC-only and
passes when the m DCs decode inside the data); env `MBR` (edge MB-count rule), `FULL` (full tiles instead), `BIG`
(only tiles with / without a DC step |d| >= 12). `coder.py` gained test keys `KRCAP`, `OVR`, `ESC`/`ESCNF` (defaults
unchanged; 81/81 re-checked after each). Logs: scratch `coder/edgefit*.log`, `esc*.log`, `ovr*.log`, `bigdc1.log`.

- **Right-edge tiles code an even number of MBs: m = ceil(w / 16) rounded up to even (w = W - TW x (tiles - 1)), with
  the same layout as a full tile scaled to m (DC m, LP 15 m frequency-major, HP 240 m), and the DC-only count is m.**
  sample-mdi-34720-1 (w 68, m 6, all pages; `edgefit.py`, scratch `edgefit1.log`): 393/416 edge tiles pass (DC-only
  145/145, DC+LP 82/82, HP 166/189) against 91/416 with m = ceil = 5 and 234/416 with m 16. Seen in the counts: the
  DC-only edge count is 6 (the sixth DC, of the all-padding MB 5, a 0); the common edge HP counts 1114, 1109, 1104, ...
  are 16 m + 672 + 5 b + 1 for b = 69, 68, 67 = MB 4 Hilbert r 5, 4, 3: the last nonzero sits in the last blocks of
  MB 4 whose x is 0, the only 4 columns of MB 4 that hold image (68 = 64 + 4). "HP count 1405 x 33" in the step-9/10
  notes is not an edge count: count 1661 (HP 1405) occurs 36 times on p0, every one on a full tile.
- sample-mdi-34720-2 (w 235): m = 16 either way (15 rounded up to even); its edge tiles are full-size and still fail
  (DC+LP 69/92, HP 73/264). They are not an edge-layout problem: see the DC-step finding below.
- **Almost every coder miss on full tiles is in a tile whose DC has a large DPCM step.** sample-mdi-34720-1 p0, whole
  stream (`edgefit.py` with `FULL=1`; `BIG` splits): tiles without a DC step |d| >= 12 pass 2577/2582 (DC-only 1980/1980,
  DC+LP 67/67, HP 530/535); tiles with one pass 570/1162. By the largest unary vk among DC symbols 1..15 (scratch
  `vkdc1.log`, all pages): vk 0 561/561, 1-2 339/343, 3 192/203, 5 103/149, 8 79/174, >= 12 131/359 (sample-mdi-34720-2
  the same shape: 592/599 at vk 0); by the number of DC symbols with vk >= 3: 0 900/904, 1 336/449, 2 270/524, 3
  197/361, 6+ 12/52. So each large DC symbol breaks the parse with probability ~1/4, not always. With the LP-pad filter
  (`hpfit.py`'s 3 zero bits) the HP passes 471/471 on small-step tiles and 387/458 on large-step ones (scratch
  `hpsplit1.log`), and ~70 chance pad passes are expected among the ~930 large-step tiles with a wrong LP: so the HP
  coder is right and the step-10/11 HP misses (48 of 719) are wrong DC/LP parses that pass the pad filter by chance.
  sample-mdi-34720-2's failing edge tiles are the same case (a dark band at the right edge: DC steps of -40 at MB 14).
- **Ruled out for that miss (sample-mdi-34720-1 p0, the 1162 large-step tiles, 570 pass with `coder.P`; scratch
  `krmode1.log`, `krdcm1-2.log`, `uqdq1.log`, `esc1-2.log`, `edgefit2.log`):** every other kr increment for large vk
  (`rfx`, `full`, `half`, steeper or capped tables, KRCAP 1..12: 92..265), a separate kr rule for the DC symbols or the
  LP symbols (`KRDCM`: 67..570, the current rule best), UQ 4..8 x DQ 2..8 (the current 6/4 alone at 570, every other
  <= 60), a unary escape after U ones (U 4..12 on non-first symbols: 106..478; U 17..20: no change). A single forced
  (kp, krp) at or after the first large DC symbol (`OVR`, scratch `ovr3.log`) lets 50 of 60 failing tiles pass but with
  no shared offset: the end test is too weak to judge one-symbol changes.
- `coder.P` defaults unchanged after the new keys: DC targets 1268/1268, DC+LP-only 81/81, HP 671/719 (scratch
  `coder/final-check.log`). 0xd567 (reference-34720-1 p0, TW 256): only its count histogram was taken (Y 2047, 2043,
  2031, ...; C1 8 x 1976, 7 x 87; C2 8 x 2611, 7 x 215, 1023 x 14); no fit was run.

### Open after coder track 1 (for the next agent)
1. The large-DC-step miss (the cause of nearly every full-tile miss, of sample-mdi-34720-2's edge misses, and of the
   48 HP misses): about 1 in 4 DC symbols with vk >= 3 breaks the parse, and every global k/kr rule change tried
   makes it worse. Untested: a per-MB quantiser or other side information coded inside the bitstream on busy tiles
   (T.832 has per-MB LP/HP quantiser indices; the render track sees an HP step of 1.15..1.46 per tile, step 11 open
   item 2); a DC predictor that changes the coded symbol (it cannot change the parse, so look for extra bits); exact
   targets for large DC steps (dcsolve is not exact on such tiles: `bigdc.py` in scratch shows about +-3 to the first
   large step, then divergence). Instruments: `edgefit.py` with `FULL=1 BIG=1` (sample-mdi-34720-1 p0: 570/1162 with
   `coder.P`), scratch `coder/vkdc.py` (pass rate by DC vk), `coder/hpsplit.py` (LP-pad split). The single-state
   search (`OVR`) is too permissive to judge; any fix must be judged on the BIG=1 set and must keep BIG=-1 at 2577/2582.
2. Edge tiles: settled on sample-mdi-34720-1 (m = ceil(w / 16) rounded up to even); "rounded up to even" vs
   "ceil((w + 16) / 16)" or "multiple of 32 px" are not told apart by the two widths (68, 235). A page with another
   edge width would separate them. `edgefit.py` takes the rule in env `MBR`.
3. 0xd567 (task not reached): run `edgefit.py` (Y; `FULL=1` for full tiles) on reference-34720-1 with `coder.P`, then
   the count-8 chroma streams (C1/C2: `simple.subs(t)[1]`, `[2]`; edgefit reads only `[0]`: add a component switch)
   with `lastnz.py`'s exact test; notes step 6 (lines ~245-256) give the shapes: white Y DC = unary 97 (195 = 2 x 97
   + 1), DC-only luma tiles rare (32), count-8 chroma 3915/4587 on the old tail test, failing ones repeat `011010`.
   `dctarget.py` takes the white clip 195 as 4th argument; `dcsolve.py reference-34720-1 0 0.649 10` (step 6).

## Coder track 2 (2026-11-23)
Scope: the coder only (exact end test), no rendering; run beside the render track. `coder.P` re-checked first, all
equal to coder track 1: DC targets 1268/1268, DC+LP-only 81/81, HP 671/719, `edgefit.py FULL=1 BIG=1` 570/1162 and
`BIG=-1` 2577/2582 (sample-mdi-34720-1 p0; scratch `coder2/recheck.log`).
- **0xd567 chroma uses the 0x4cd36 coder and layout, with 8 DCs (settled for reference-34720-1 p0).** Chroma count 8 is the
  DC-only count (as 16 is on Y): `lastnz.py` gained env `COMP` (substream 0/1/2) and `DCONLY=m` (count m passes when its
  m symbols end inside the data with only zero bits after them; `coder.py` gained module attribute `LASTP`, the bit after
  the last symbol). With `coder.P`: C1 1976/1976, C2 2611/2611 (sample-mdi-34720-2 all pages: 747/747, 39/39); the old
  6-bit `011010` repeats are DPCM of alternating DCs (-2, -1, -2, ...), not a failure. Pads after the 8th symbol are
  0..7 bits (tight bytes). Textured chroma (`edgefit.py` gained env `COMP` and `MBC`, the full-tile DC count; `COMP=1
  MBC=8 FULL=1`, i.e. DC+LP = 128 symbols, HP a fresh byte-aligned stream): reference-34720-1 C1 3400/3528 (DC 1916/1916,
  DC+LP 1130/1130, HP 354/482), C2 3453/3528 (2653/2653, 439/439, 361/436); sample-mdi-34720-2 (0x4cd36 colour) C1 and
  C2 3708/3708. DC+LP = 64 or 32 symbols fails (559, 173 of 1130). **No chroma constant differs from 0x4cd36.**
- **0xd567 Y fails with `coder.P` (reference-34720-1 p0):** `edgefit.py FULL=1` 36/3528 (DC-only 29/29, DC+LP 0/9, HP
  7/3490), edge tiles (w 235, m 16) 3/294; `KRDCC` (new test key: cap on the kr state after the first nonzero; also
  `KRDCF`, a callable) 8..64 changes nothing (32..37). Against `dcsolve.py reference-34720-1 0 0.6484 10` (scratch
  `coder2/dcsolve-ref.log`; scratch `dccmp.py`) DC0 is right (decoded - solved 0..+2 on 2909 of 3790 textured tiles)
  and every later DC wrong; the solved steps are small (+-1..4) while the bits spend ~10 bits per step (a `1`, `11` or
  `101` every 9..12 bits). The solved DCs are too noisy here to fit a state (a k-max all-zero parse passes at +-3).
- **The HP coder is the same on 0xd567 Y, and the HP start is found without the DC+LP parse** (`hpscan.py`: every
  byte offset b as the HP start, count - 256 symbols with `coder.P`, exact end test plus zero tail): reference-34720-1
  400 sampled tiles: one offset passes on 359, two on 13, three on 1, none on 27; sample-mdi-34720-1 p0 200 tiles: one
  on 194, two on 6. So the DC+LP part of each 0xd567 Y tile has a known length (to the byte): a target-free test of
  the DC+LP rule.
- **The DC+LP length test (new instrument, target-free):** with the HP start b from the HP scan, the 16 m DC+LP symbols
  must end in the byte before b, with only zero bits after them (`lpend.py`; scratch `lpgrid.py`). sample-mdi-34720-1 p0
  (700 sampled tiles, 673 with a single HP offset): small-step tiles 206/208, large-step (a DC step |d| >= 12) 222/465
  (scratch `coder2/lpend-split.log`): the same split as `edgefit.py BIG`, now with the DC+LP part judged on its own.
  reference-34720-1 (359 single-offset tiles): `coder.P` 0/359, ending ~650..1240 bits early in every tile (the true
  DC+LP part is ~800..1370 bits; `coder.P` reads ~100..150 and finds 1..8 nonzeros).
- **0xd567 Y, ruled out on the length test (reference-34720-1, scratch `lpscan1.log`, `lpscan2.log`, `lpgrid1.log`,
  `krc1.log`):** every single constant of `coder.P` moved one at a time (UP 0..20, DN 4..20, UQ 0..10, DQ 0..8, KRDN 0..3,
  KRDC -16..8, krp0 0..16, kp0 0..16, K1 0/2, KPMAX 64..255, KLS 2/4, LS 3/5): 0..2 of 359; UQ x KRDN x KLS grid: best
  `UQ=0 KRDN=0` 17/359; one forced (kp, krp) at symbol 1 shared by all tiles: 0/60 for every cell (kp 0..160, krp
  0..120); a constant krp after the DC (`KRDCF`, 0..160) per tile: no cell on 40 tiles, one on 1 of 9 DC+LP-only
  streams; k held at 0 (`KPMAX=15`, with K1/KRDN/KLS variants) 0..2 of the 9 DC+LP-only streams.
- **What the 0xd567 Y bits show (working, not settled):** after the DC (`100`, unary 81..99, `0`, 1 kr bit: DC0 right,
  decoded - solved 0..+2) the stream is long zero stretches with single `1`s, regular in places (`1` + 9 zeros x5, then
  `1` + 8 zeros x4 at the end of the count-46 stream; `1 0000000 1 1` x10 inside the count-184 one) and 32..57-bit
  all-zero gaps between dense sections (count-182, -184, -187: three or four such gaps each, scratch `afterdc.py`,
  `bits.py`). The regular parts read as k = 0 nonzeros (`1`, sign, `0`, kr bits) with kr 7..9, slowly decaying, which
  matches a large kr set by the white-level DC (`KRDC`: krp = vk + 3 = 84..102, kr 10..12) and decaying by `KRDN` 1 per
  8 symbols; but neither k held at 0 (1 bit per zero: too many symbols) nor `coder.P`'s k growth (runs: too few) accounts
  for the 32..57-bit zero gaps, so part of each gap is kr or escape bits of the nonzero after it. 0x4cd36 never reaches
  this regime (its first DC is vk <= 16, kr <= 2), which is also where open item 1's large-DC-step misses sit.
- **Large-DC-step miss (Task B), this track:** the HP scan plus length test separates the DC+LP parse from the HP: on
  sample-mdi-34720-1 p0 the large-step misses are in the DC+LP part (222/465 above). A single forced state at the first
  failing index, judged on the length test (scratch `firstfix.py`, `firstfix-s1.log`, 12 failing tiles), fixes 11 at
  i 1..4 but with scattered cells (krp 38..158, mostly 1..2 cells per tile, no shared rule): chance fits, as with `OVR` on
  the end test. No side field found inside the DC part; not further tested here (context).
- `coder.P` defaults unchanged after the new keys (`KRDCC`, `KRDCF`, `LASTP`; `lastnz.py` `COMP`/`DCONLY`, `edgefit.py`
  `COMP`/`MBC`): DC targets 1268/1268, DC+LP-only 81/81, HP 671/719, `FULL=1 BIG=-1` 2577/2582 (scratch `coder2/final.log`).

### Open after coder track 2 (for the next agent)
1. 0xd567 Y DC+LP (the only 0xd567 part that fails; chroma and the Y HP pass with `coder.P`): find the rule in the
   high-kr regime after a large first DC. Judge on `lpend.py <probe dir> <hpscan.py pickle, reference-34720-1 p0 400 tiles> '<keys>'` (359 tiles,
   0 with `coder.P`) and the 9 DC+LP-only streams (`lastnz.py reference-34720-1.mdi 0 17 256`). Start from the count-46
   stream (`trace.py ... 46 46 1 60`, 241 tail bits after the DC; gaps between ones in scratch notes above) and the
   count-184/187 ones (dense sections separated by 32..57-bit zero gaps). Candidates not tested: an escape in the kr
   bits or a cap on kr with extra raw bits; k growth that depends on kr; the kr update for vk >= 1 when kr is large.
2. Open item 1 of coder track 1 (large-DC-step miss on 0x4cd36): the same regime question; any rule found for 1 must
   keep `edgefit.py FULL=1 BIG=-1` 2577/2582 and the 0x4cd36 length test small-step 206/208, and should raise large-step
   222/465 (scratch `coder2/hpscan-s1b.pkl`).
3. Chroma layout: DC+LP = 128 symbols with 8 DCs is what passes; the chroma HP layout (896 = 1024 - 128 symbols) is
   not read here.

## Coder track 3 (2026-11-23)
Scope: the coder after a large-magnitude symbol (0x4cd36 large-DC-step tiles; 0xd567 Y DC+LP after the white DC).
`coder.P` re-checked first, all equal to coder track 2: DC targets 1268/1268, DC+LP-only 81/81, HP 671/719, `edgefit.py
FULL=1 BIG=1` 570/1162, `BIG=-1` 2577/2582 (sample-mdi-34720-1 p0), length test small-step 206/208, large-step 222/465
(scratch `coder3/lpsplit.py` on `coder2/hpscan-s1b.pkl`), 0xd567 Y 0/359 (`coder2/hpscan-ref.pkl`); scratch
`coder3/recheck.log`.
New: `coder.py` test keys `KUPF`, `KRUF`, `KRZF`, `MAGF` (callables, absent by default; identity versions give the
baselines exactly). Scratch `coder3/lp3.py` (length test on both pickles in one run, variants as python dict
expressions), `onebig.py`, `krafter.py`, `krmax.py`, `tr2.py`, grids `g1..g3.py`, logs `g1.log`, `g2.log`, `g3.log`,
`seg16.log`, `krafter7.log`.
- **The 0x4cd36 large-step miss is the kr >= 3 regime, not the large symbol (working, strong).** Length test, coder.P
  parse, by the largest kr seen at a nonzero (`krmax.py`): max kr 0..2 pass 409/411 (small and large-step tiles alike:
  large-step with max kr 2 191/193), max kr 3 17/207, 4 2/47, 5..6 0/8. Tiles with one DC symbol of vk >= 3
  (`onebig.py`): vk 3..6 59/59, 7..10 13/16, 11..16 11/27, >= 17 2/16: a large vk fails because it lifts kr to 3+.
  0xd567 Y sits there from symbol 1 (kr 12 after the white DC), so (a) and (b) are one question: what the coder does
  once kr >= 3.
- **After the large symbol a forced krp alone does not repair the parse** (`krafter.py`, tiles with one DC symbol of vk >= 7):
  most failing tiles have no passing krp in 0..160; the passing ones are scattered. A state reset at the DC/LP boundary
  (`SEGS=(16,)`, kpS/krpS grid) is worse everywhere (<= 62/208 small). In failing tiles coder.P reads the LP as long zero runs
  (k climbs to 6) and stops ~400 bits before the HP start: the true LP is dense there.
- **Ruled out on the length test (small / large / 0xd567):** k increments that shrink when kr >= T (T 1..7, UQ/UP >> 1..4,
  UQ - a kr): best 206/229/2; kp set or cut after a nonzero with vk >= V: <= baseline; kr increment c x vk for vk >= V
  (c 2..8) or krp from the magnitude's bit length: <= baseline; kr decay on zero symbols (1..8 per zero, kr >= 0..4):
  best 228; unary escapes on non-first nonzeros after U = 6..20 ones (U + B-bit vk; raw B-bit magnitude with or without
  U << kr; kr + B raw bits; Exp-Golomb): best 206/224/0; the kr used for reading capped at 1..5 with 0..2 extra raw bits
  (state unchanged): best 206/225/0. None moves 0xd567 above 2/359.
- Sources: S13, S14, S16 (local copies, SHA-256 equal to the repo's sources/) give no escape or cap for large values (S14
  Table 4: p = 0 K -= B3, p = 1 no change, p > 1 K += p); S7 says PTC codes **bit planes** of the reordered coefficients
  (S13's ARLGR on planes). Lead, not tested: the 0xd567 Y DC+LP (and perhaps 0x4cd36 once kr >= 3) as bit-plane
  coding; the count-184 stream shows a 10-bit period repeated 8 times, then period 9 x4 (a parameter dropping one step
  per 8 symbols, KRDN's pace), then a 42-zero gap.

### Open after coder track 3 (for the next agent)
1. The kr >= 3 regime (both formats). Instruments: `coder3/lp3.py` (one run, ~0.3 s: small 206/208, large 222/465, ref
   0/359), `coder3/krmax.py` (pass by max kr). Untested: a different codeword shape once kr >= 3 (for example sign after the
   magnitude, or kr bits before the unary: the count-184 period-10 pattern `1110000000` reads as `1`, sign 1, 7 kr bits
   `1000000`, unary `0` with kr 7 dropping 1 per 8 symbols); the bit-plane reading of S7/S13.
2. Unchanged from coder track 2: chroma HP layout; edge MB rule on a third width.

## Step 14 (2026-11-24): the DC formula is settled
Scope: step 12's open item 1 (which point of the DC ridge). `darkscan.py` (new) walks a mounted share read-only, every
listing and file read in a child process with a timeout, and lists pages whose flat areas (3x3 macroblocks of DC-only
grey tiles with one DC d) lie at a d where the two candidates differ: (A) floor(128 + d x header x 7/9 / 65536 + 0.5),
(B) floor(128 + d x header / 65536 / 1.28). `darkkey.py` (new, Docker, Pillow) prints the key's central 8x8 levels there.
Three files were copied to test-media and converted by Microsoft's converter in the VM (one TIFF per MDI, exit 0).

- **(B) is right (settled): every flat pixel of the discriminating areas equals (B), none equals (A).** 0x8ed91
  (sample-mdi-34720-5): d 3 -> 148 (896 px), 4 -> 155 (34752), 5 -> 162 (640); A gives 149, 156, 163. 0x4cd36
  (sample-mdi-34718+34720-4): d -28 -> 22 (4288), -27 -> 26 (64); A gives 23, 27, and B truncating toward zero instead of
  flooring gives 23, 27 too, so the rounding is a **floor** of 128 + x, negative x included. The non-discriminating
  levels agree too: 0x8ed91 d 15..18 -> 232, 239, 246, 253 (2.6 million px), 0x4cd36 d 28..30 -> 233, 236, 240. In every
  one of them R = G = B and there is exactly one key level per d.
- Bound: with the floor (offset 0) and the step = header x q / 65536, these levels leave q in 0.78099..0.78278 (and
  0xd567's d 195 -> 254 needs q < 0.78130); 25/32 = 0.78125 is inside, 7/9 = 0.77778 is not.
- The third header value **0x8ed91** (585105) follows the same formula: one step 6.975 grey levels.
- sample-mdi-34720-4 (0x4cd36) was picked for d -32 and -33, but those areas are in the right-edge padding tile (page
  width 8 px past the last full tile), outside the page: no key pixels. Its 8 px edge is a third edge width.

### Open after step 14 (for the next agent)
1. Per-position factors, the image-edge filters and the remaining +-1 of the transform (step 13 items) are unchanged; they can now be
   fitted with the DC map fixed to (B).
2. The kr >= 3 coder regime: coder track 4, next section.

## Coder track 4 (2026-11-24)
Scope: what the coder does once kr >= 3. Baselines rebuilt (`hpscan.py`, 400 tiles per page, single-offset ones): length test small-step
122/124, large-step 130/261 (sample-mdi-34720-1 p0), 0xd567 Y 0/359 (reference-34720-1 p0). Sources: MDI bytes and the key only; no new
document read. Probes: `ptcdec.py`, `allend.py`, `ctl.py`, `pixcmp.py`, `dipcheck.py`, `dcshow4.py`, `mine.py` (DC-only streams of every page),
`judge.py` / `grid4.py` (the fits); `coder.py` gained `HT HUQ HDQ KRM` as defaults (`HT=99 KRM=10**9` gives the old `coder.P`).
- **The way in: exact targets at high kr.** sample-mdi-34719+34720-1 p1 is a 0xd567 page with 391 DC-only Y tiles. Many are white paper (DC 189) with one
  MB a step darker, so the targets are known: n zeros, -1, +1. The ones sit at bits 0, 11, 22 (n = 0), 12, 22, 33 (n = 1), 23, 33, 44 (2), 34, 44, 55 (3),
  45, 47, 68 (4: the run mode starts), 46, 48, 69 (6), 47, 50, 61 (8). So at k = 0 the first symbol has 12 bits and later ones 11, zero or not, with the
  sign in the first bit and the magnitude's 1 in the last; the run mode is the known one with kr 9.
- **The rule (settled).** At k = 0 and kr >= 3 a symbol is sign + GR(kr) of the magnitude itself (not magnitude - 1), zeros included (sign bit 0); a
  zero adds 4 to kp, a nonzero subtracts 4; the magnitude, zero too, moves krp by vk - 1; krp is capped at 80 (kr <= 10). At kr <= 2 nothing
  changes (zero flag, kp +6 / -4, zeros leave krp alone), and neither does the run mode. `ptcdec.py` is the whole coder without test keys.
- **The whole coder is simpler than `coder.P` says.** Start k = kr = 1, kp 8, krp 4; k = kp >> 4 and kr = krp >> 3 are recomputed only after their own
  state moves; every magnitude moves krp by vk - 1, clamped 0..80; kp is clamped 0..160 (both caps are 10). This replaces `KRDC`, `FIRSTNZ`, `K1` and
  the kr table (krp = vk + 3 after the first nonzero is 4 + vk - 1). Same values as `coder.py` on all 80,660 streams compared.
- **Judge.** DC-only 0xd567 Y 77/77 distinct (old 0), other DC-only streams 9852/9852 with the same values as the old `coder.P`. Length test small-step
  124/124, large-step 261/261, 0xd567 Y 357/359; the 2 are wrong HP offsets of the old scan (both streams pass whole, all 400/400 do).
  `edgefit.py FULL=1`: reference-34720-1 3528/3528, sample-mdi-34720-1 p0 `BIG=-1` 2582/2582, `BIG=1` 1162/1162. DC+LP-only 81/81; `hpfit.py NOEDGE=1`
  1069/1069. The DC-target file (1268) was not rebuilt; the 9852 identical decodes stand in for it.
- **Every 34720 substream in the media ends exactly (`allend.py`, `ptcdec.py`): 392,701 of 392,701 nonempty ones**, 14 files, every page, Y and both chromas,
  full and edge tiles, headers 0xd567, 0x4cd36, 0x8ed91. The test is strict: fewer than 8 bits left, all of them 0, last nonzero at count - 1. The old coder on
  reference-34720-1 passes 0 of 3822 Y streams and 698 of 918 textured-HP chroma full streams. No negative zero occurs; largest unary 244 (0xd567), no escape.
- **Layout confirmed by the same test.** Edge tiles m = ceil(w / 16) rounded up to even on every width in the media; chroma m is half of Y's, full and edge,
  DC+LP = 16 m symbols, then the HP from a byte boundary. A DC-only stream (count <= m) has count = last nonzero DC + 1, where the DC is the
  running sum of the coded steps (chroma counts 1..7; the coded step at count - 1 may be 0, the sum never is), so the DCs after it are 0, not a repeat.
- **Controls (`ctl.py`, 5226 distinct streams of four files; scratch `logs/ctl.log`):** every constant moved by 1 fails (best alternative: kmax 159 5210, krmax 79
  5094, others <= 4758), except kp0 9 (same as 8 on every stream of 13 files: parity) and kmax 161. kmax 176 fails 53 streams over the 13 files
  (`kmx.py`, sample-mdi-34718+34720-3 not run), so k <= 10. kr increments `full`, `rfx`, `half`, `none` at vk >= 1 in the new mode: large-step <= 234/261.
- **Against the key (`pixcmp.py`, MB means, no transform):** reference-34720-1 large-step tiles median 2.4 levels off (old 14.6), small-step 0.5 (1.1);
  sample-mdi-34720-1 large-step 99% at MB 15 33 levels (old 213), small-step unchanged; sample-mdi-34719+34720-1 3.1 (21.7) and 0.39 (0.61). `dipcheck.py` on
  that page's DC-only tiles: 5462 of 5464 flat MB centres equal floor(128 + d x header / 65536 / 1.28), 166 of 167 after a nonzero step. On the two other
  pages the check is weaker (261/325, 21083/23575): not examined; those centres lie next to textured tiles and are not a coder test.
- **Held-out check (`heldout.py`, by the coordinating session, on files the rule was not fitted on):** 241 of 9Reg's other files holding 34720
  (content different from every test-media file, none over 6 MB), up to 120 distinct streams per file, header, component and kind: **281,251 of
  281,251** pass the strict end test, all three headers, Y and both chromas, DC, LP and HP, full and edge. No negative zero; largest unary 253, kr 10.

### Open after coder track 4 (for the next agent)
1. Nothing is known to fail in the entropy coder. A decoder should cap the unary (244 seen; the probes' 256 is too close, and a DC step across the full 0xd567 range at kr 0 could
   reach ~390) and decide whether to treat a negative zero as 0 or corrupt: none seen.
2. kp0 8 or 9 cannot be told apart by these files (no effect on any stream).
3. The per-position factors and the render now see exact DC, LP and HP on large-step tiles and on 0xd567 Y: the step-13 tile filter (small steps only) can be dropped, and 0xd567 is now usable
   for the factor table, the colour transform and chroma. Not measured here.
4. Unary cap: raised to 4096 in the probes (`MAXUN`); `pixcmp.py` takes the old coder as `coder.py` with `HT=99 KRM=10**9`.

## Render track 1 (2026-11-24)
Scope: the luma render on `ptcdec.py`'s exact coefficients. Probes: `planes.py` (coefficient planes), `rbase.py` (pages, masks, judge, the step-13 model),
`rkern.py` / `rkshow.py` (kernels with no model), `rlap.py` (closed form), `rlin.py` (scales from the rounding decisions), `rfix.py` (exact scales), `rctl.py`
(controls), `rcur.py`, `rpatch.py`, `rround.py` / 2 / 3 (inner rounding), `redge.py` (edges). Judged pixels: R = G = B key, tile and its 8 neighbours with
both chroma streams empty, away from the plane's edges ("HP tiles" = tiles holding HP). Sources: MDI bytes, the key, and S8's Figure 3 (read only after the kernels
were measured, for the structure they have). S9 was searched for the lapped transform's constants and gave none.

- **Baseline: step 13's model was wrong, not only its coefficients (settled).** Same model (T.832 lapped, 15-entry table, HP = 1.52 LP) on exact coefficients, HP tiles, exact /
  within 1 / max: sample-mdi-34720-2 p1 clean (small-step) tiles 93.56% / 99.22% / 19, large-step tiles **59.06% / 71.50% / 55**; sample-mdi-34720-1 p0 94.7% / 99.7% and
  76.1% / 85.6% / 60; sample-mdi-34720-1 p1 89.4% / 96.9% / 7; reference-34718-1 p0 96.3% / 99.7%; 0xd567 sample-mdi-4+34720-1 p3 83.0% / 99.98%,
  sample-mdi-34719+34720-1 p1 97.0% / 99.8%; 0x8ed91 sample-mdi-34720-5 p0 36.4% / 48.2% / 62, p3 34.4% / 53.4% / 67. A step per slot leaves rms 7..9 on 0x8ed91.
- **The key is linear in the coefficients (settled).** With no transform model, each pixel of a macroblock phase regressed on the 16 DC / LP values of the 3 x 3 macroblocks and
  the 15 HP values of the 3 x 3 blocks around it (279 unknowns, 65,000 pixels per phase, sample-mdi-34720-5 p1-6): rms 0.257..0.283 (a pure floor is 0.289);
  without the HP or with the own macroblock only it is 3..19.
- **Every kernel is separable, with round 1-D factors, the same on both axes and at both levels (settled).** Second singular value < 0.001 of the first, HP kernels equal on all 16 block
  positions (spread = standard error; DC / LP se 0.0001). 8 taps per level, in tenths: k0 = 1 3 7 9 9 7 3 1; k1 = 0 3 11 6 -6 -11 -3 0; k2 = 2 0 -8 6 6 -8 0 2; k3 = 2.5 1.5 -4.5
  10.5 -10.5 4.5 -1.5 -2.5 (x left to right, y bottom up; signs as coded: step 11's "negated" frequencies 2 and 3 are only this sign of k2 and k3). LP / DC kernel = level 2 (k_x k_y on the
  quarter plane), then k0 k0; HP kernel = 4 k_x k_y, level 1 only. DC 1-D: .01 .03 .07 .09 .12 .16 .24 .28 .34 .42 .58 .66 .72 .76 .84 .88 .90 .90, mirrored (36 taps).
  HP (3, 3) is nearly absent from 0x8ed91 pages: its measured kernel is off by up to 20% (shape right), so it rests on the separable rule and the exact renders below (least tested slot).
- **What it is (settled as arithmetic): the length-4 lapped biorthogonal transform of S8, Figure 3, with small rational constants.** 1-D, inverse, per level and axis, on each block (c0 c1 c2 c3):
  o1 = c1 + c3 / 2, o3 = c3 - c1 / 2 (S8's pi/8 rotation, tan 1/2); over the border of a left block L and a right block R: X0 = (L.c0 - L.o1) + (R.c0 + R.o1), X1 = (R.c0 + R.o1) - (L.c0 - L.o1),
  X2 and X3 the same from (c2, o3); X0 x 5/4 (S8's one scale factor, 1 / 2a with a = sqrt 2 there); near-DCT inverse as H.264's: a, b = X0 +- X2, c = X1 + X3 / 2, d = X1 / 2 - X3,
  the four pixels across the border = (a - c, b - d, b + d, a + c) / 2. Three constants: 5/4, 1/2, 1/2. Step 13's 15 factors and the HP / LP ratio 1.46..1.54 were the projection of this
  on T.832's kernels: they are gone. T.832's transform (steps 5-13) is **ruled out** for this code.
- **Scales (settled): HP step = header, DC and LP step q = round(0.16 x header), level 1's result in 2^-15 pixel.** In these units flat areas give 128 + d x 0.16 header x 1.25^4 / 32768 =
  128 + d x header / 65536 / 1.28 (step 14), with q an integer: 93617 (0x8ed91), 50348 (0x4cd36), 8741 (0xd567). The near-boundary pixels ask a relative change of +2.1e-6 (DC) / +2.3e-6 (LP), -9.4e-6 /
  -9.3e-6 and +4.6e-6 (q's own rounding is +2.14e-6, -9.5e-6, +4.6e-6), and none for HP (-0.1e-6, -0.3e-6). A floor instead of the nearest integer: 553 wrong pixels against 0
  (sample-mdi-4+34720-1 p3), 3618 against 1 (sample-mdi-34719+34720-1 p1), 1886 against 11 key-higher misses (sample-mdi-34720-5 p0).
- **Final rounding (settled): the result goes to 1/256 pixel, nearest, then floor to the pixel** (floor(floor((y + 64) / 128) / 256), y in 2^-15 pixel, + 128, clip 0..255). Without the + 64: 997 wrong pixels against 2
  on sample-mdi-34720-2 p1, 6260 against 45 on sample-mdi-34720-5 p8. This is "floor, not nearest" of step 14 plus the +-1 left since step 5.
- **Result, real arithmetic inside, the rules above (`rfix.py`), wrong pixels / pixels, no pixel off by more than 1:** 0x4cd36: sample-mdi-34720-2 p1 2 / 5,382,144 (large-step tiles
  included), p0 0 / 602,112, sample-mdi-34720-1 p1 8 / 9,887,744, p0 1 / 4,399,104, reference-34718-1 p0 0 / 221,184; 0xd567: sample-mdi-4+34720-1 p3 0 / 40,960,
  sample-mdi-34719+34720-1 p1 1 / 1,122,304; 0x8ed91: sample-mdi-34720-5 p0 20 / 6,164,480, p3 52 / 5,443,584, p8 45 / 4,149,248, p9 44 / 4,308,992. **Held out:** the kernels came from
  sample-mdi-34720-5 p1-6; the other 5 files and p0, p8, p9 were never in the regression. The scales and the + 64 were read off sample-mdi-34720-5 p3, p8, sample-mdi-34720-1 p1,
  -2 p1, 34719+34720-1 p1, 4+34720-1 p3; pages outside both: sample-mdi-34720-5 p0, p9, sample-mdi-34720-1 p0, -2 p0, reference-34718-1 p0.
- **Controls (`rctl.py`), wrong pixels on sample-mdi-34720-5 p8 / sample-mdi-34720-2 p1 (claimed 45 / 2):** rotation 1/2 +-1%: 244655, 248969 / 31331, 31061; DCT half +-1%: 269677, 267811 / 34145, 41493; 5/4 +-0.001:
  1164434, 1195964 / 836021, 4009404; q +-1: 3836, 4860 / 1103, 9366; LP step alone +-1: 664, 585 / 128, 115; HP step +-1: 67, 66 / 9, 6 (+-8: 340, 321 / 74, 77); + 64 as 0, 32, 96, 128:
  6260, 3123, 4508, 7397 / 997, 441, 8809, 9295. p9 and 34719+34720-1 p1 the same way (but HP step +-1 is not told apart on 0xd567: 1 wrong in each).
- **What is left is integer rounding inside the transform (working).** All misses lie within 3.1 units of 2^-15 pixel of the decision and go both ways (`rcur.py`, nine 0x8ed91 pages: share rounded up
  1% at -2.5, 31% at -1, 76% at 0, 98% at +0.5). `rround.py` (354 misses + 146 others): truncating per pass is far worse than real arithmetic (296..394 wrong); rounding each
  half to nearest, all stages done horizontally then vertically stage by stage (Z h, Z v, borders h, v, 5/4 h, v, DCT h, v), no halving at the borders, and >> 2 to nearest once at the end of each level drops
  the 354 to 116..118; `rround2.py` (800 cases): 126..134 for every 5/4 form (x + (x >> 2), 25/16 in one go) and DCT half (floor, nearest, trunc), best with the last level not rounded to 2^-15
  first ((y + 256) >> 9). The rotation done vertically first is not among the 14 best. Not exact: one stage is still wrong.
- **Simplest failing cases:** sample-mdi-34720-1 / -2 p1 (0x4cd36), DC only, 3 x 3 macroblock DCs (25 25 25 | 26 25 26 | 25 25 25): pixel (y 0 and 15, x 6..9) real value 0.6 units below the decision, key rounds up;
  (24 25 26 | 25 25 26 | 25 26 27) (y 8, x 5) and (24 26 23 | 25 25 24 | 25 26 23) (y 4, x 8), same real value, key rounds down; (32 31 31 | 32 30 31 | 31 31 31) (y 9, x 4) at -0.74, down.
- **Plane edges (working): mirrored block.** Each level padded by a copy of its edge block with odd coefficients negated (c1, c3), i.e. X1 = X3 = 0 and X0 = 2 (c0 +- o1): right image edge 100% exact on every page
  with data; top 100% on sample-mdi-34720-5 p3, 99.95% (max 1) on sample-mdi-34720-1 p1, 98.7% (max 35) on sample-mdi-34720-5 p8, left and bottom 100% on sample-mdi-34720-2 p1 (35,072 px), sample-mdi-34720-1 p1 (9,280 px) and reference-34718-1
  p0, where the edge is nearly flat; zeros beyond the edge (control) 37..38%. **But on sample-mdi-34720-5 p3 / p8, with real content at the edge, left is 82.2% / 79.2% and bottom 92.6% / 68.2% exact,
  max 45:** the flat part of the rule is right, the odd (c1, c3) part of an edge block is not. Spare rows / columns need no rule: the plane is ceil'd (bands, even macroblocks), rendered whole, and cropped
  (image = plane rows H - 1 .. 0, columns 0..W - 1); the right and top "edges" of most pages are inside the plane.

### Open after render track 1 (for the next agent)
1. Plane edge: which pixels of the edge block miss, and the c1 / c3 rule there (likely no rotation at the edge, or an edge scale without 5/4: not tried). Method: `rkern.py`'s regression on the edge macroblocks only
   (sample-mdi-34720-5 left edge has 54,320 judged px per page, bottom 12,288 on p3). `redge.py` `pad()` is where the rule goes.
2. Inner integer rounding: start from `rround2.py`'s best (Z `nn` (2, 1), `2n`, DCT `fn`, (2, 1), end `n`, last `d`), cases in `rpatch.py`'s output; `rround3.py` restricts to pixels with no HP near (3416 cases, 136
   misses), so only level 2 and the DC path are in question; its 14,000 candidates were stopped unfinished after 6 minutes (about an hour on 9 cores; no result: cut it to the 136 misses plus a
   few hundred others, or to fewer candidates). Ideas not tried: the >> 2 placed after the 5/4 or before the borders; 5/4 or halves shared between stages (2-D butterflies); 2-D order per 4 x 4 block;
   exactly the four DC-only cases above first (few operations are active there).
3. Chroma (order, layout, steps) and the colour transform: untouched. The 1/256 rounding step says where the colour transform probably sits (values with 8 fraction bits); lead, not tested.
4. Not judged: pixels whose chroma streams are not empty (so most of 0xd567: 40,960 + 1,122,304 grey px only, sample-mdi-34718+34720-3 and reference-34720-1 have none inside the mask), other pages of
   sample-mdi-34720-3, -4, sample-mdi-34718+34720-*. Pages listed above are all that was measured.

## Render track 2 (2026-11-24)
Probes: `rekern.py` (edge kernels, no model), `redge2.py` (the edge rule, judged per edge and on whole pages). `planes.py` now takes tiles with one substream (grey pages: sample-mdi-34718+34720-3
and others; it stopped on them with an index error). All 74 34720 images (14 files with one) were decoded and keyed; the whole-page judge below takes every tile whose 3 x 3
neighbours are grey, **edges included** (track 1 left 2 to 3 tile rows / columns out).

- **Plane edges (settled).** Regression at the left edge, other axis exact (`rekern.py`, sample-mdi-34720-5 p1, p3-8, 8786 rows, rms .25 = the floor): level 2's samples S0, S1 of the edge block =
  1.25 c0 + .756 c1 + .992 c2 + 1.621 c3 and 1.25 c0 + 1.75 c1 - .998 c2 - .374 c3 (se .002), level 1's c1 .767, 1.768, c2 + c3 2.646, -1.382. In closed form (o1 = c1 + c3 / 2, o3 = c3 - c1 / 2,
  as in the interior): **a 2-point step, the same at every edge: U = c0 +- o1, T = c2 +- o3 (+ low edge, - high edge), the edge's two samples in plane order = 5/4 U + T, 5/4 U - T.** Same
  at both levels, both axes, corner included. The high edge is track 1's mirrored block; the low edge is not (the mirror would be 5/4 U - T, 5/4 U + T): the T sign is kept and not mirrored, so
  the track 1 misses. Spare rows / columns need no rule: the plane is whole macroblocks (even count; bands), rendered whole, then cropped.
- **Result, wrong / pixels in the 10 rows or columns the rule reaches:** low columns 0 / 648,710 (39 pages, 167,990 in macroblocks with LP or HP), low rows 0 / 741,290 (28 pages, 51,520), high columns 0 /
  46,712 (3 pages, 40,100), high rows 0 / 76,003 (5 pages, 14,864). Per header: 0x8ed91 low only (sample-mdi-34720-5, 10 pages, 96,660 AC px), 0x4cd36 all four, 0xd567 low only (85,550 px, only 1,120
  with AC). **Held out:** the rule came from sample-mdi-34720-5's left edge; every other file (sample-mdi-34718+34720-4 p0: left 34,980 px, right 34,980 px, bottom 24,960 px, all 0 wrong;
  -6 p3, sample-mdi-34720-3 p4, -4 p0, -1, -2) and every right, top, bottom edge were never in the fit. Where no spare is < 10 px from the plane end (top, right of most pages) the edge is not seen.
- **Controls, wrong pixels:** low columns, mirror (sl -1) 31,268 and norot 24,359 of 34,980 (sample-mdi-34718+34720-4 p0), 11,213 / 10,445 of 34,110 (sample-mdi-34720-5 p8); no 5/4 at the edge 34,963 / 34,110; high
  columns, sh -1 31,722, no 5/4 34,977, norot 24,553 of 34,980; high rows sh -1 10,887, norot 7,548, no 5/4 14,383 of 14,400 (sample-mdi-34720-4 p0), 2,312 / 1,836 / 7,008 of 7,008 (-6 p3).
- **Whole pages, all edges and all grey tiles: 654 wrong of 167,811,071 pixels, 58 pages, no page with an error above 1** (real arithmetic inside). sample-mdi-34718+34720-4 p7 is left out: its key
  is 16 grey levels (0, 17, 34, ...), an error-diffused picture, not a key. Pages with 0 judged pixels (chroma in or beside every tile): the 15 others.

Integer rounding inside (not exact; two bounded searches used, stopped as the brief says). Probes: `rcases.py` (21,543 distinct near-decision cases of the 58 pages, edges out, 642 misses),
`rcell.h` / `rcell.c` (stage-wise and pass-wise evaluator in C, one operation changed at a time), `rpass.h` / `rpass.c` (annealing over pass-wise modes and granularities), `rsamp.py` (level 2's samples), `rlev1.c`
(exhaustive level 1 on integer samples), `rround4.py` (whole pages). The C ones run on the Mac beside the scratch `out/`.
- **0x4cd36 is the place to solve it:** q = 50348 = 4 x 12587, so the level-2 rotations are exact there and its misses lie within 0.82 units of the decision (0x8ed91: 3.1). Transition of the key's decision for DC / LP-only
  cases, real arithmetic: 1% up at t = -0.8, 25% at -0.5, nothing between -0.38 and +0.43, all up above.
- **Level 2's samples are integers before level 1, rounded to nearest (working; the one strong effect).** With S = floor(S + 1/2) and level 1 exact, the 0x4cd36 transition sharpens to t' -0.19 .. 0 (real arithmetic -0.85 .. 0), and
  the threshold is about -0.11. Control: S floored, transition -1.75 .. -0.45; S raised from a fraction of 7.5 / 16 up, 61 wrong against 64; from 7 / 16, 78; from 6 / 16, 134; S lowered when its fraction is below 8.5 / 16, 81, below 10 / 16, 166
  (classes 0 + 1, |t| < 4, threshold fitted each time). So the rounding sits at 8 / 16 within half a sixteenth, with about 7% exceptions, all **upwards** (S one higher with a fraction of 5..7.75 / 16):
  level 2's operations before the shift round up now and then.
- **Level 1 works at a finer grain than 1 unit (working):** the t' -0.19 .. 0 left is at most 0.76 of a quarter unit, i.e. its result is not divided by 4 before the + 64 (nearest at 2^-17 pixel: y_raw + 256 >> 9), and
  its operations round upwards. Level 1's final rounding to 2^-15 is **ruled out** at 0x4cd36 (352 wrong nearest, 109 trunc, against 97, class 1, level 2's samples nearest).
- **Best order on whole pages:** S = floor(S + 1/2), level 1 real, + 64.125 instead of + 64 (the last is a stand-in for level 1's roundings, fitted on 0x4cd36 cases). Wrong pixels, 58 pages, real / this: 0x4cd36 230 / **93** of 96.5 million
  (S nearest with + 64: 193, + 64.25: 160, + 64.5: 446), 0x8ed91 408 / 433 of 69.3 million (nothing gained: its level-2 rotations round too), 0xd567 16 / 15 of 1.97 million. Per page, real / this: 34718+34720-1 p0 8 / 0; 34718+34720-3 p24 2 / 2; 34718+34720-3 p38 4 / 4; 34718+34720-3 p40 1 / 1; 34718+34720-3 p48 2 / 2; 34718+34720-3 p49 3 / 3; 34718+34720-3 p50 2 / 2; 34718+34720-3 p51 1 / 1; 34718+34720-4 p0 112 / 63; 34718+34720-4 p2 8 / 4; 34718+34720-5 p0 11 / 4; 34718+34720-6 p3 1 / 2; 34719+34720-1 p1 1 / 0; 34720-1 p0 13 / 0; 34720-1 p1 32 / 0; 34720-2 p1 2 / 2; 34720-3 p1 13 / 1; 34720-3 p2 1 / 1; 34720-3 p3 0 / 1; 34720-3 p4 16 / 5; 34720-3 p5 4 / 4; 34720-4 p0 9 / 6; 34720-5 p0 25 / 23; 34720-5 p1 3 / 5; 34720-5 p2 33 / 34; 34720-5 p3 55 / 66; 34720-5 p4 58 / 60; 34720-5 p5 58 / 69; 34720-5 p6 26 / 29; 34720-5 p7 48 / 45; 34720-5 p8 48 / 52; 34720-5 p9 54 / 50.
  No page is held out from the + 64.125 (the cases come from all 58); sample-mdi-34720-1 p1 32 / 0, p0 13 / 0, sample-mdi-34718+34720-1 p0 8 / 0 are DC-only misses.
- **DC-only cases at 0x4cd36 (3,635, 44 misses):** 45 of 76,801 integer orders are exact, but every one that is fails on the DC / LP cases (5,786, 125 misses): the best of the 15,498 orders within 1 wrong of it on the
  DC-only ones leaves 113. **Ruled out** on these two sets together: all operations at granularity 1, the same modes and pass order at both levels, level 2's end nearest; stage-wise or pass-wise, joint 25/16 or two 5/4s, any mode of floor, ceil, nearest,
  nearest-down (halves floor / ceil / exact), in either pass order.
- **Annealing (a two-level form on `rcell.h`, not kept: 1,380 restarts; `rpass.c`: 684 restarts, 4 passes free), 1,282 cases, 169 misses:** best 24 wrong, all the best runs the same shape: pass-wise, **level 2 horizontal pass first, level 1 vertical pass first**,
  level 2's samples nearest, level 1's operations at a quarter unit with an upward bias. Ablation from real arithmetic (all other ops exact): S nearest 169 -> 141 for every pass order; with a fine ceil at level 1's first pass h-v / v-h: 53, against
  88, 108, 126 for the other three orders. The 24 left are the exceptions above; the fine modes (granularity 1/4) are a fit, not a finding.
- **Level 1 alone, on 137 cases whose S are unambiguous (no fraction in 4..9 / 16):** 334,368 orders, none exact; best 3 wrong (24 orders), all pass-wise vertical first, granularity 1/2.

### Open after render track 2 (for the next agent)
1. Inner rounding, 93 + 433 + 15 wrong of 167.8 million (no error above 1). Next: (a) solve level 2 alone at 0x4cd36: the cases where exactly one S has a fraction in 4..8 / 16 and level 1's threshold separates (`rsamp.py`'s
   "one S in [4,8)" table: 5.25: 5 down 2 up, 5.75: 5 / 1, 6.25: 5 / 1, 6.75: 6 / 3, 7: 7 / 1, 7.5: 0 / 5, 7.75: 2 / 1, the whole sixteenths 0 up of 8..15 each: quarters of a sixteenth, so slots with odd LP in both axes, round
   up). (b) Not tried: 32-bit float arithmetic (values of 2^22..2^24 have a grain of 1/4..1, which would give a value-dependent grain like the fitted one); 5/4 as x + x / 4 with the two axes' scale shared; roundings at each pass's
   halving (END) with inputs at 4 x. (c) then 0x8ed91's rotations (odd q). Cases: scratch render2/out/csB.npz, csB.bin, l1.bin (rebuild with `rcases.py`).
2. Edges on 0xd567: 85,550 px exact, but only 1,120 in macroblocks with AC, no right or top edge; 0x8ed91 has no right or top edge inside the 10-pixel reach. The rule is level- and header-blind in the code of the 0x4cd36 pages.
3. Chroma (other agent), colour transform, the pixels beside chroma. sample-mdi-34718+34720-4 p7's key is an error-diffused 16-level picture: not a key for anything here.

## Chroma track 1 (2026-11-24)
Scope: the two chroma streams and the colour transform. Probes: `cplanes.py` (three components to coefficient planes), `cbase.py` (loader, judge), `ckern.py` (kernels, no model), `cpos.py` (HP
positions), `cup.py` (upsampling, no filter model), `crend.py` (**the form to write the decoder from**; whole pages, controls), `cnear.py` (what the misses are). Sources: MDI bytes and the key only; no new
document read. Baseline: this branch's luma (Render track 1, real arithmetic inside).

- **What the two streams are (settled).** Regressing each stream's DC x header on the key's R, G, B block means (32 x 16 px): stream 1 = R - B (weights .68 0 -.68), stream 2 = G - (R + B) / 2 (-.34 .67 -.33), Y =
  (R + 2 G + B) / 4 (.32 .65 .31; sample-mdi-34720-1 p0, same ratios on 0xd567 and 0x8ed91 pages). So **Y = (R + 2G + B) / 4, Co = (R - B) / 2, Cg = (2G - R - B) / 4, streams in the order Y, Co, Cg**, all with the same gain.
- **Geometry (settled).** A chroma macroblock is 32 x 16 px: chroma is 2:1 across, 1:1 down, m / 2 macroblocks left to right, 16 x 16 samples each. DC / LP: the luma scan and transform (free-regression kernels, reference-34720-1 p0:
  every LP slot's column kernel = luma's, correlation .9998 to 1.0000; the row kernel is luma's, upsampled).
- **HP of chroma (settled): only the positions with y <= 1 are coded**, full count 1024 = 8 x 128 symbols: after DC + LP (16 m), groups (x, y) = {(1,0) (0,1) (1,1)}, {(2,0) (2,1)}, {(3,0) (3,1)}, i.e. luma's scan with
  y >= 2 left out, 16 m x size symbols each, Hilbert blocks and slot interleave as luma. First evidence: luma's groups put nothing at (0,2) (1,2), kernels < 10% of the size; then `cpos.py`'s projection: the winner holds 59.6% / 6.7% / 9.1% / 1.4% of the residual
  energy (Co, sample-mdi-34719+34720-1 p1), the runner-up 0.08% / 0.22% / 0.07% / 0.04%; Cg 45.6% / 10.2% / 11.6% / 2.6% against <= 0.25%; reference-34720-1 p0 the same positions (57.7% / 6.5% / 5.7% / 0.9%, Cg 51.4% / 6.4% / 5.3% / 0.8%).
- **Steps (settled on 0xd567; HP weak elsewhere):** as luma, HP = header, DC / LP q = round(0.16 header). (The header holds the value twice, at 48 and 52; always equal here, so one may be the chroma's: not decidable.)
- **Upsampling (settled).** `cup.py`: pixel 2k = 3/4 s[k] + 1/4 s[k - 1], 2k + 1 = 3/4 s[k] + 1/4 s[k + 1]: weights .250 / .750 (+-.001 on sample-mdi-34719+34720-1 p1 and reference-34720-1 p0, +-.005 on sample-mdi-34720-1 p0 and 4+34720-1 p3; sample-mdi-34720-2
  p0 is looser, +-.06, little data), every other offset and every other row 0, largest residual 0.5. Integer form (3 a + b + 2) >> 2 on values already rounded to 1/256: the other forms (`v1`, two pages, wrong px
  of 6,483,456 / 13,181,440; the first page decoded with the old HP layout: the claimed form then has 968 wrong there, 133 with the right one): real 10483 / 44976, floor 16983 / 76538, + 1 9707 / 43323, + 2 **968 / 1895**, trunc 15620 / 57581, rounding after upsampling 8540 / 36416, one rounding at the very end 12108 / 47819.
- **Colour transform and final rounding (settled): each component to 1/256 pixel, nearest (floor((y + 64) / 128), y in 2^-15 px, no 128), chroma upsampled; R = Y + Co - Cg, G = Y + Cg, B = Y - Co - Cg; pixel = (x >> 8) + 128,
  clipped once at the end.** With chroma zero this is track 1's luma formula. No lifting remainder, no clip before the sum.
- **Result, away from the plane's edges (2 to 3 bands and 1 to 2 tiles left out), wrong px / px, no pixel of any page off by more than 1:** 0x4cd36 25 pages 5554 / 233,618,944 (99.9976% exact); 0xd567 12 pages 14571 / 96,633,856 (99.9849%);
  0x8ed91 10 pages 798 / 69,285,888 (99.9988%); all 47 pages 20,923 / 399,538,688, 193,013,024 of them coloured. Within 1: 100% on all 47. Per page (exact %, wrong px): reference-34718-1 p0 99.9968, 158; reference-34720-1 p0 99.9900, 1286;
  sample-mdi-34718+34720-1 p0 p2 p3 p4 99.9951 339, 99.9965 244, 99.9965 241, 99.9969 216; -2 p0 99.9956 303; -3 p0 p3 p21 p24 p28 p37 p41 99.9855 1006, 99.9791 1447, 99.9798 1401, 99.9810 1394, 99.9878 845, 99.9887 781, 99.9816 1277;
  -4 p0 p1 p2 p5 p6 p8 99.9987 87, 99.9961 271, 99.9969 215, 99.9966 235, 99.9982 122, 99.9956 307; -5 p0 99.9984 201; -6 p3 99.9999 16; sample-mdi-34719+34720-1 p1 99.9856 1895; sample-mdi-34720-1 p0 p1 99.9969 435, 99.9995 67; -2 p0 p1 99.9979 133, 99.9999 5;
  -3 p0..p5 99.9966 441, 99.9987 181, 99.9992 100, 99.9952 668, 99.9993 90, 99.9972 393; -4 p0 99.9988 86; -5 p0..p9 22, 155, 58, 80, 71, 68, 60, 56, 94, 134 (99.9978..99.9997); sample-mdi-4+34720-1 p3 99.9882 816; -2 p0 p1 99.9840 1174, 99.9830 1249.
- **Held out.** The layout, positions and weights came from reference-34720-1 p0 and sample-mdi-34719+34720-1 p1, the roundings from the latter and sample-mdi-34720-2 p0; the stream identification and `cup.py` also ran on sample-mdi-34720-1 p0, -5 p4 and 4+34720-1 p3. Whole files
  never in any fit: reference-34718-1, sample-mdi-34718+34720-1, -2, -3 (7 of its 34 pages scored), -4, -5, -6, sample-mdi-34720-3, -4, 4+34720-2; 0x8ed91 entered only through one DC regression.
- **Controls (`CTL=1`), wrong px on sample-mdi-34720-5 p1 (0x8ed91) / -2 p0 (0x4cd36) / 34718+34720-3 p24 (0xd567); claimed 155 / 133 / 1394:** up + 0 11864 / 16156 / 51209, + 1 6033 / 8876 / 29071, + 3 7511 / 8204 / 29431; weight 95/128 11820 / 19241 / 396329,
  97/128 10712 / 19401 / 396034; no interpolation 335379 / 452186 / 3654117; b on the other side 624485 / 752412 / 4232480; chroma q +-1 262, 436 / 1065, 1101 / 34129, 34220; HP step +-1 155, 155 / 133, 133 / 2028, 1951 (not told apart where chroma HP is <= 2); chroma
  rotation .495 1598 / 19720 / 299030, 5/4 - .001 51277 / 169671 / 819173, DCT half .505 40839 / 42980 / 353720; chroma half 0, 32, 96 10593, 6269, 7150 / 17623, 10323, 11932 / 51027, 29040, 29215; Co + 1, Cg + 1 (1/256) 47391, 52858 / 33481, 43328 / 58074, 83003;
  final +-1 44064, 51106 / 44208, 42897 / 80507, 80623; Co and Cg swapped 3267749 / 4235663 / 6258135; floor of each plane to pixels first 3271637 / 3846091 / 6171116; Y clipped before the sum 172 / 3299 / 1394 (no clip on the last page's values).
- **What is left is luma's inner rounding, seen five times per pixel (settled as far as it can be).** `cnear.py`: a wrong pixel becomes right when the plane values entering it that lie within 1 unit (2^-15 px) of their 1/256 decision move by one: 92.3% (sample-mdi-34720-5 p1), 100% (34720-2 p0, 34720-3 p3),
  70.5% (34718+34720-3 p24; 94.7% within 2 units, 99.9% within 4); control, random right px that such a step would change: 0.017%, 0.014%, 0.028%. Same cause as track 1's misses, so it goes when the integer rounding does.
- **Edges of the chroma plane.** With the edge rule of Render track 2 (branch mdi-23/34720-render, commit 3c2f33e, `redge2.py`, read not merged) on all three components and the whole image scored: 40 pages (the 47 without the 7 of sample-mdi-34718+34720-3) 20,748 wrong of 422,269,490; the 31 pages with nothing of open items 1 and 2: 9210 of 305,178,851, none off by more than 1; the first and last 16 rows / columns hold
  0 to 7 wrong px each, except as below and open items 1 and 2. **Right edge, settled for even widths:** the chroma is cut to the image's ceil(W / 2) columns and the last one repeated before upsampling; last column wrong: repeat 0 (reference-34718-1 p0, sample-mdi-34718+34720-1 p0, p3), 1 (others); the plane's own next column 1465, 269, 590; mirror 949, 153, 287; zero 2245, 1076, 1728.
  **Left edge (working): s[-1] = s[0]**; only sample-mdi-34718+34720-4 p8, 3 px, speaks for it against s[-1] = s[1]: mirror 3 wrong, repeat 0. Zero is out (335 to 3498 wrong).

### Open after chroma track 1 (for the next agent)
1. **Right end of odd-width images.** Wrong px in the last 16 columns (of them in the last column; max error): W 3307 reference-34720-1 p0 214 (153; 1), sample-mdi-34718+34720-5 p0 7 (5; 1), sample-mdi-34720-3 p0 2916 (1860; 14); W 2539 sample-mdi-34720-2 p1 541 (390; 1), p0 0;
   W 4523 sample-mdi-34720-3 p4 18 (12; 1); W 3507 sample-mdi-4+34720-2 p0 986 (705; 6), p1 1042 (738; 2). No even-width page shows it. The misses reach past the last column, so its left neighbour W - 2 (which uses the last chroma sample) is wrong too.
   Lead, not tried: the chroma cut to floor(W / 2) columns and its last one repeated. `crend.py`: `n = (d['W'] + 1) // 2` in `render` and in the `EDGE` block.
2. **A few wrong px in the top 16 rows of odd-height images:** sample-mdi-34720-1 p0 32, p1 24 (H = 3307, W = 4676, so not the last column); not examined (which row, which channel). Chroma has no vertical interpolation inside, so look at the plane end first.
3. The inner integer rounding (track 1's item 2), now with more data: 19,085 of the 20,923 wrong pixels are coloured (9.9e-5 of the coloured pixels, 8.9e-6 of the grey), and 0xd567 has the most (14571 px).
4. sample-mdi-34718+34720-4 p7: header u16s at 80 / 82 are 1, 1 (3, 3 on the other 74 pages): one component, one substream per tile (`cplanes.py` takes it: the missing ones are empty). Its key is not a decoder key: 16 grey levels (multiples of 17), 8-bit TIFF. 98.7% of the
   pixels are one of the two neighbouring levels of the render, 16 x 16 block means differ by sd .34, mean .15; an ordered 16 x 16 dither explains 95.8%, so it is dither or error diffusion in the converter, not exactly determined. **Header 80 / 82 = components (1 or 3)** is settled, the output of such pages is not.
5. `ckern.py` was run with the old HP layout (its DC / LP kernels are what is quoted); its HP list is now the right one and has not been rerun. `cpos.py` and `cup.py` are the scratch scripts cleaned up; `cpos.py` was rerun and reproduces the quoted numbers (all positions on 34719+34720-1 p1 and reference-34720-1 p0, both components; sample-mdi-4+34720-2 p0, the held-out page, is in scratch only), `cup.py` was not rerun.

## Edge track 1 (2026-11-24)
Probes: `ptcfull.h` / `ptcfull.c` (C, no libraries: MDI bytes to whole image, scored against the LZW key; 0.35 s a page). It is an independent rewrite of `cplanes.py`, `redge2.py`, `crend.py`: baseline counts equal theirs
(sample-mdi-34720-2 p1 538 wrong in the last 16 columns, -1 p0 32 / p1 24 in the top rows, 34720-3 p0 2900). No new source.

- **Right end of odd widths (settled): the chroma is cut to floor(W / 2) columns and its last one repeated**, so the last two columns W - 2 and W - 1 hold s[floor(W/2) - 1] alone on one side. Wrong px in columns W - 2, W - 1 (all misses are there), ceil(W / 2) as before / floor (`ODD=1`):
  sample-mdi-34720-2 p1 150, 390 / 0, 0; p0 0, 0 / 0, 0; -3 p0 1053, 1860 / 0, 0; -3 p4 6, 12 / 0, 0; reference-34720-1 p0 59, 153 / 0, 0; sample-mdi-4+34720-2 p0 275, 705 / 0, 0; p1 297, 738 / 0, 0; sample-mdi-34718+34720-5 p0 2, 5 / 0, 0.
  Controls on the same pages: chroma not cut 0, 0 better nowhere (the counts of ceil), ceil with s[k] alone in the last column 150, 517; 1053, 2090; 6, 58; 59, 198; 275, 866; 297, 918. Even widths: floor = ceil. W = 1 would leave no chroma column: not in the media.
- **Top rows of odd-height pages (settled: not an edge).** The 32 (sample-mdi-34720-1 p0, rows 1 - 4, 10, 11) and 24 (p1, rows 1 - 4, 11) have R = G = B wrong by +1 in the key wherever chroma is 0; all are one value, luma y / 128 + 1/2 = 24063.995 (0.005 of 1/256 under the key's 24064): a DC-only
  value repeated along the page, the inner rounding. The 5 in sample-mdi-34720-3 p0's first 16 rows (21 were 16 of the right end and 5 of these) lie in rows 2, 4, 7, 9, 15, colour, 4 of 5 with Y or a sum within 0.004 of 1/256 of a decision: the inner rounding too.
- **Upsampling rounding, redone with the right layout (settled):** wrong px on sample-mdi-34720-2 p0 / -5 p1 / 34719+34720-1 p1 (whole images): (3 a + b + 2) >> 2 **151 / 165 / 2113** (the same: a + ((b - a + 2) >> 2); (a + ((a + b) >> 1) + 1) >> 1); + 0 18797 / 12253 / 87951; + 1 10276 / 6236 / 49671; + 3 9379 / 7742 / 49867;
  truncation toward zero 17288 / 7827 / 65448; before the 1/256 rounding 8972 / 5282 / 41660; alternating 1, 2 5194 / 3215 / 25926; alternating 2, 1 5233 / 3186 / 25858; ties to even 6057 / 2889 / 27301; (2 a + 2 ((a + b + 1) >> 1) + 2) >> 2 as + 3.
- **Integer rounding: solved, exact.** `eround.c` (whole pages, every operation of every pass roundable to a grain, coordinate descent on the six pages sample-mdi-34720-1 p0 p1, -2 p0, -5 p1 p3, 4+34720-2 p0, bands 70 - 129). The way: (1) no halving at a pass's end and 5/4 as 5 x
  with the rest x 4 (nothing rounded but the rotations' halves) with ties up: wrong px on the six pages, real arithmetic 559 99 151 165 83 1376, this 397 73 94 166 64 721, best pass order level 2 rows first, level 1 columns first; (2) descent from there, crop of the six pages: 501 -> 380 (level 2 pass 1: 5/4 rounded up to 1/2) -> 342, 301 (level 2 pass 2 halves rounded up at 1/2) ->
  226 (its 5/4 up at 1/4) -> 99 (level 1 pass 1's 5/4) -> 85, 61 -> **0** (level 1 pass 2's). All 24 places then have one meaning: **one integer pass, the same four times** (MDI-FORMAT 10 "Pixels"): h(x) = (x + 1) >> 1 on c3, c1 and on s in X0 = 2 s + h(s), everything else exact, (v + 8) >> 4
  after level 2, (v + 1024) >> 11 at the end. Step (1) is eround's `VEC=15,15,0,0,0,0,7,7,0,0,0,23,15,15,0,0,0,0,7,7,0,0,0,0`; the solution `15,15,10,0,0,0,10,10,6,0,0,23,15,15,10,0,0,0,10,10,6,0,0,0`. 32-bit float in the transform is **ruled out** (commit 57810b7's `ptcfull`, `-DT=float`; wrong px 537 104 162 194 84 1364, against real 559 99 151 165 83 1376; with level 2's samples rounded 334 68 115 211 90 1356).
- **Whole pages with the final rules (`ptcfull`, no arguments: all pages): 75 pages, 74 with a usable key, all 74 without one wrong pixel; 717,979,730 px, 407,650,254 coloured.** By header: 0x4cd36 25 pages 279,087,504 px; 0xd567 39 pages 352,143,936; 0x8ed91 10 pages 86,748,290. Largest value before the last shift 2^26.7.
  Held out: the six pages of the fit aside, 68 pages (the 7 + 27 of sample-mdi-34718+34720-3 among them); on the six, rows outside the crop.
- **Controls on the exact form**, wrong px on the six pages, whole (claimed 0), one operation changed (L2p1 = level 2 pass 1, ...; r3 = h(c3), r1 = h(c1), u5 = 5/4, x3, x1 = the butterfly's halves, end = the pass's result; "exact" = no rounding there; grains are in units of eround.c's unnormalised arithmetic):
  claimed 0; L2p1 r3 floor 1707; L2p1 r3 exact 937; L2p1 r1 floor 1160; L2p1 r1 exact 688; L2p1 u5 floor 971; L2p1 u5 exact 499; L2p1 x3 rounded to grain 2^0 floor 367; L2p1 x3 rounded to grain 2^0 ceil 357; L2p1 x1 rounded to grain 2^0 floor 446; L2p1 x1 rounded to grain 2^0 ceil 470; L2p1 end rounded to grain 2^0 floor 1705; L2p1 end rounded to grain 2^0 ceil 1500; L2p2 r3 floor 419; L2p2 r3 exact 213; L2p2 r1 floor 475; L2p2 r1 exact 272; L2p2 u5 floor 216; L2p2 u5 exact 216; L2p2 x3 rounded to grain 2^-1 floor 92; L2p2 x3 rounded to grain 2^-1 ceil 101; L2p2 x1 rounded to grain 2^-1 floor 139; L2p2 x1 rounded to grain 2^-1 ceil 115; L2p2 end floor 4395; L2p2 end ceil 3417; L2p2 end ties down 462; L2p2 end exact 1471; L1p1 r3 floor 213; L1p1 r3 exact 116; L1p1 r1 floor 426; L1p1 r1 exact 217; L1p1 u5 floor 884; L1p1 u5 exact 371; L1p1 x3 rounded to grain 2^0 floor 99; L1p1 x3 rounded to grain 2^0 ceil 109; L1p1 x1 rounded to grain 2^0 floor 480; L1p1 x1 rounded to grain 2^0 ceil 432; L1p1 end rounded to grain 2^0 floor 1020; L1p1 end rounded to grain 2^0 ceil 810; L1p2 r3 floor 113; L1p2 r3 exact 51; L1p2 r1 floor 92; L1p2 r1 exact 57; L1p2 u5 floor 185; L1p2 u5 exact 185; L1p2 x3 rounded to grain 2^-1 floor 21; L1p2 x3 rounded to grain 2^-1 ceil 21; L1p2 x1 rounded to grain 2^-1 floor 105; L1p2 x1 rounded to grain 2^-1 ceil 85; L1p2 end rounded to grain 2^-1 floor 0; L1p2 end rounded to grain 2^-1 ceil 305; L2p1 5/4 on U, V apart 576; L2p1 5/4 after halving 1536; L2p2 5/4 on U, V apart 109; L2p2 5/4 after halving 342; L1p1 5/4 on U, V apart 430; L1p1 5/4 after halving 838; L1p2 5/4 on U, V apart 83; L1p2 5/4 after halving 204.
  L1p2 "end ... floor 0" is the same by construction (floor then floor). Pass order on 13 pages (reference-34718-1, sample-mdi-34718+34720-1, 34720-2, 4+34720-2, 34718+34720-4 p0 p8, 34720-5 p1 p3): both levels rows first 1525, level 2 columns / level 1 rows 4364, both columns first 3611, claimed 0.
- **Left edge (settled now that the arithmetic is exact):** s[-1] = s[0]: 0 wrong on all 74 pages; the 13 pages: mirror s[1] 3 wrong (sample-mdi-34718+34720-4 p8, one by more than 1), zero 17,263. Right end of odd widths on the 13: ceil 2555, not cut 6048. Upsample + 1 149,536, + 3 152,656.
- **One component (settled for the decode).** sample-mdi-34718+34720-4 p7: IFD SamplesPerPixel 1, Photometric 1 (the other 74: 3, 2), header u16 80 = 82 = 1 (others 3, 3), one substream per tile, ending exactly at the tile's end (every tile). Key: 8-bit grey, 16 values (multiples of 17). `dith.c`: 4,065,334 of 4,115,904 px are one of the two levels
  around the decoded grey; every value of the 256 occurs; mean of key less render over 16 x 16 blocks -0.148, sd 0.341 (16,068 blocks); a threshold per cell position (one for all levels) explains 86.1% (1 x 1), 94.0% (4 x 4), 95.8% (8 x 8), 96.4% (16 x 16, 32 x 32), 86.1% to 88.7% for cells not a multiple of 2 or 4: an ordered, not exactly determined, dither drawn by the converter; not pursued (the brief: its own drawing).

### Per page, final rules
- reference-34718-1 p0 2504x2484 0x4cd36: 6219936 px, 4938089 coloured, **0 wrong**
- reference-34720-1 p0 3307x4676 0xd567: 15463532 px, 15218558 coloured, **0 wrong**
- sample-mdi-34718+34720-1 p0 2504x3498 0x4cd36: 8758992 px, 6691187 coloured, **0 wrong**
- sample-mdi-34718+34720-1 p2 2504x3498 0x4cd36: 8758992 px, 8724668 coloured, **0 wrong**
- sample-mdi-34718+34720-1 p3 2504x3498 0x4cd36: 8758992 px, 8717562 coloured, **0 wrong**
- sample-mdi-34718+34720-1 p4 2504x3498 0x4cd36: 8758992 px, 8731088 coloured, **0 wrong**
- sample-mdi-34718+34720-2 p0 2504x3498 0x4cd36: 8758992 px, 8754444 coloured, **0 wrong**
- sample-mdi-34718+34720-3 p0 2480x3507 0xd567: 8697360 px, 8264044 coloured, **0 wrong**
- sample-mdi-34718+34720-3 p3 2480x3507 0xd567: 8697360 px, 8055501 coloured, **0 wrong**
- sample-mdi-34718+34720-3 p21 2480x3507 0xd567: 8697360 px, 7237826 coloured, **0 wrong**
- sample-mdi-34718+34720-3 p22 2480x3507 0xd567: 8697360 px, 5981687 coloured, **0 wrong**
- sample-mdi-34718+34720-3 p23 2480x3507 0xd567: 8697360 px, 6215032 coloured, **0 wrong**
- sample-mdi-34718+34720-3 p24 3507x2480 0xd567: 8697360 px, 6886228 coloured, **0 wrong**
- sample-mdi-34718+34720-3 p25 2480x3507 0xd567: 8697360 px, 7052201 coloured, **0 wrong**
- sample-mdi-34718+34720-3 p26 2480x3507 0xd567: 8697360 px, 5139751 coloured, **0 wrong**
- sample-mdi-34718+34720-3 p27 3507x2480 0xd567: 8697360 px, 6470439 coloured, **0 wrong**
- sample-mdi-34718+34720-3 p28 2480x3507 0xd567: 8697360 px, 5453416 coloured, **0 wrong**
- sample-mdi-34718+34720-3 p29 2480x3507 0xd567: 8697360 px, 6625274 coloured, **0 wrong**
- sample-mdi-34718+34720-3 p30 3507x2480 0xd567: 8697360 px, 7975508 coloured, **0 wrong**
- sample-mdi-34718+34720-3 p31 2480x3507 0xd567: 8697360 px, 5206514 coloured, **0 wrong**
- sample-mdi-34718+34720-3 p32 3507x2480 0xd567: 8697360 px, 6317360 coloured, **0 wrong**
- sample-mdi-34718+34720-3 p33 2480x3507 0xd567: 8697360 px, 7327549 coloured, **0 wrong**
- sample-mdi-34718+34720-3 p34 2480x3507 0xd567: 8697360 px, 6309828 coloured, **0 wrong**
- sample-mdi-34718+34720-3 p35 2480x3507 0xd567: 8697360 px, 7501921 coloured, **0 wrong**
- sample-mdi-34718+34720-3 p36 2480x3507 0xd567: 8697360 px, 5734774 coloured, **0 wrong**
- sample-mdi-34718+34720-3 p37 2480x3507 0xd567: 8697360 px, 4976429 coloured, **0 wrong**
- sample-mdi-34718+34720-3 p38 3507x2480 0xd567: 8697360 px, 6302830 coloured, **0 wrong**
- sample-mdi-34718+34720-3 p39 2480x3507 0xd567: 8697360 px, 7461861 coloured, **0 wrong**
- sample-mdi-34718+34720-3 p40 3507x2480 0xd567: 8697360 px, 7301136 coloured, **0 wrong**
- sample-mdi-34718+34720-3 p41 2480x3507 0xd567: 8697360 px, 6760705 coloured, **0 wrong**
- sample-mdi-34718+34720-3 p42 3507x2480 0xd567: 8697360 px, 6653175 coloured, **0 wrong**
- sample-mdi-34718+34720-3 p43 3507x2480 0xd567: 8697360 px, 6240638 coloured, **0 wrong**
- sample-mdi-34718+34720-3 p44 3507x2480 0xd567: 8697360 px, 6004289 coloured, **0 wrong**
- sample-mdi-34718+34720-3 p45 2480x3507 0xd567: 8697360 px, 6826507 coloured, **0 wrong**
- sample-mdi-34718+34720-3 p46 3507x2480 0xd567: 8697360 px, 5865469 coloured, **0 wrong**
- sample-mdi-34718+34720-3 p47 2480x3507 0xd567: 8697360 px, 5091162 coloured, **0 wrong**
- sample-mdi-34718+34720-3 p48 3507x2480 0xd567: 8697360 px, 5497162 coloured, **0 wrong**
- sample-mdi-34718+34720-3 p49 3507x2480 0xd567: 8697360 px, 7181827 coloured, **0 wrong**
- sample-mdi-34718+34720-3 p50 2480x3507 0xd567: 8697360 px, 6100596 coloured, **0 wrong**
- sample-mdi-34718+34720-3 p51 2480x3507 0xd567: 8697360 px, 6583944 coloured, **0 wrong**
- sample-mdi-34718+34720-3 p52 2480x3507 0xd567: 8697360 px, 5342575 coloured, **0 wrong**
- sample-mdi-34718+34720-4 p0 2496x3498 0x4cd36: 8731008 px, 0 coloured, **0 wrong**
- sample-mdi-34718+34720-4 p1 2496x3498 0x4cd36: 8731008 px, 8635609 coloured, **0 wrong**
- sample-mdi-34718+34720-4 p2 2496x3498 0x4cd36: 8731008 px, 5652851 coloured, **0 wrong**
- sample-mdi-34718+34720-4 p5 2516x3498 0x4cd36: 8800968 px, 8633515 coloured, **0 wrong**
- sample-mdi-34718+34720-4 p6 2516x3498 0x4cd36: 8800968 px, 8370382 coloured, **0 wrong**
- sample-mdi-34718+34720-4 p7 2496x1649 0x4cd36: 4115904 px, 0 coloured, **2454696 wrong** (key dithered to 16 levels, see above)
- sample-mdi-34718+34720-4 p8 2516x3498 0x4cd36: 8800968 px, 6938141 coloured, **0 wrong**
- sample-mdi-34718+34720-5 p0 3307x4676 0x4cd36: 15463532 px, 3424196 coloured, **0 wrong**
- sample-mdi-34718+34720-6 p3 3032x4474 0x4cd36: 13565168 px, 1152804 coloured, **0 wrong**
- sample-mdi-34719+34720-1 p1 3386x4394 0xd567: 14878084 px, 11858092 coloured, **0 wrong**
- sample-mdi-34720-1 p0 4676x3307 0x4cd36: 15463532 px, 7271578 coloured, **0 wrong**
- sample-mdi-34720-1 p1 4676x3307 0x4cd36: 15463532 px, 1335177 coloured, **0 wrong**
- sample-mdi-34720-2 p0 2539x3295 0x4cd36: 8366005 px, 5138762 coloured, **0 wrong**
- sample-mdi-34720-2 p1 2539x3295 0x4cd36: 8366005 px, 117617 coloured, **0 wrong**
- sample-mdi-34720-3 p0 3307x4676 0x4cd36: 15463532 px, 7274453 coloured, **0 wrong**
- sample-mdi-34720-3 p1 4676x3307 0x4cd36: 15463532 px, 2562061 coloured, **0 wrong**
- sample-mdi-34720-3 p2 3307x4676 0x4cd36: 15463532 px, 1586590 coloured, **0 wrong**
- sample-mdi-34720-3 p3 4676x3307 0x4cd36: 15463532 px, 9082800 coloured, **0 wrong**
- sample-mdi-34720-3 p4 4523x3098 0x4cd36: 14012254 px, 950853 coloured, **0 wrong**
- sample-mdi-34720-3 p5 4676x3307 0x4cd36: 15463532 px, 5948632 coloured, **0 wrong**
- sample-mdi-34720-4 p0 2568x3294 0x4cd36: 8458992 px, 3207592 coloured, **0 wrong**
- sample-mdi-34720-5 p0 2480x3507 0x8ed91: 8697360 px, 0 coloured, **0 wrong**
- sample-mdi-34720-5 p1 2480x3507 0x8ed91: 8697360 px, 3366075 coloured, **0 wrong**
- sample-mdi-34720-5 p2 2480x3507 0x8ed91: 8697360 px, 167168 coloured, **0 wrong**
- sample-mdi-34720-5 p3 2480x3507 0x8ed91: 8697360 px, 84791 coloured, **0 wrong**
- sample-mdi-34720-5 p4 2480x3507 0x8ed91: 8697360 px, 63674 coloured, **0 wrong**
- sample-mdi-34720-5 p5 2480x3507 0x8ed91: 8697360 px, 49764 coloured, **0 wrong**
- sample-mdi-34720-5 p6 2480x3507 0x8ed91: 8697360 px, 101716 coloured, **0 wrong**
- sample-mdi-34720-5 p7 2438x3475 0x8ed91: 8472050 px, 54036 coloured, **0 wrong**
- sample-mdi-34720-5 p8 2480x3507 0x8ed91: 8697360 px, 288893 coloured, **0 wrong**
- sample-mdi-34720-5 p9 2480x3507 0x8ed91: 8697360 px, 498419 coloured, **0 wrong**
- sample-mdi-4+34720-1 p3 2480x3507 0xd567: 8697360 px, 5013905 coloured, **0 wrong**
- sample-mdi-4+34720-2 p0 3507x2480 0xd567: 8697360 px, 8546109 coloured, **0 wrong**
- sample-mdi-4+34720-2 p1 3507x2480 0xd567: 8697360 px, 8553245 coloured, **0 wrong**

### Open after edge track 1
1. Nothing in the pixel decode of the pages in hand. Not measured: small pages (narrow tiles), header values other than the three, several strips a page.
2. The converter's dither of a one-component page (not needed).
