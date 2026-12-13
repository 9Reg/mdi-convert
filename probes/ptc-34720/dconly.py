"""Tiles whose Y count is small: print counts, Y bits and the TIFF block's 16 macroblock means.
usage: dconly.py <base> <page> <maxYcount> <n> [rowoff]"""
import sys, struct
import numpy as np
from tiles import strip34720, bands, tiles
from simple import subs
base, pg, mc, n = sys.argv[1], int(sys.argv[2]), int(sys.argv[3]), int(sys.argv[4])
off = int(sys.argv[5]) if len(sys.argv) > 5 else 0
d = strip34720('/m/%s.mdi' % base, pg); B = bands(d)
H, W = struct.unpack_from('<II', d, 60); TW = struct.unpack_from('<H', d, 84)[0]
ref = np.load('/s/out/%s-p%d.npy' % (base, pg)).astype(float)
k = 0
for bi, b in enumerate(B):
    r0 = H - 16 * (bi + 1) + off
    if r0 < 0: continue
    for ti, t in enumerate(tiles(b)):
        s = subs(t)
        if s[0][0] > mc or len(t) == 33: continue
        blk = ref[r0:r0 + 16, ti * TW:(ti + 1) * TW]
        if blk.shape[1] < TW: continue
        mb = blk.reshape(16, TW // 16, 16, 3).mean(axis=(0, 2))
        print('b%d t%d counts %s Y %s' % (bi, ti, [x[0] for x in s], s[0][1].hex()))
        print('   C1 %s C2 %s' % (s[1][1].hex(), s[2][1].hex()))
        print('   mb meanRGB', ' '.join('%d,%d,%d' % tuple(m) for m in mb), 'std %.1f' % blk.std())
        k += 1
        if k >= n: sys.exit()
