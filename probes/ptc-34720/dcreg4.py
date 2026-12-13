"""DC-only tiles: regress each of the 16 Y values on the 4x4-block grey means (4 rows x 64 cols) of the
answer key; print where each value's weight sits. usage: dcreg4.py <base> <page>"""
import sys, struct
import numpy as np
from tiles import strip34720, bands, tiles
from simple import subs
import rlgr
base, pg = sys.argv[1], int(sys.argv[2])
d = strip34720('/m/%s.mdi' % base, pg); B = bands(d)
H, W = struct.unpack_from('<II', d, 60); TW = struct.unpack_from('<H', d, 84)[0]
ref = np.load('/s/out/%s-p%d.npy' % (base, pg)).astype(float).mean(axis=2)
X = []; Y = []
for bi, b in enumerate(B):
    r0 = H - 16 * (bi + 1)
    if r0 < 0: continue
    for ti, t in enumerate(tiles(b)):
        s = subs(t)
        if s[0][0] != 16 or s[1][0] or s[2][0] or len(t) == 33: continue
        blk = ref[r0:r0 + 16, ti * TW:(ti + 1) * TW]
        if blk.shape[1] < TW: continue
        try: v, used = rlgr.rlgr1(s[0][1], 16, maxun=200)
        except ValueError: continue
        X.append(blk.reshape(4, 4, 64, 4).mean(axis=(1, 3)).ravel()); Y.append(v)
X = np.array(X); Y = np.array(Y, float)
A = np.hstack([X, np.ones((len(X), 1))])
n = len(A) * 3 // 4
M, *_ = np.linalg.lstsq(A[:n], Y[:n], rcond=None)
err = Y[n:] - A[n:] @ M
print('tiles', len(X), 'held-out rms', ' '.join('%.2f' % s for s in err.std(axis=0)))
for i in range(16):
    w = M[:256, i].reshape(4, 64)
    col = np.abs(w).sum(axis=0).reshape(16, 4).sum(axis=1)
    print(i, 'weight per 16-col mb', ' '.join('%4.2f' % c for c in col), '| rows', ' '.join('%.2f' % r for r in np.abs(w).sum(axis=1)))
