"""Chroma track 1: decode a 34720 page's three components with ptcdec.py into coefficient planes (plane orientation: row 0 = image
bottom). Writes /s/out/<base>-p<pg>-c3.npz: A0 A1 A2 (bands, MBs, 16) int32, i = 4 y + x, i 0 the absolute DC; P0 P1 P2
(16 bands, 16 MBs) int16 HP coded values; component c = substream c; chroma on m / 2 macroblocks, MBs left to right, DC/LP scan and
Hilbert blocks as luma, HP positions only those with y <= 1 in groups of 3, 2, 2 (CGS); CN (bands, tiles, 3) the counts; OK; H W TW hdr. usage: cplanes.py <base>:<pg>,... ...   (Docker)"""
import struct, sys
from multiprocessing import Pool
import numpy as np
from tiles import strip34720, bands, tiles
from simple import subs
from ptcdec import stream
from planes import SCAN, GS, GSTART, HIL
CGS = [(1, 4, 5), (2, 6), (3, 7)]       # chroma HP groups: positions i = 4 y + x, 16 m symbols each
def comp(x, c, m, chroma=False):
    """One substream: (m, 16) DC/LP, (16, 16 m) HP plane."""
    A = np.zeros((m, 16), np.int32); P = np.zeros((16, 16 * m), np.int16)
    if not c: return A, P
    v, _ = stream(x, min(c, 256 * m), m); v = np.array(v + [0] * (256 * m - len(v)), np.int64)
    dc = np.cumsum(v[:m])
    if c <= m: dc[c:] = 0
    A[:, 0] = dc
    for j in range(1, 16): A[:, SCAN[j - 1]] = v[m * j:m * j + m]
    if c > 16 * m:
        h = v[16 * m:]; nb = 16 * m
        bx = np.array([4 * (q // 16) + HIL[q % 16][0] for q in range(nb)]) * 4; by = np.array([HIL[q % 16][1] for q in range(nb)]) * 4
        st = 0
        for g in CGS if chroma else [[SCAN[a + k] for k in range(n)] for a, (_, n) in zip(GSTART, GS)]:
            sz = len(g)
            for cc, i in enumerate(g):
                P[by + i // 4, bx + i % 4] = h[st + cc:st + sz * nb:sz]
            st += sz * nb
    return A, P
def band(row, nt, n, me):
    out = [[] for _ in range(3)]; C = np.zeros((nt, 3), int); ok = np.zeros(nt, bool)
    for t in range(nt):
        tl = row[t] if t < len(row) else (); s = None if isinstance(tl, tuple) else subs(tl); m = me if t == nt - 1 else n; ok[t] = bool(s)
        for c in range(3):
            q, x = s[c] if s and c < len(s) else (0, b""); C[t, c] = q; out[c].append(comp(x, q, m if c == 0 else m // 2, c > 0))
    return [np.concatenate([a for a, _ in o]) for o in out], [np.concatenate([p for _, p in o], 1) for o in out], C, ok
def decode(base, pg, pool=None):
    d = strip34720('/m/%s.mdi' % base, pg); hdr = struct.unpack_from('<I', d, 48)[0]
    H, W = struct.unpack_from('<II', d, 60); TW = struct.unpack_from('<H', d, 84)[0]; n = TW // 16
    B = [tiles(b) for b in bands(d)]; nt = max(len(x) for x in B); w = W - TW * (nt - 1); me = min(n, (-(-w // 16) + 1) // 2 * 2)
    R = pool.starmap(band, [(r, nt, n, me) for r in B], 2) if pool else [band(r, nt, n, me) for r in B]
    o = dict(CN=np.stack([r[2] for r in R]), OK=np.stack([r[3] for r in R]), H=H, W=W, TW=TW, hdr=hdr)
    for c in range(3): o['A%d' % c] = np.stack([r[0][c] for r in R]); o['P%d' % c] = np.concatenate([r[1][c] for r in R])
    return o
if __name__ == '__main__':
    with Pool(9) as p:
        for a in sys.argv[1:]:
            base, q = a.rsplit(':', 1)
            for pg in map(int, q.split(',')):
                r = decode(base, pg, p); np.savez_compressed('/s/out/%s-p%d-c3.npz' % (base, pg), **r); cn = r['CN']
                print('%s p%d hdr %#x bands %d tiles %d ok %.3f' % (base, pg, r['hdr'], *r['OK'].shape, r['OK'].mean()), 'TW', r['TW'], 'W', r['W'], 'H', r['H'],
                    *('| comp %d nonempty %d max count %d max|DC| %d max|LP| %d max|HP| %d' % (c, (cn[:, :, c] > 0).sum(), cn[:, :, c].max(), abs(r['A%d' % c][:, :, 0]).max(), abs(r['A%d' % c][:, :, 1:]).max(), abs(r['P%d' % c]).max()) for c in range(3)), flush=True)
