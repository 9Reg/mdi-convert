"""Band/tile placement against the answer key: for row offsets r, how many 33-byte white tiles cover a
TIFF block that is all 255? usage: flatmap.py <base> <page>"""
import sys, struct
import numpy as np
from tiles import strip34720, bands, tiles
base, pg = sys.argv[1], int(sys.argv[2])
d = strip34720('/m/%s.mdi' % base, pg); B = bands(d)
H, W = struct.unpack_from('<II', d, 60); TW = struct.unpack_from('<H', d, 84)[0]
ref = np.load('/s/out/%s-p%d.npy' % (base, pg))
white = []
for bi, b in enumerate(B):
    for ti, t in enumerate(tiles(b)):
        white.append((bi, ti, len(t) == 33))
print('H', H, 'W', W, 'bands', len(B), 'white tiles', sum(w for _, _, w in white), 'of', len(white))
for mode in ('bottomup', 'topdown'):
    for off in range(-20, 21, 4):
        agree = tot = 0
        for bi, ti, w in white:
            r0 = (H - 16 * (bi + 1) + off) if mode == 'bottomup' else (16 * bi + off)
            if r0 < 0 or r0 + 16 > H: continue
            blk = ref[r0:r0 + 16, ti * TW:(ti + 1) * TW]
            isw = bool((blk == 255).all())
            tot += 1; agree += (isw == w)
        print(mode, off, agree, tot)
