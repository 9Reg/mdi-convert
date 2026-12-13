"""DC-only tiles: least squares v = M * (features) + c, features = 16 macroblock grey means of the answer
key. Prints M rows (scaled) and held-out error. usage: dcreg.py <base> <page> [key=val ...]"""
import sys, struct
import numpy as np
from tiles import strip34720, bands, tiles
from simple import subs
import rlgr
base, pg = sys.argv[1], int(sys.argv[2])
for kv in [a for a in sys.argv[3:] if '=' in a]:
    k, v = kv.split('='); rlgr.P[k] = int(v)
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
        X.append(blk.reshape(16, 16, 16).mean(axis=(0, 2))); Y.append(v)
X = np.array(X); Y = np.array(Y, float)
print('tiles', len(X), 'v std per index', ' '.join('%.2f' % s for s in Y.std(axis=0)))
if 'inv' in sys.argv: X, Y = Y, X   # inverse direction: mb means from the 16 values
A = np.hstack([X, np.ones((len(X), 1))])
n = len(A) * 3 // 4
M, *_ = np.linalg.lstsq(A[:n], Y[:n], rcond=None)
err = Y[n:] - A[n:] @ M
print('held-out rms per index', ' '.join('%.2f' % s for s in err.std(axis=0)), 'target std', ' '.join('%.2f' % s for s in Y.std(axis=0)))
np.set_printoptions(precision=2, suppress=True, linewidth=200)
print('M^T (row = output index, cols = mb 0..15, const)')
print(M.T)
