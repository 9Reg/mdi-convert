"""Coder track 4: 0xd567 DC-only Y tiles of one page (interior, no chroma, distinct) against the key: the key level at the centre of each MB
(4x4 mode) must be floor(128 + d * header / 65536 / 1.28) of the decoded DC d where the MB's 10x10 centre is one level.
usage (Docker): dipcheck.py <base> <page>"""
import sys, struct; sys.path.insert(0, '/w')
import numpy as np, ptcdec
from math import floor
from tiles import strip34720, bands, tiles
from simple import subs
base, pg = sys.argv[1], int(sys.argv[2])
d = strip34720('/m/%s.mdi' % base, pg); H, W = struct.unpack_from('<II', d, 60); h = struct.unpack_from('<I', d, 48)[0]; TW = 256
K = np.load('/s/out/%s-p%d.npy' % (base, pg)).astype(int)[:, :, 1]; ok = n = wo = wn = 0; tl = set()
for b, bd in enumerate(bands(d)):
    y0 = H - 16 * (b + 1)
    if y0 < 0: continue
    for t, x in enumerate(tiles(bd)):
        s = None if isinstance(x, tuple) else subs(x)
        if not s or (t + 1) * TW > W or s[0][0] != 16 or s[1][0] or s[2][0]: continue
        v = np.cumsum(ptcdec.stream(s[0][1], 16, 16)[0]); seen = s[0][1] in tl; tl.add(s[0][1])
        for i in range(16):
            c = K[y0 + 6:y0 + 10, t * TW + 16 * i + 6:t * TW + 16 * i + 10]
            if c.min() != c.max(): continue
            px = floor(128 + v[i] * h / 65536 / 1.28); g = px == c[0, 0]; n += 1; ok += g
            if i and v[i] != v[i - 1]: wn += 1; wo += g
print(base, pg, 'distinct tiles', len(tl), 'flat MB centres', n, 'equal', ok, '| after a nonzero DC step', wn, 'equal', wo)
