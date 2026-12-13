"""Chroma track 1: which 4x4 position each slot of the chroma HP's second and third groups has. With those slots set to zero, the residual of the key's chroma
(pair means across, interior, R, G, B 1..254) is projected on the render of each slot's values put at each of the 15 positions; the three best shares of the
residual's energy are printed. usage: cpos.py <1|2> <base>:<pg> ...   (Docker; component 1 = Co, 2 = Cg)"""
import sys
import numpy as np, cbase, rctl
from cplanes import CGS
C = int(sys.argv[1])
for a in sys.argv[2:]:
    b, p = a.rsplit(':', 1); d = cbase.load(b, int(p)); k = d['key'].astype(np.float32); m = cbase.inner(d) & (k > 0).all(2) & (k < 255).all(2); P = d['P%d' % C]; Q0 = P.copy(); V = {}
    for g in (1, 2):
        for j, i in enumerate(CGS[g]): V[g, j] = P[i // 4::4, i % 4::4].copy(); Q0[i // 4::4, i % 4::4] = 0
    d['P%d' % C] = Q0; s = cbase.plane(d, C); t = (k[..., 0] - k[..., 2]) / 2 if C == 1 else (2 * k[..., 1] - k[..., 0] - k[..., 2]) / 4
    w = s.shape[1]; t2 = t[:, :2 * w].reshape(-1, w, 2).mean(2); m2 = m[:, :2 * w].reshape(-1, w, 2).all(2); r = np.where(m2, t2 - s, 0)
    for g, j in V:
        o = []
        for i in range(1, 16):
            Q = np.zeros_like(P); Q[i // 4::4, i % 4::4] = V[g, j]; x = Q * float(d['hdr'])
            for ax in (1, 0): x = rctl.f1(x, ax, .5, 1.25, .5)
            x = x[:r.shape[0]] / 32768 * m2; e = (x * x).sum()
            if e: o.append(((x * r).sum() ** 2 / e / (r * r).sum() * 100, (x * r).sum() / e, (i % 4, i // 4)))
        o.sort(reverse=True); print(d['name'], 'comp', C, 'group', g, 'slot', j, [('%.2f%%' % u, 'gain %.3f' % v, 'xy', c) for u, v, c in o[:2]], flush=True)
