"""Render track 1: the 34720 luma transform in closed form (NOTES "Render track 1"), no fitted table. render(A, HPP, step) -> real
values (128 included, not rounded): two levels of one separable lapped 4x4 transform. 1-D, per level and axis:
  core:  block of 4 samples = B^T [c0 c1 c2 c3], B rows (5 x): (5 5 5 5) (7 3 -3 -7) (-4 4 4 -4) (-1.5 6.5 -6.5 1.5)
  lap:   at every block border the 4 samples (p q | r s): sums p + s, q + r kept; differences (p - s, q - r) -> M (p - s, q - r),
         M = [[.65, .15], [-.30, .70]].
Level 2: macroblock's 16 DC/LP values -> 4x4 samples of the quarter plane. Level 1: those at (0, 0), 4 x the HP values elsewhere.
pixel = floor(128 + step x value), step = header / 65536 / 1.28, clipped to 0..255.
Env: EDGE none | (edge handling of the plane border: 'none' = no lapping there). Controls: env B1 B2 B3A B3B M (see ctl).
usage: rlap.py <base>:<pg> ...   (Docker; scores every page)"""
import sys, os
import numpy as np, rbase
B = np.array([[1, 1, 1, 1], [1.4, .6, -.6, -1.4], [-.8, .8, .8, -.8], [-.3, 1.3, -1.3, .3]])
M = np.array([[.65, .15], [-.30, .70]]); HPS = 4.0
def core(P, ax, B):
    P = np.moveaxis(P, ax, 0); out = np.empty_like(P)
    for n in range(4): out[n::4] = sum(B[i, n] * P[i::4] for i in range(4))
    return np.moveaxis(out, 0, ax)
def lap(P, ax, M):
    P = np.moveaxis(P, ax, 0).copy(); n = len(P)
    p, q, r, s = (P[k:n - 4 + k - 2 + 2:4].copy() for k in (2, 3, 4, 5))
    a, b = p + s, q + r; c, d = p - s, q - r; c, d = M[0, 0] * c + M[0, 1] * d, M[1, 0] * c + M[1, 1] * d
    P[2:n - 2:4], P[5:n:4] = (a + c) / 2, (a - c) / 2; P[3:n - 2:4], P[4:n - 1:4] = (b + d) / 2, (b - d) / 2
    return np.moveaxis(P, 0, ax)
def level(P, B, M):
    for ax in (0, 1): P = lap(core(P, ax, B), ax, M)
    return P
def render(A, HPP, step, B=B, M=M, hps=HPS, off=128.0):
    nb, mw, _ = A.shape; D = np.empty((4 * nb, 4 * mw))
    for i in range(16): D[i // 4::4, i % 4::4] = A[:, :, i]
    D = level(D, B, M); P = HPP.astype(np.float64) * hps; P[::4, ::4] = D
    return off + step * level(P, B, M)
if __name__ == '__main__':
    for a in sys.argv[1:]:
        base, pg = a.rsplit(':', 1); d = rbase.load(base, int(pg)); x = render(d['A'], d['HPP'], d['step'])
        rbase.judge(x, d, d['mask'] & d['hp'], 'HP tiles'); rbase.judge(x, d, d['mask'], 'all grey')
