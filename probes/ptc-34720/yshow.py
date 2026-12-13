"""Print, for Y streams with count in [lo, hi], the solved DCs (dcsolve npz, rounded) beside coder.P's decode
of the whole stream (values and positions of nonzeros past 16) and the bit counts. Numbers only.
usage: yshow.py <base> <page> <lo> <hi> [n tiles]   (Docker: numpy)"""
import sys
import numpy as np
import dcrender as D, coder
base, pg, lo, hi = sys.argv[1], int(sys.argv[2]), int(sys.argv[3]), int(sys.argv[4]); NT = int(sys.argv[5]) if len(sys.argv) > 5 else 10
H, W, TW, T = D.load(base, pg); n = TW // 16
z = np.load('/s/out/%s-p%d-dc.npz' % (base, pg)); dc = z['dc']
shown = 0
for b, row in enumerate(T):
    if H - 16 * (b + 1) < 0 or b == 0: continue
    for t, s in enumerate(row):
        if s is None or (t + 1) * TW > W: continue
        c, data = s[0]
        if not lo <= c <= hi: continue
        v, last = coder.decode(data, c)
        print('b %d t %d count %d bits %d last %d chroma %d %d' % (b, t, c, len(data) * 8, last, s[1][0], s[2][0]))
        print('   solved', np.round(dc[b, t * n:(t + 1) * n]).astype(int).tolist())
        print('   dec16 ', np.cumsum(v[:16]).tolist())
        print('   rest  ', [(i, x) for i, x in enumerate(v) if i >= 16 and x][:40])
        shown += 1
        if shown >= NT: sys.exit()
