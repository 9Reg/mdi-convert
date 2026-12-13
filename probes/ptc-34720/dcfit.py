"""DC-only tiles (Y count 16, chroma counts 0): decode the 16 Y values with rlgr.P and compare with the
answer key's 16 macroblock means (grey). usage: dcfit.py <base> <page> <n> [key=val ...] (rlgr.P overrides)"""
import sys, struct
import numpy as np
from tiles import strip34720, bands, tiles
from simple import subs
import rlgr
base, pg, n = sys.argv[1], int(sys.argv[2]), int(sys.argv[3])
for kv in sys.argv[4:]:
    k, v = kv.split('='); rlgr.P[k] = int(v)
d = strip34720('/m/%s.mdi' % base, pg); B = bands(d)
H, W = struct.unpack_from('<II', d, 60); TW = struct.unpack_from('<H', d, 84)[0]
ref = np.load('/s/out/%s-p%d.npy' % (base, pg)).astype(float).mean(axis=2)
k = 0; X = []; Y = []
for bi, b in enumerate(B):
    r0 = H - 16 * (bi + 1)
    if r0 < 0: continue
    for ti, t in enumerate(tiles(b)):
        s = subs(t)
        if s[0][0] != 16 or s[1][0] or s[2][0]: continue
        blk = ref[r0:r0 + 16, ti * TW:(ti + 1) * TW]
        if blk.shape[1] < TW: continue
        mb = blk.reshape(16, TW // 16, 16).mean(axis=(0, 2))
        try: v, used = rlgr.rlgr1(s[0][1], 16, maxun=200)
        except ValueError as e: v = None
        if k < n:
            print('b%d t%d bits %d/%d' % (bi, ti, rlgr.rlgr1.lastnz if v else -1, 8 * len(s[0][1])), 'v', v)
            print('    mb', ' '.join('%.1f' % m for m in mb))
        k += 1
        if v: X.append(v); Y.append(mb)
X = np.array(X, float); Y = np.array(Y)
print('tiles', k, 'decoded', len(X))
for name, F in (('raw', X), ('cumsum', np.cumsum(X, axis=1))):
    a, c = np.polyfit(F.ravel(), Y.ravel(), 1); r = Y.ravel() - (a * F.ravel() + c)
    print(name, 'fit mb = %.4f*v + %.2f' % (a, c), 'corr %.4f' % np.corrcoef(F.ravel(), Y.ravel())[0, 1], 'rms %.2f' % r.std())
