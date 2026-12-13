"""Render DC-only tiles (Y count 16, chroma counts 0) through the T.832 inverse transform (xr.py) and
score whole tiles against the answer key. Each tile's 16 Y values: v0 = DC of macroblock 0, then DPCM
(rlgr2 constants Q below). Scored: tiles whose 3x3 tile neighbourhood is all DC-only (and not on the
page edge). usage: dcrender.py <base> <page> <Q or lo:hi:step> [flip] [rnd] [scale] [ov list]
  flip: 'full' (plane row r = image row H-1-r) or 'band' (bands bottom-up, rows inside top-down)
  out = clip(((P + rnd) >> scale) + 128)"""
import sys, struct
import numpy as np
from tiles import strip34720, bands, tiles
from simple import subs
import rlgr2, xr
Q = dict(LS=3, kp0=8, krp0=8, UP=5, DN=5, UQ=2, DQ=1, KRDN=1, KRT=1, MAP='alt', KPMAX=80, SEP=1, krpg0=0, KRS=1)
def dcs(data, q=Q):
    try: r = rlgr2.decode(data, 16, q)
    except ValueError: return None
    v = np.cumsum(r[0]); return v
def load(base, pg):
    d = strip34720('/m/%s.mdi' % base, pg); B = bands(d)
    H, W = struct.unpack_from('<II', d, 60); TW = struct.unpack_from('<H', d, 84)[0]
    T = [[subs(t) if not isinstance(t, tuple) else None for t in tiles(b)] for b in B]
    return H, W, TW, T
def render(H, W, TW, T, dcfun, Qs, ov, flip, rnd, scale):
    nb = len(T); nt = max(len(r) for r in T); mbw = nt * TW // 16
    dclp = np.zeros((nb, mbw, 16), np.int64); ok = np.zeros((nb, nt), bool)
    for b, row in enumerate(T):
        for t, s in enumerate(row):
            if s is None or s[0][0] != 16 or s[1][0] or s[2][0]: continue
            v = dcfun(s[0][1])
            if v is None: continue
            n = TW // 16; dclp[b, t * n:(t + 1) * n, 0] = np.round(v[:n] * Qs).astype(np.int64); ok[b, t] = True
    P = xr.recon(dclp, ov=ov)
    out = np.clip(((P + rnd) >> scale) + 128, 0, 255)
    img = np.zeros((16 * nb, out.shape[1]), np.int64)
    if flip == 'full': img = out[::-1]
    else:
        for b in range(nb): img[16 * (nb - 1 - b):16 * (nb - b)] = out[16 * b:16 * (b + 1)]
    img = img[img.shape[0] - H:, :W]   # padding band(s) above the top
    return img, ok
def score(img, ref, ok, H, W, TW, verbose=0):
    nb, nt = ok.shape; res = []
    for b in range(1, nb - 1):
        r0 = H - 16 * (b + 1)
        if r0 < 0: continue
        for t in range(1, nt - 1):
            if (t + 2) * TW > W or not ok[b - 1:b + 2, t - 1:t + 2].all(): continue
            e = np.abs(img[r0:r0 + 16, t * TW:(t + 1) * TW] - ref[r0:r0 + 16, t * TW:(t + 1) * TW])
            res.append((b, t, int(e.max()), float(e.mean())))
    return res
if __name__ == '__main__':
    base, pg = sys.argv[1], int(sys.argv[2])
    a, b_, st = (float(x) for x in sys.argv[3].split(':')) if ':' in sys.argv[3] else (float(sys.argv[3]),) * 2 + (1,)
    ovs = [int(x) for x in sys.argv[7].split(',')] if len(sys.argv) > 7 else [0, 1, 2]
    flip = sys.argv[4] if len(sys.argv) > 4 else 'full'
    rnd = int(sys.argv[5]) if len(sys.argv) > 5 else 0; scale = int(sys.argv[6]) if len(sys.argv) > 6 else 3
    H, W, TW, T = load(base, pg)
    ref = np.load('/s/out/%s-p%d.npy' % (base, pg))[:, :, 1].astype(np.int64)
    for ov in ovs:
     Qs = a
     while Qs <= b_:
        img, ok = render(H, W, TW, T, dcs, Qs, ov, flip, rnd, scale)
        res = score(img, ref, ok, H, W, TW)
        mx = np.array([r[2] for r in res]); me = np.array([r[3] for r in res])
        print('Q', Qs, 'ov', ov, 'tiles', len(res), 'exact', int((mx == 0).sum()), 'max<=1', int((mx <= 1).sum()),
              'mean abs err %.3f' % me.mean(), 'median max %d' % np.median(mx))
        Qs += st
