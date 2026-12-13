"""Tiles whose Y bits (trailing zeros stripped) equal a given pattern: position, key mean over the tile's
rows 4..11, solved DCs (dcsolve.py). usage: samebits.py <base> <page> <bits>"""
import sys
import numpy as np
import dcrender as D
base, pg, pat = sys.argv[1], int(sys.argv[2]), sys.argv[3]
H, W, TW, T = D.load(base, pg); n = TW // 16
ref = np.load('/s/out/%s-p%d.npy' % (base, pg))[:, :, 1].astype(np.float64)
z = np.load('/s/out/%s-p%d-dc.npz' % (base, pg))
for b, row in enumerate(T):
    r0 = H - 16 * (b + 1)
    if r0 < 0: continue
    for t, s in enumerate(row):
        if s is None or s[1][0] or s[2][0]: continue
        bits = ''.join('{:08b}'.format(x) for x in s[0][1]).rstrip('0')
        if bits != pat: continue
        k = ref[r0 + 4:r0 + 12, t * TW:(t + 1) * TW]
        print('b%d t%d count %d key mean %.2f min %d max %d solved %s' % (b, t, s[0][0], k.mean(), k.min(), k.max(), z['dc'][b, t * n:(t + 1) * n].astype(int).tolist()))
