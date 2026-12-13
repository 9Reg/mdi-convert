"""Step 13: per-position gains of xr's basis (L2 norm of the pixel kernel of a unit input per position, ov 0/1/2, HP and LP path;
dot product of the ov-0 4x4 kernel with the orthonormal DCT-II basis). usage: kgain.py   (Docker)"""
import numpy as np, xr
xr.FLOAT = True
def dct(k):
    n = np.arange(4); c = np.cos(np.pi * (2 * n + 1) * k / 8); return c / np.linalg.norm(c)
out = {}
for ov in (0, 1, 2):
    nh = []; nl = []; dg = []
    for i in range(16):
        hp = np.zeros((48, 48)); hp[24 + i // 4, 24 + i % 4] = 1.0
        if i == 0: hp[24, 24] = 0
        a = np.zeros((3, 3, 16))
        if i == 0: a[1, 1, 0] = 1.0; K = xr.recon(a, ov=ov)
        else: K = xr.recon(a, hp, ov=ov)
        nh.append(np.linalg.norm(K))
        B = np.outer(dct(i // 4), dct(i % 4)); K4 = K[24:28, 24:28] if i else None
        a = np.zeros((7, 7, 16)); a[3, 3, i] = 1.0; P = xr.recon(a, ov=ov); nl.append(np.linalg.norm(P))
        if i and ov == 0: dg.append(float((K4 * B).sum()))
    print('ov', ov, 'HP-path kernel norms', ' '.join('%.4f' % x for x in nh))
    print('ov', ov, 'LP-path kernel norms', ' '.join('%.4f' % x for x in nl))
    r = np.array(nh); print('   HP norm / norm(i1)', ' | '.join(' '.join('%.3f' % (r[4*y+x]/r[1]) for x in range(4)) for y in range(4)))
    r = np.array(nl); print('   LP norm / norm(i1)', ' | '.join(' '.join('%.3f' % (r[4*y+x]/r[1]) for x in range(4)) for y in range(4)))
    if dg: print('   ov0 4x4 kernel . DCT basis', ' '.join('%.3f' % x for x in dg))
