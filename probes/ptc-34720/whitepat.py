"""Fingerprint of a flat DC through the transform: on tiles whose 3x3 neighbourhood is all the identical
blank-tile bytes, print the key's pattern over one 16x16 macroblock (G channel), check it repeats, then
search Q (DC*Q rounded, step 1/64) and rnd for a local render (OVERLAP_MODE 2) reproducing it exactly.
usage: whitepat.py <base> <page> <DC> <Qlo> <Qhi>"""
import sys
import numpy as np
import dcrender as D, local
base, pg, dc, lo, hi = sys.argv[1], int(sys.argv[2]), int(sys.argv[3]), float(sys.argv[4]), float(sys.argv[5])
H, W, TW, T = D.load(base, pg); n = TW // 16
ref = np.load('/s/out/%s-p%d.npy' % (base, pg)).astype(np.int64)
from tiles import strip34720, bands, tiles
import struct
d = strip34720('/m/%s.mdi' % base, pg); raw = [tiles(b) for b in bands(d)]
blank = bytes.fromhex('2100170010009f')
pats = {}
for b in range(1, len(raw) - 1):
    if H - 16 * (b + 1) < 0: continue
    for t in range(1, len(raw[b]) - 1):
        if (t + 2) * TW > W: continue
        if not all(raw[bb][tt][:7] == blank and len(raw[bb][tt]) == 33 for bb in (b - 1, b, b + 1) for tt in (t - 1, t, t + 1)): continue
        k = local.keytile(ref, H, TW, b, t)
        mbs = {k[:, 16 * i:16 * i + 16, 1].tobytes() for i in range(n)}
        for m in mbs: pats[m] = pats.get(m, 0) + 1
        if (k[:, :, 0] != k[:, :, 1]).any() or (k[:, :, 2] != k[:, :, 1]).any(): print('b%d t%d channels differ' % (b, t))
print('distinct macroblock patterns', len(pats), 'counts', sorted(pats.values(), reverse=True)[:5])
top = max(pats, key=pats.get); P = np.frombuffer(top, np.int64).reshape(16, 16)
for r in P: print(' '.join('%3d' % x for x in r))
hits = 0; M = {}
q = lo
while q <= hi:
    for rnd in range(8):
        o = local.reg(np.full((3, 3 * n), dc), q, rnd)
        for nm, oo in (('full', o), ('band', o[::-1])):
            if all((oo[:, 16 * i:16 * i + 16] == P).all() for i in range(n)):
                M.setdefault((rnd, nm), []).append(q); hits += 1
    q += 1 / 64
print('matches', hits)
for k in sorted(M): print('rnd %d flip %s Q %.4f .. %.4f (%d)' % (k[0], k[1], min(M[k]), max(M[k]), len(M[k])))
