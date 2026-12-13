"""Render track 1: controls. The closed form as a lapped biorthogonal transform with its constants as parameters, scored on grey pixels
away from the plane edges with one constant moved at a time. 1-D pass on (c0 c1 c2 c3) of each block:
  Z: o1 = c1 + z c3, o3 = c3 - z c1 (z 1/2); block border (left block L, right block R): X0 = (L0 - L.o1) + (R0 + R.o1), X1 = (R0 + R.o1) - (L0 - L.o1),
  X2, X3 the same from (c2, o3); X0 x a (a 5/4); near-DCT: a, b = X0 +- X2; c = X1 + h X3, d = h X1 - X3 (h 1/2); p q r s = a-c, b-d, b+d, a+c; / 2.
Two levels; DC/LP step q = round(0.16 header), HP step = header; pixel = floor(floor((y + c) / 128) / 256) with y in 2^-15 pixel, c = 64.
usage: rctl.py <base>:<pg> ...   (Docker)"""
import sys
import numpy as np, rbase
def f1(P, ax, z, a5, h):
    P = np.moveaxis(P, ax, 0); c0, c1, c2, c3 = (P[k::4] for k in range(4)); o1, o3 = c1 + z * c3, c3 - z * c1
    L, R = (c0 - o1)[:-1], (c0 + o1)[1:]; l, r = (c2 - o3)[:-1], (c2 + o3)[1:]
    X0, X1, X2, X3 = (R + L) * a5, R - L, r + l, r - l; a, b = X0 + X2, X0 - X2; c, d = X1 + h * X3, h * X1 - X3
    out = np.zeros_like(P)
    for k, y in zip((2, 3, 4, 5), (a - c, b - d, b + d, a + c)): out[k::4][:len(y)] = y / 2
    return np.moveaxis(out, 0, ax)
def render(d, z=.5, a5=1.25, h=.5, dq=0, dh=0, lq=0, c=64):
    A, hdr = d['A'], int(d['hdr']); q = np.floor(hdr * .16 + .5) + dq; nb, mw, _ = A.shape; D = np.empty((4 * nb, 4 * mw))
    for i in range(16): D[i // 4::4, i % 4::4] = A[:, :, i] * (q + (lq if i else 0))
    for ax in (1, 0): D = f1(D, ax, z, a5, h)
    P = d['HPP'] * float(hdr + dh); P[::4, ::4] = D
    for ax in (1, 0): P = f1(P, ax, z, a5, h)
    return (128 * 32768 + P + c) / 32768
if __name__ == '__main__':
    V = [dict()] + [{k: v} for k, vs in dict(z=(.495, .505), a5=(1.249, 1.251), h=(.495, .505), dq=(-1, 1), lq=(-1, 1), dh=(-1, 1, -8, 8), c=(0, 32, 96, 128)).items() for v in vs]
    for s in sys.argv[1:]:
        b, p = s.rsplit(':', 1); d = rbase.load(b, int(p)); m = d['mask']; o = []
        for v in V:
            e = np.clip(np.floor(render(d, **v)), 0, 255)[m] - d['key'][m]; o.append('%s %d' % (' '.join('%s=%g' % x for x in v.items()) or 'as claimed', (e != 0).sum()))
        print(d['name'], hex(int(d['hdr'])), 'px', m.sum(), 'wrong:', '; '.join(o), flush=True)
