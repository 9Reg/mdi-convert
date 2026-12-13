"""Render track 2: the plane-edge rule, judged at the image's four edges. f1e = rctl.f1 with the outer two samples of the plane's first and last block
made by a 2-point step: low edge U = c0 + o1, T = c2 + o3, samples (0, 1) = 5/4 U + sl T, 5/4 U - sl T; high edge U = c0 - o1, T = c2 - o3,
samples (n-2, n-1) = 5/4 U + sh T, 5/4 U - sh T; same at both levels and on both axes. Claimed sl = +1, sh = +1 (a mirrored block is sl = -1, sh = +1).
Prints wrong pixels of the whole page (edges included) and, for the 10 rows or columns the edge rule reaches (level 1's 2, level 2's 8), pixels, pixels in
macroblocks with LP or HP, and wrong pixels under the claim and four controls (mirror sl -1; high sh -1; no54 no 5/4 at the edge; norot no rotation there).
usage: redge2.py <base>:<pg> ...   (Docker; env GREY=0 also counts pixels of tiles with chroma whose key is R = G = B)"""
import sys; sys.path[:0] = ['/p', '/s']
import os
import numpy as np, rbase
def f1e(P, ax, sl=1, sh=1, z=.5, a5=1.25, h=.5, e5=None, ez=None):
    P = np.moveaxis(P, ax, 0); c0, c1, c2, c3 = (P[k::4] for k in range(4)); o1, o3 = c1 + z * c3, c3 - z * c1
    L, R = (c0 - o1)[:-1], (c0 + o1)[1:]; l, r = (c2 - o3)[:-1], (c2 + o3)[1:]
    X0, X1, X2, X3 = (R + L) * a5, R - L, r + l, r - l; a, b = X0 + X2, X0 - X2; c, d = X1 + h * X3, h * X1 - X3
    out = np.zeros(P.shape)
    for k, y in zip((2, 3, 4, 5), (a - c, b - d, b + d, a + c)): out[k::4][:len(y)] = y / 2
    e5 = a5 if e5 is None else e5
    if ez is not None: o1, o3 = c1 + ez * c3, c3 - ez * c1
    U, T = (c0 + o1)[0] * e5, (c2 + o3)[0] * sl; out[0], out[1] = U + T, U - T
    U, T = (c0 - o1)[-1] * e5, (c2 - o3)[-1] * sh; out[-2], out[-1] = U + T, U - T
    return np.moveaxis(out, 0, ax)
def render(d, v=({}, {}), w=({}, {}), c=64):
    """v = kwargs of level 1 for axis 0 (rows), axis 1 (columns); w the same for level 2"""
    A, hdr = d['A'], int(d['hdr']); q = np.floor(hdr * .16 + .5); nb, mw, _ = A.shape; D = np.empty((4 * nb, 4 * mw))
    for i in range(16): D[i // 4::4, i % 4::4] = A[:, :, i] * q
    for ax in (1, 0): D = f1e(D, ax, **w[ax])
    P = d['HPP'] * float(hdr); P[::4, ::4] = D
    for ax in (1, 0): P = f1e(P, ax, **v[ax])
    return (128 * 32768 + P + c) / 32768
def edges(d):
    H, W, Hp, Wp = d['H'], d['W'], d['Hp'], d['Wp']; yy, xx = np.ogrid[:Hp, :Wp]; one = np.ones((Hp, Wp), bool)
    ok = d['grey'] & ~np.isnan(d['key']); ok &= d['nine'] if os.environ.get('GREY', '1') == '1' else True
    return {k: ok & one & r for k, r in (('low-col', xx < 10), ('high-col', xx >= Wp - 10), ('low-row', yy < 10), ('high-row', yy >= Hp - 10))}
if __name__ == '__main__':
    V = dict(claimed={}, mirror=dict(sl=-1), high=dict(sh=-1), no54=dict(e5=1), norot=dict(ez=0))
    for s in sys.argv[1:]:
        b, p = s.rsplit(':', 1); d = rbase.load(b, int(p)); E = edges(d); act = (d['A'][:, :, 1:] != 0).any(2); hp = (d['HPP'] != 0)
        ab = hp.reshape(d['Hp'] // 16, 16, d['Wp'] // 16, 16).any((1, 3)) | act; pa = np.repeat(np.repeat(ab, 16, 0), 16, 1)
        R = [(k, render(d, (m, m), (m, m))) for k, m in V.items()]; o = []; ok = d['nine'] & d['grey'] & ~np.isnan(d['key']); e = abs(np.clip(np.floor(R[0][1][ok]), 0, 255) - d['key'][ok]); T = 'whole page px %d wrong %d max %d' % (e.size, (e > 0).sum(), e.max(initial=0))
        for k, r in E.items():
            if not r.any(): continue
            o.append('%s px %d (MB with AC %d): ' % (k, r.sum(), (r & pa).sum()) + ' '.join('%s %d max %d;' % (n, (e > 0).sum(), e.max()) for n, x in R for e in [abs(np.clip(np.floor(x[r]), 0, 255) - d['key'][r])]))
        print(d['name'], hex(int(d['hdr'])), 'spare rows %d cols %d' % (d['Hp'] - d['H'], d['Wp'] - d['W']), '|', T, '|', ' | '.join(o), flush=True)
