"""DC-only tiles: show the Y bits next to the answer key's (mb mean - 128) / step for the 16 macroblocks.
usage: dcbits.py <base> <page> <step> <n> [skip]"""
import sys, struct
import numpy as np
from tiles import strip34720, bands, tiles
from simple import subs
base, pg, step, n = sys.argv[1], int(sys.argv[2]), float(sys.argv[3]), int(sys.argv[4])
skip = int(sys.argv[5]) if len(sys.argv) > 5 else 0
d = strip34720('/m/%s.mdi' % base, pg); B = bands(d)
H, W = struct.unpack_from('<II', d, 60); TW = struct.unpack_from('<H', d, 84)[0]
ref = np.load('/s/out/%s-p%d.npy' % (base, pg)).astype(float).mean(axis=2)
k = 0
for bi, b in enumerate(B):
    r0 = H - 16 * (bi + 1)
    if r0 < 0: continue
    for ti, t in enumerate(tiles(b)):
        s = subs(t)
        if s[0][0] != 16 or s[1][0] or s[2][0] or len(t) == 33: continue
        blk = ref[r0:r0 + 16, ti * TW:(ti + 1) * TW]
        if blk.shape[1] < TW: continue
        k += 1
        if k <= skip: continue
        mb = (blk.reshape(16, 16, 16).mean(axis=(0, 2)) - 128) / step
        print('b%d t%d' % (bi, ti), ''.join('{:08b}'.format(x) for x in s[0][1]))
        print('    ', ' '.join('%.2f' % m for m in mb))
        if k >= skip + n: sys.exit()
