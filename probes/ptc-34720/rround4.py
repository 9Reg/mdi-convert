"""Render track 2: whole-page wrong pixels with level 2's 4 x 4 samples rounded to integers (floor(S + 1/2)) before level 1, everything else in real
arithmetic (redge2.py), and a small addition to the final + 64; the reference is no rounding. usage: rround4.py <base>:<pg> ...   (Docker)"""
import sys; sys.path[:0] = ['/p', '/s']
import numpy as np, rbase, redge2
def render(d, near):
    A, hdr = d['A'], int(d['hdr']); q = np.floor(hdr * .16 + .5); nb, mw, _ = A.shape; D = np.empty((4 * nb, 4 * mw))
    for i in range(16): D[i // 4::4, i % 4::4] = A[:, :, i] * q
    for ax in (1, 0): D = redge2.f1e(D, ax)
    P = d['HPP'] * float(hdr); P[::4, ::4] = np.floor(D + .5) if near else D
    for ax in (1, 0): P = redge2.f1e(P, ax)
    return 128 * 32768 + P
if __name__ == '__main__':
    for s in sys.argv[1:]:
        b, p = s.rsplit(':', 1); d = rbase.load(b, int(p)); ok = d['nine'] & d['grey'] & ~np.isnan(d['key']); k = d['key'][ok]; o = []
        for near, cs in ((0, (64,)), (1, (64, 64.125, 64.25, 64.5))):
            y = render(d, near)[ok]
            o += ['%s+%g %d' % ('S nearest ' if near else 'real ', c, (np.clip(np.floor((y + c) / 32768), 0, 255) != k).sum()) for c in cs]
        print(d['name'], hex(int(d['hdr'])), 'px', k.size, '; '.join(o), flush=True)
