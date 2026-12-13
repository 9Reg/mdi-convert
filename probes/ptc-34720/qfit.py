"""Fit the DC dequantiser and output rounding with OVERLAP_MODE 2: for each Q (DC value * Q, rounded),
render the DC-only tiles once and score out = ((P + rnd) >> 3) + 128 for rnd 0..7.
usage: qfit.py <base> <page> <lo:hi:step> [ov] [scale: out = ((P + rnd) >> scale) + 128]"""
import sys
import numpy as np
import dcrender as D, xr
base, pg = sys.argv[1], int(sys.argv[2]); lo, hi, st = (float(x) for x in sys.argv[3].split(':'))
ov = int(sys.argv[4]) if len(sys.argv) > 4 else 2
sc = int(sys.argv[5]) if len(sys.argv) > 5 else 3
H, W, TW, T = D.load(base, pg)
ref = np.load('/s/out/%s-p%d.npy' % (base, pg))[:, :, 1].astype(np.int64)
q = lo
while q <= hi + 1e-9:
    # render once, then re-quantise the output for each rnd
    nb = len(T); nt = max(len(r) for r in T); mbw = nt * TW // 16
    dclp = np.zeros((nb, mbw, 16), np.int64); okm = np.zeros((nb, nt), bool)
    for b, row in enumerate(T):
        for t, s in enumerate(row):
            if s is None or s[0][0] != 16 or s[1][0] or s[2][0]: continue
            v = D.dcs(s[0][1])
            if v is None: continue
            n = TW // 16; dclp[b, t * n:(t + 1) * n, 0] = np.round(v[:n] * q).astype(np.int64); okm[b, t] = True
    P = xr.recon(dclp, ov=ov)[::-1]; P = P[P.shape[0] - H:, :W]
    line = []
    for rnd in range(1 << sc):
        img = np.clip(((P + rnd) >> sc) + 128, 0, 255)
        res = D.score(img, ref, okm, H, W, TW); mx = np.array([r[2] for r in res]); me = np.array([r[3] for r in res])
        line.append('r%d %d/%d %.3f' % (rnd, (mx == 0).sum(), len(res), me.mean()))
    print('Q %.3f' % q, ' | '.join(line))
    q += st
