"""Render track 1: decode a 34720 page's Y with ptcdec.py into coefficient planes (plane orientation: row 0 = image bottom).
Writes /s/out/<base>-p<pg>-c.npz: A (bands, MBs, 16) int32, index i = 4 y + x: i 0 the absolute DC, others LP at scan position i;
HPP (16 bands, 16 MBs) int16, HP coded values at their 4x4 position; MD (bands, tiles) largest |DC step|;
G (bands, tiles) bool: both chroma streams empty; OK (bands, tiles) bool: Y decoded; H W TW hdr.
Raw coded integers, no sign convention. usage: planes.py <base>:<pg>,... ...   (Docker; one process per page)"""
import sys, struct
from multiprocessing import Pool
import numpy as np
from tiles import strip34720, bands, tiles
from simple import subs
from ptcdec import stream
SCAN = [1, 4, 5, 2, 6, 8, 9, 3, 7, 10, 12, 13, 11, 14, 15]
GS = [(0, 3), (768, 4), (1792, 5), (3072, 3)]; GSTART = [0, 3, 7, 12]
HIL = [(0, 0), (1, 0), (1, 1), (0, 1), (0, 2), (0, 3), (1, 3), (1, 2), (2, 2), (2, 3), (3, 3), (3, 2), (3, 1), (2, 1), (2, 0), (3, 0)]
def decode(base, pg):
    d = strip34720('/m/%s.mdi' % base, pg); hdr = struct.unpack_from('<I', d, 48)[0]
    H, W = struct.unpack_from('<II', d, 60); TW = struct.unpack_from('<H', d, 84)[0]; n = TW // 16
    B = [tiles(b) for b in bands(d)]; nb = len(B); nt = max(len(x) for x in B); w = W - TW * (nt - 1)
    me = min(n, (-(-w // 16) + 1) // 2 * 2); mbw = n * (nt - 1) + me
    A = np.zeros((nb, mbw, 16), np.int32); P = np.zeros((16 * nb, 16 * mbw), np.int16)
    MD = np.zeros((nb, nt), np.int32); G = np.zeros((nb, nt), bool); OK = np.zeros((nb, nt), bool)
    for b, row in enumerate(B):
        for t, tl in enumerate(row):
            s = None if isinstance(tl, tuple) else subs(tl)
            if not s: continue
            m = me if t == nt - 1 else n; c, x = s[0]; G[b, t] = not any(u[0] for u in s[1:]); OK[b, t] = True
            if not c: continue
            v, _ = stream(x, min(c, 256 * m), m); v = np.array(v + [0] * (256 * m - len(v)), np.int64)
            k = t * n; dc = np.cumsum(v[:m])
            if c <= m: dc[c:] = 0          # DC-only: count = last nonzero DC + 1
            A[b, k:k + m, 0] = dc; MD[b, t] = abs(v[1:m]).max(initial=0)
            for j in range(1, 16): A[b, k:k + m, SCAN[j - 1]] = v[m * j:m * j + m]
            if c > 16 * m:
                h = v[16 * m:]; nblk = 16 * m
                bx = np.array([4 * (q // 16) + HIL[q % 16][0] for q in range(nblk)]) * 4 + 16 * k; by = np.array([HIL[q % 16][1] for q in range(nblk)]) * 4 + 16 * b
                st = 0
                for g, (_, sz) in enumerate(GS):
                    for cc in range(sz):
                        i = SCAN[GSTART[g] + cc]; P[by + i // 4, bx + i % 4] = h[st + cc:st + sz * nblk:sz]
                    st += sz * nblk
    return dict(A=A, HPP=P, MD=MD, G=G, OK=OK, H=H, W=W, TW=TW, hdr=hdr)
def job(a):
    base, pg = a; r = decode(base, pg); np.savez_compressed('/s/out/%s-p%d-c.npz' % (base, pg), **r)
    return '%s p%d hdr %#x bands %d tiles %d ok %.3f grey tiles %d of them with HP/LP %d |LP|max %d |HP|max %d' % (base, pg, r['hdr'], r['G'].shape[0], r['G'].shape[1], r['OK'].mean(),
        r['G'].sum(), sum(1 for b, t in np.argwhere(r['G']) if r['HPP'][16 * b:16 * b + 16, r['TW'] * t:r['TW'] * (t + 1)].any() or r['A'][b, r['TW'] // 16 * t:r['TW'] // 16 * (t + 1), 1:].any()), abs(r['A'][:, :, 1:]).max(), abs(r['HPP']).max())
if __name__ == '__main__':
    L = [(a.rsplit(':', 1)[0], int(q)) for a in sys.argv[1:] for q in a.rsplit(':', 1)[1].split(',')]
    with Pool(9) as p:
        for s in p.imap_unordered(job, L, 1): print(s, flush=True)
