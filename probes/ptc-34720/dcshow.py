"""DC-only tiles: expected [DC]+diffs (as dcgrid2) beside rlgr2.decode with Q overrides.
usage: dcshow.py <base> <page> <step> <n> [key=val ...]"""
import sys, struct
import numpy as np
from tiles import strip34720, bands, tiles
from simple import subs
import rlgr2
base, pg, step, n = sys.argv[1], int(sys.argv[2]), float(sys.argv[3]), int(sys.argv[4])
q = dict(rlgr2.Q)
for kv in sys.argv[5:]:
    k, v = kv.split('='); q[k] = v if k == 'MAP' else int(v)
d = strip34720('/m/%s.mdi' % base, pg); B = bands(d)
H, W = struct.unpack_from('<II', d, 60); TW = struct.unpack_from('<H', d, 84)[0]
ref = np.load('/s/out/%s-p%d.npy' % (base, pg)).astype(float).mean(axis=2)
k = 0
fmt = lambda v: ' '.join('%d' % v[0:1][0]) if False else ' '.join(('%+d' % x if x else '.') for x in v)
for bi, b in enumerate(B):
    r0 = H - 16 * (bi + 1)
    if r0 < 0: continue
    for ti, t in enumerate(tiles(b)):
        s = subs(t)
        if s[0][0] != 16 or s[1][0] or s[2][0] or (ti + 1) * TW > W: continue
        qq = np.round((ref[r0 + 8, ti * TW + 8:ti * TW + TW:16] - 128) / step).astype(int)
        df = [int(x) for x in np.diff(qq)]
        if not any(df): continue
        try: v = rlgr2.decode(s[0][1], 16, q)[0]
        except ValueError as e: v = [str(e)]
        print('b%d t%d exp %d %s | got %s %s' % (bi, ti, qq[0], fmt(df), v[0], fmt(v[1:]) if len(v) > 1 else ''))
        k += 1
        if k >= n: sys.exit()
