"""Fit Q and rnd on trusted DC-only tiles: a tile (3x3 DC-only neighbourhood, decoded with dcrender.Q)
is trusted when its local render at Q0/rnd0 is within 1 grey level everywhere. Then count exact tiles
for a Q grid x rnd 0..7. XRFLOAT=1 in the environment: real-arithmetic transform (Q = grey per DC step, rnd = offset).
usage: stepfit.py <base> <page> <Q0> <rnd0> <lo:hi:step>"""
import sys
import numpy as np
import dcrender as D, local, xr, os
xr.FLOAT = os.environ.get("XRFLOAT") == "1"
NPZ = np.load('/s/out/%s-p%s-dc.npz' % (sys.argv[1], sys.argv[2])) if os.environ.get('DCNPZ') == '1' else None   # DCNPZ=1: DCs from dcsolve.py
MAXST = int(os.environ["MAXST"]) if os.environ.get("MAXST") else None   # keep only neighbourhoods whose tiles have <= MAXST DC steps
base, pg, q0, r0 = sys.argv[1], int(sys.argv[2]), float(sys.argv[3]), float(sys.argv[4])
lo, hi, st = (float(x) for x in sys.argv[5].split(':'))
H, W, TW, T = D.load(base, pg); n = TW // 16
ref = np.load('/s/out/%s-p%d.npy' % (base, pg))[:, :, 1].astype(np.int64)
def dcok(s): return s is not None and s[0][0] == 16 and not s[1][0] and not s[2][0]
S = []; cand = 0
for b in range(1, len(T) - 1):
    if H - 16 * (b + 1) < 0: continue
    for t in range(1, len(T[b]) - 1):
        if (t + 2) * TW > W or len(T[b - 1]) <= t + 1 or len(T[b + 1]) <= t + 1: continue
        if not all(dcok(T[bb][tt]) for bb in (b - 1, b, b + 1) for tt in (t - 1, t, t + 1)): continue
        vs = [D.dcs(T[bb][tt][0][1]) if NPZ is None else NPZ['dc'][bb, tt * n:(tt + 1) * n] for bb in (b - 1, b, b + 1) for tt in (t - 1, t, t + 1)]
        if any(v is None for v in vs): continue
        if MAXST is not None and any(np.count_nonzero(np.diff(v[:n])) > MAXST for v in vs): continue
        a = np.array([np.concatenate([vs[3 * i + j][:n] for j in range(3)]) for i in range(3)])
        k = local.keytile(ref, H, TW, b, t)
        e = np.abs(local.reg(a, q0, r0) - k).max(); cand += 1
        if e <= 1: S.append((a, k, len(np.unique(a)) > 1))
print('candidates', cand, 'trusted tiles', len(S), 'with a step', sum(x[2] for x in S))
q = lo; best = []
while q <= hi + 1e-9:
    for rnd in ([k << local.PREC for k in range(8)] if not xr.FLOAT else [x / 16 for x in range(16)]):
        ex = px = 0
        for a, k, _ in S:
            e = local.reg(a, q, rnd) != k; ex += int(not e.any()); px += int(e.sum())
        best.append((ex, q, rnd, 1 - px / (len(S) * 16 * TW + 1e-9)))
    q += st
best.sort(reverse=True)
for x in best[:8]: print('exact %d/%d Q %.4f rnd %g pixels exact %.5f' % (x[0], len(S), x[1], x[2], x[3]))
if len(sys.argv) > 6:
    ex, q, rnd = best[0][:3]; shown = 0
    from collections import Counter
    pos = Counter(); flat = Counter()
    for a, k, _ in S:
        o = local.reg(a, q, rnd); d = o - k
        for r, c in zip(*np.nonzero(d)):
            pos[(int(r), int(c) % 16, int(d[r, c]))] += 1
        if d.any() and shown < int(sys.argv[6]):
            cols = np.nonzero(d.any(axis=0))[0]; c0 = max(0, cols[0] - 4)
            print('tile DCs (centre band):', a[1, n:2 * n].tolist(), 'err cols', cols.tolist()[:12], 'rows', np.nonzero(d.any(axis=1))[0].tolist())
            for r in range(16): print('  key', ' '.join('%3d' % x for x in k[r, c0:c0 + 16]), ' | model', ' '.join('%3d' % x for x in o[r, c0:c0 + 16]))
            shown += 1
    print('errors by (row, col mod 16, sign), top 20:', pos.most_common(20))
