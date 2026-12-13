"""Do the first n symbols of every Y stream (count > n) decode, with coder.P, to the tile's DCs? Compares the
running sum of the first n decoded values with dcsolve.py's solved DC grid (/s/out/<base>-p<pg>-dc.npz; on
textured macroblocks that is only the local mean through the DC-only model, so exact agreement is not
expected there). Prints the distribution of |decoded - solved| and of the symbol values 16.. that follow.
usage: ydcpre.py <base> <page> [n MBs per tile, default TW/16]   (Docker: numpy)"""
import sys
import numpy as np
from collections import Counter
import dcrender as D, coder
base, pg = sys.argv[1], int(sys.argv[2])
H, W, TW, T = D.load(base, pg); n = int(sys.argv[3]) if len(sys.argv) > 3 else TW // 16
z = np.load('/s/out/%s-p%d-dc.npz' % (base, pg)); dc = z['dc']
err = Counter(); nxt = Counter(); bad = 0; tot = 0; tilex = Counter()
for b, row in enumerate(T):
    if H - 16 * (b + 1) < 0 or b == 0: continue
    for t, s in enumerate(row):
        if s is None or (t + 1) * TW > W: continue
        c, data = s[0]
        if c <= 16: continue
        tot += 1
        try: v, _ = coder.decode(data, min(c, 64))
        except ValueError: bad += 1; continue
        d = np.cumsum(v[:n]); sv = dc[b, t * n:(t + 1) * n]
        e = np.abs(d - sv); err.update(np.minimum(e, 9).astype(int).tolist())
        tilex[int(min(e.max(), 9))] += 1
        nxt.update(min(max(x, -5), 5) for x in v[n:64])
print('Y streams count > 16:', tot, 'decode errors', bad)
print('per MB |decoded DC - solved DC| (9 = 9+):', sorted(err.items()))
print('per tile max error:', sorted(tilex.items()))
print('symbols 16..63 values (clipped +-5):', sorted(nxt.items()))
