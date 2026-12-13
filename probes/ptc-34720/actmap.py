"""Band/tile placement: corr(log Y-substream length, TIFF block std) for row offsets. usage: actmap.py <base> <page>"""
import sys, struct
import numpy as np
from tiles import strip34720, bands, tiles
base, pg = sys.argv[1], int(sys.argv[2])
d = strip34720('/m/%s.mdi' % base, pg); B = bands(d)
H, W = struct.unpack_from('<II', d, 60); TW = struct.unpack_from('<H', d, 84)[0]
ref = np.load('/s/out/%s-p%d.npy' % (base, pg)).astype(float).mean(axis=2)
v, c = np.unique(ref.astype(int), return_counts=True)
print('top grey levels', sorted(zip(c, v))[-5:])
L = [(bi, ti, struct.unpack_from('<H', t, 2)[0]) for bi, b in enumerate(B) for ti, t in enumerate(tiles(b))]
for mode in ('bottomup', 'topdown'):
    for off in range(-16, 17, 2):
        x = []; y = []
        for bi, ti, n in L:
            r0 = (H - 16 * (bi + 1) + off) if mode == 'bottomup' else (16 * bi + off)
            if r0 < 0 or r0 + 16 > H: continue
            blk = ref[r0:r0 + 16, ti * TW:(ti + 1) * TW]
            if blk.shape[1] < 64: continue
            x.append(np.log(n)); y.append(blk.std())
        print(mode, off, '%.4f' % np.corrcoef(x, y)[0, 1], len(x))
