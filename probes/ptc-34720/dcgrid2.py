"""Fit RLGR constants on DC-only tiles (counts 16,0,0) against the answer key: target = [DC] + DPCM of the
16 macroblock levels, q_i = round((grey at row 8, col 16i+8) - 128) / step) (sign of the differences
tried both ways). Kept: tiles with at most <maxnz> nonzero differences. usage: dcgrid2.py <base> <page> <step> <maxnz>"""
import sys, struct, itertools
import numpy as np
from tiles import strip34720, bands, tiles
from simple import subs
import rlgr2
base, pg, step, mx = sys.argv[1], int(sys.argv[2]), float(sys.argv[3]), int(sys.argv[4])
d = strip34720('/m/%s.mdi' % base, pg); B = bands(d)
H, W = struct.unpack_from('<II', d, 60); TW = struct.unpack_from('<H', d, 84)[0]
ref = np.load('/s/out/%s-p%d.npy' % (base, pg)).astype(float).mean(axis=2)
S = []
for bi, b in enumerate(B):
    r0 = H - 16 * (bi + 1)
    if r0 < 0: continue
    for ti, t in enumerate(tiles(b)):
        s = subs(t)
        if s[0][0] != 16 or s[1][0] or s[2][0] or (ti + 1) * TW > W: continue
        q = np.round((ref[r0 + 8, ti * TW + 8:ti * TW + TW:16] - 128) / step).astype(int)
        df = [int(x) for x in np.diff(q)]
        if 0 < sum(1 for x in df if x) <= mx: S.append((s[0][1], int(q[0]), df))
print('tiles', len(S))
def score(q, sg, cap):
    m = bad = 0
    for data, q0, df in S:
        tg = [q0] + [sg * x for x in df]
        try: r = rlgr2.decode(data, 16, q, stop=tg)
        except ValueError: r = None
        if r is not None and r[0] == tg: m += 1
        else:
            bad += 1
            if bad > cap: return m
    return m
import random
random.seed(2); random.shuffle(S)
full = S; S = full[:30]
res = []
for UP, DN, UQ, DQ, KRDN, KRT, MAP, SEP, krpg0, KRS in itertools.product(range(1, 9), (5, 6, 7), range(1, 5), range(1, 9), (1, 2, 3), (1, 2), ('rfx', 'alt'), (0, 1), (0, 4, 8), (0, 1, 2)):
        if not SEP and krpg0: continue
        q = dict(LS=3, kp0=8, krp0=8, UP=UP, DN=DN, UQ=UQ, DQ=DQ, KRDN=KRDN, KRT=KRT, MAP=MAP, KPMAX=80, SEP=SEP, krpg0=krpg0, KRS=KRS)
        for sg in (1, -1):
            m = score(q, sg, 12)
            if m >= 15: res.append((m, sg, q))
print('stage 1 candidates', len(res))
S = full
res = sorted(((score(q, sg, len(S)), sg, q) for m, sg, q in res), key=lambda r: -r[0])
print('best of', len(S)); [print(r) for r in res[:12]]
