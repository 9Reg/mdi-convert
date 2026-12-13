"""Chroma track 1: the upsampling filter and the colour transform with no filter model: (R - B) / 2 and (2 G - R - B) / 4 of the key (R, G, B all 1..254) regressed, per
pixel column mod 4, on the rendered chroma samples at offsets -4..4 across and -2..2 rows. usage: cup.py <base>:<pg> ...   (Docker)"""
import sys
import numpy as np, cbase
for a in sys.argv[1:]:
    b, p = a.rsplit(':', 1); d = cbase.load(b, int(p)); k = d['key'].astype(np.float32); m = cbase.inner(d) & (k > 0).all(2) & (k < 255).all(2); m[:48] = m[-64:] = False; m[:, :64] = False
    for c in (1, 2):
        s = cbase.plane(d, c); t = (k[..., 0] - k[..., 2]) / 2 if c == 1 else (2 * k[..., 1] - k[..., 0] - k[..., 2]) / 4
        for ph in range(4):
            ys, xs = np.nonzero(m[:, ph::4]); xs = xs * 4 + ph
            if len(ys) > 400000: q = np.random.default_rng(1).choice(len(ys), 400000, False); ys, xs = ys[q], xs[q]
            X = np.stack([s[ys, xs // 2 + o] for o in range(-4, 5)] + [s[ys + o, xs // 2] for o in (-2, -1, 1, 2)] + [np.ones(len(ys))], 1); w = np.linalg.lstsq(X, t[ys, xs], rcond=None)[0]; r = t[ys, xs] - X @ w
            print(d['name'], 'comp', c, 'px % 4 =', ph, 'across', w[:9].round(3), 'rows', w[9:13].round(3), 'offset %.3f rms %.4f max %.2f' % (w[13], r.std(), abs(r).max()), flush=True)
