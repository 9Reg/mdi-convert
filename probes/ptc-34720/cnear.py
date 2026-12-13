"""Chroma track 1: are the pixels crend.py misses the ones where a plane value sits next to its 1/256 rounding decision? For every wrong pixel, the smallest distance
(2^-15 pixel) of the planes' values that enter it (Y; Co a, b; Cg a, b) to a decision, and whether one step (1/256) of those within T units reproduces the key.
Prints shares for T = 1, 2, 3, 4, 8 and, as control, the share of random right pixels where such a step would change the pixel. usage: cnear.py <base>:<pg> ...   (Docker)"""
import sys, itertools
import numpy as np, cbase, crend
for a in sys.argv[1:]:
    b, p = a.rsplit(':', 1); d = cbase.load(b, int(p)); m = cbase.inner(d); R = [cbase.raw(d, c) for c in range(3)]; n = [np.floor((r + 64) / 128).astype(int) for r in R]
    dist = [((r + 64) / 128 - np.floor((r + 64) / 128)) * 128 for r in R]       # 0..128: near 0 could be one lower, near 128 one higher
    k = d['key'].astype(int); w = crend.render(d) != d['key']; ys, xs = np.nonzero(w.any(2) & m); o = np.where(xs & 1, 1, -1); ok = {t: 0 for t in (1, 2, 3, 4, 8)}; dd = []
    for y, x, s in zip(ys, xs, o):
        pl = [(0, x), (1, x // 2), (1, x // 2 + s), (2, x // 2), (2, x // 2 + s)]; ds = []; st = []
        for c, u in pl: q = dist[c][y, u]; ds.append(min(q, 128 - q)); st.append(-1 if q < 64 else 1)
        dd.append(min(ds)); base = [n[c][y, u] for c, u in pl]; best = 99
        for f in itertools.product((0, 1), repeat=5):
            if not any(f): continue
            v = [z + s_ * g for z, s_, g in zip(base, st, f)]; C = (3 * v[1] + v[2] + 2) >> 2; G = (3 * v[3] + v[4] + 2) >> 2
            if (np.clip(np.array([v[0] + C - G, v[0] + G, v[0] - C - G]) // 256 + 128, 0, 255) == k[y, x]).all(): best = min(best, max(q for q, g in zip(ds, f) if g))
        for t in ok: ok[t] += best <= t
    rg = np.random.default_rng(0); Y, X = np.nonzero(m & ~w.any(2)); q_ = rg.choice(len(Y), 200000, False); ys2, xs2 = Y[q_], X[q_]; s2 = np.where(xs2 & 1, 1, -1); pl = [(0, xs2), (1, xs2 // 2), (1, xs2 // 2 + s2), (2, xs2 // 2), (2, xs2 // 2 + s2)]
    D = [dist[c][ys2, u] for c, u in pl]; N = [n[c][ys2, u] for c, u in pl]; D2 = [np.minimum(q, 128 - q) for q in D]; ctl = np.zeros(len(ys2), bool); f0 = lambda v: np.stack([v[0] + (3 * v[1] + v[2] + 2 >> 2) - (3 * v[3] + v[4] + 2 >> 2), v[0] + (3 * v[3] + v[4] + 2 >> 2), v[0] - (3 * v[1] + v[2] + 2 >> 2) - (3 * v[3] + v[4] + 2 >> 2)])
    g0 = np.clip(f0(N) // 256 + 128, 0, 255)
    for i in range(5):
        v = list(N); v[i] = N[i] + np.where(D2[i] <= 1, np.where(D[i] < 64, -1, 1), 0); ctl |= (np.clip(f0(v) // 256 + 128, 0, 255) != g0).any(0)
    print(d['name'], hex(d['hdr']), 'wrong', len(ys), 'explained by a step of values within T units of their decision:', {t: '%.1f%%' % (100 * v / max(1, len(ys))) for t, v in ok.items()}, 'median min distance %.2f' % np.median(dd), '| control: random right px where a step within 1 unit would change a channel %.3f%%' % (100 * ctl.mean()), flush=True)
