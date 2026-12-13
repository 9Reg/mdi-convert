"""Chroma track 1: the colour page in closed form, scored on every pixel away from the plane's edges. Per component the luma transform (rctl.py: real
arithmetic, DC/LP step round(0.16 header), HP step header), 1/256 pixel nearest (floor((y + 64) / 128)); chroma 2:1 horizontally, up = (3 a + b + 2) >> 2
(a the sample under the pixel, b the neighbour on the pixel's side); R = Y + Co - Cg, G = Y + Cg, B = Y - Co - Cg; floor(x / 256) + 128, clip.
env CTL=1: controls, one constant moved at a time (wrong px). EDGE=1: the whole image, edges included, with redge2.py's edge rule
(branch mdi-23/34720-render; must be on the path), and per image edge the chroma-edge variants: sample beyond the image's end = repeat, zero, mirror s[1], or plane (the chroma plane's own next column); the render's rule is repeat, chroma cut to ceil(W / 2) columns. usage: crend.py <base>:<pg>,... ...   (Docker)"""
import os, sys
import numpy as np, cbase, rctl
EDGE = int(os.environ.get('EDGE', 0))
if EDGE: import redge2
def comp(d, c, half=64, **kw):
    e = dict(A=d['A%d' % c], HPP=d['P%d' % c], hdr=d['hdr'])
    if EDGE: return np.floor(((redge2.render(e, c=0) - 128) * 32768 + half) / 128).astype(np.int32)
    return np.floor(((rctl.render(e, c=0, **kw) - 128) * 32768 + half) / 128).astype(np.int32)
def up(s, w3=3, r=2, sh=2):
    return cbase.upsample(s, lambda a, b: (w3 * a + ((1 << sh) - w3) * b + r) >> sh)
def fit(o, Y):
    """Upsampled plane to Y's width (columns beyond the cropped chroma are outside the image: repeated)."""
    return o[:, np.minimum(np.arange(Y.shape[1]), o.shape[1] - 1)]
def out(Y, o, g, f=0):
    o, g = fit(o, Y), fit(g, Y)
    return np.clip((np.stack([Y + o - g, Y + g, Y - o - g], 2) + f >> 8) + 128, 0, 255)
def render(d, kw=None, **u):
    Y, C, G = [comp(d, c, **(kw or {})) for c in range(3)]; n = (d['W'] + 1) // 2
    return out(Y, up(C[:, :n], **u), up(G[:, :n], **u))
def controls(d, m):
    Y, C, G = [comp(d, c) for c in range(3)]; n = Y.shape[1] // 2; C, G = C[:, :n], G[:, :n]
    w = lambda p: int((p != d['key'])[m].any(1).sum()); V = {'as claimed': out(Y, up(C), up(G))}
    for r in (0, 1, 3): V['up + %d' % r] = out(Y, up(C, r=r), up(G, r=r))
    for x in (95, 97): V['weight %d/128' % x] = out(Y, up(C, w3=x, r=64, sh=7), up(G, w3=x, r=64, sh=7))
    V['no interpolation'] = out(Y, up(C, w3=4), up(G, w3=4)); V['b on the other side'] = out(Y, up(C)[:, np.arange(2 * n) ^ 1], up(G)[:, np.arange(2 * n) ^ 1])
    for k, kw in (('HP step', dict(dh=1)), ('HP step', dict(dh=-1)), ('q', dict(dq=1)), ('q', dict(dq=-1)), ('rotation z', dict(z=.495)), ('5/4', dict(a5=1.249)), ('DCT h', dict(h=.505)), ('half', dict(half=0)), ('half', dict(half=32)), ('half', dict(half=96))):
        a, b = comp(d, 1, **kw)[:, :n], comp(d, 2, **kw)[:, :n]; V['chroma %s %s' % (k, list(kw.values())[0])] = out(Y, up(a), up(b))
    V['Cg: G + 1 (1/256)'] = out(Y, up(C), up(G) + 1); V['Co + 1 (1/256)'] = out(Y, up(C) + 1, up(G)); V['final + 1'] = out(Y, up(C), up(G), 1); V['final - 1'] = out(Y, up(C), up(G), -1)
    V['Co, Cg swapped'] = out(Y, up(G), up(C)); cu, gu = up(C), up(G); cl = lambda x: np.clip((x >> 8) + 128, 0, 255)
    g8 = np.stack([(Y >> 8) + 128 + (cu >> 8) - (gu >> 8), (Y >> 8) + 128 + (gu >> 8), (Y >> 8) + 128 - (cu >> 8) - (gu >> 8)], 2); V['floor each plane to pixels first'] = np.clip(g8, 0, 255)
    yc = np.clip(Y, -32768, 32767); V['Y clipped to 0..255 first'] = out(yc, cu, gu)
    for k, p in V.items(): print('   %-24s %d' % (k, w(p)), flush=True)
def where(e, d, m):
    bad = m & (e > 1); ys, xs = np.nonzero(bad); t = d['TW']
    L = {}
    for y, x in zip(ys // 16, xs // t): L[y, x] = L.get((y, x), 0) + 1
    print('   > 1 in', len(L), 'tiles; (band, tile): px', sorted(L.items(), key=lambda z: -z[1])[:8], 'key 0/255 share %.2f' % ((d['key'][bad] % 255 == 0).any(1).mean()), flush=True)
if __name__ == '__main__':
    for a in sys.argv[1:]:
        b, q = a.rsplit(':', 1)
        for pg in map(int, q.split(',')):
            d = cbase.load(b, pg); m = d['valid'] if EDGE else cbase.inner(d); p = render(d); cbase.score(p, d, m, hex(d['hdr'])); e = np.abs(p - d['key'].astype(int)).max(2)
            cc = (d['key'].max(2) != d['key'].min(2)) & m; print('   coloured px %d wrong %d, grey px %d wrong %d, distance of wrong: 1 %d, > 1 %d' % (cc.sum(), (e[cc] > 0).sum(), (m & ~cc).sum(), (e[m & ~cc] > 0).sum(), (e[m] == 1).sum(), (e[m] > 1).sum()))
            if (e[m] > 1).any(): where(e, d, m)
            if EDGE:
                Y, C, G = [comp(d, c) for c in range(3)]; W, o = d['W'], []; n = (W + 1) // 2; L = np.s_[:, W - 1:W]
                for nm, r in (('first col', np.s_[:, :1]), ('last col', np.s_[:, W - 1:W])):
                    v = m[r]
                    for tag in ('repeat', 'zero', 'mirror', 'plane'):
                        q = []
                        for s in (C, G):
                            u = up(s); j = n - 1 if nm == 'last col' else 0; k = W - 1 if j else 0; z = {'repeat': s[:, j], 'zero': 0 * s[:, j], 'mirror': s[:, j - 1 if j else 1], 'plane': s[:, min(j + 1, s.shape[1] - 1)]}[tag]; z = s[:, j - 1] if j and W % 2 else z; u[:, k] = (3 * s[:, j] + z + 2) >> 2; q.append(u)
                        x = out(Y, *q)[r]; o.append('%s %s %d' % (nm, tag, (x != d['key'][r]).any(-1)[v].sum()))
                print('   edge columns wrong (of %d, %d; plane ends %d px right of the image):' % (m[:, 0].sum(), m[:, W - 1].sum(), Y.shape[1] - W), '; '.join(o))
                for nm, r in (('low rows', np.s_[:16]), ('high rows', np.s_[d['H'] - 16:d['H']]), ('low cols', np.s_[:, :16]), ('high cols', np.s_[:, W - 16:W])): print('     %s wrong %d of %d;' % (nm, (p[r] != d['key'][r]).any(-1)[m[r]].sum(), m[r].sum()), end='')
                print(flush=True)
            if os.environ.get('CTL'): controls(d, m)
