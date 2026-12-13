"""Step 8: LP index and step. From ydecode.py's pickle build the DC/LP grid of a page (DC = cumsum of Y symbols
0..n-1; LP j of MB mb at 16 + 16 (j - 1) + mb), render through xr.recon (real arithmetic, OVERLAP_MODE 2,
DC scale step / G as in coderkey.py) and, on centre tiles whose 3x3 neighbourhood has Y count <= 256 and chroma
counts 0 (no HP, grey), fit for each coded j the xr input index i (1..15) and the LP step s_j (in DC steps) by
coordinate descent on the squared error against the key (pixels where the key is 0 or 255 are left out).
Then: per-tile check that the global j -> i map is the best one on every tile; and the pixel score.
Mode HPNB=1 (3rd arg 'hp'): neighbours may hold HP (count > 256; their first 256 symbols are used as DC/LP); HP
reaches a neighbour only through the second-level overlap (2 px), so the centre tile's outer 3 px are left out.
LAYOUT (5th arg): how coded position p = 16..255 maps to (MB, slot 1..15): 'fm' frequency-major, slot j = (p-16)//16 + 1
(the step-7 reading); 'mb4' bands of 16 at 16/32/48 (slots 1-3) then bands of 64 at 64/128/192, each MB-major with 4
values per MB (slots 4-7, 8-11, 12-15); 'r2' the same 64-bands as a 2 x 32 raster (row = 2x2 row, col = 2 mb + x).
6th arg: decode pickle tag (default 'dec': /s/out/<base>-p<pg>-<tag>.pkl).
usage: lpfit.py <base> <page> [sweeps] [hp|strict] [fm|mb4|r2] [tag]   (Docker; needs /s/out/<base>-p<pg>.npy, -dc.npz, -dec.pkl)"""
import sys, pickle
import numpy as np
import dcrender as D, xr, local
base, pg = sys.argv[1], int(sys.argv[2]); SW = int(sys.argv[3]) if len(sys.argv) > 3 else 4
HPNB = len(sys.argv) > 4 and sys.argv[4] == 'hp'
xr.FLOAT = True
H, W, TW, _ = D.load(base, pg); n = TW // 16
LAYOUT = sys.argv[5] if len(sys.argv) > 5 else 'fm'; TAG = sys.argv[6] if len(sys.argv) > 6 else 'dec'
dec = pickle.load(open('/s/out/%s-p%d-%s.pkl' % (base, pg, TAG), 'rb'))
def place(p):
    q = p - 16
    if LAYOUT == 'fm' or q < 48: return q % 16, q // 16 + 1
    band, r = (p - 64) // 64, (p - 64) % 64
    if LAYOUT == 'mb4': return r // 4, 4 + 4 * band + r % 4
    row, col = r // 32, r % 32
    return col // 2, 4 + 4 * band + 2 * row + col % 2
z = np.load('/s/out/%s-p%d-dc.npz' % (base, pg)); step = float(z['step'])
ref = np.load('/s/out/%s-p%d.npy' % (base, pg))[:, :, 1].astype(np.float64)
nb = len(dec); nt = max(len(r) for r in dec); mbw = nt * n; G = local.gain()
A = np.zeros((nb, mbw, 16))            # [..., 0] DC, [..., j] coded LP j (before any index map)
cnt = np.full((nb, nt), 99999); grey = np.zeros((nb, nt), bool)
for b, row in enumerate(dec):
    for t, s in enumerate(row):
        if s is None or s[0][1] is None: continue
        c, v = s[0][0], s[0][1]; cnt[b, t] = c
        grey[b, t] = s[1][0] == 0 and s[2][0] == 0
        nm = min(n, len(v)) if c >= 16 else len(v)
        v = list(v) + [0] * max(0, 256 - len(v))
        A[b, t * n:t * n + nm, 0] = np.cumsum(v[:nm])
        if nm == n:
            for p in range(16, 256):
                mb, j = place(p); A[b, t * n + mb, j] = v[p]
cen = []
for b in range(1, nb - 1):
    if H - 16 * (b + 2) < 0: continue
    for t in range(1, nt - 1):
        if (t + 2) * TW > W: continue
        nbh = (slice(b - 1, b + 2), slice(t - 1, t + 2))
        ok = (cnt[nbh] < 99999).all() if HPNB else (cnt[nbh] <= 256).all()
        if ok and grey[nbh].all() and 16 < cnt[b, t] <= 256: cen.append((b, t))
print('layout', LAYOUT, 'decode', TAG)
print('centre tiles (16 < count <= 256, grey 3x3, neighbours %s):' % ('any count, 3 px border dropped' if HPNB else 'count <= 256'), len(cen))
def render(a):
    img = xr.recon(a, ov=2)[::-1]
    return img[img.shape[0] - H:, :W]
rows = []; cols = []; tid = []
for k, (b, t) in enumerate(cen):
    r0 = H - 16 * (b + 1); m = 3 if HPNB else 0
    yy, xx = np.mgrid[r0 + m:r0 + 16 - m, t * TW + m:(t + 1) * TW - m]
    rows.append(yy.ravel()); cols.append(xx.ravel()); tid.append(np.full(yy.size, k))
rows = np.concatenate(rows); cols = np.concatenate(cols); tid = np.concatenate(tid)
key = ref[rows, cols]; use = (key > 0) & (key < 255)
print('pixels', key.size, 'used', int(use.sum()))
sc = step / G
a0 = np.zeros_like(A); a0[:, :, 0] = A[:, :, 0] * sc
base_img = render(a0)[rows, cols] + 128.0
R0 = key - base_img
X = {}
for j in range(1, 16):
    if not A[:, :, j].any(): continue
    for i in range(1, 16):
        a = np.zeros_like(A); a[:, :, i] = A[:, :, j] * sc
        X[j, i] = render(a)[rows, cols].astype(np.float32)
J = sorted({j for j, i in X if float(X[j, i][use] @ X[j, i][use]) > 0})
print('coded j present:', J, ' nonzero MBs per j:', {j: int((A[:, :, j] != 0).sum()) for j in J})
u = use
def best(j, res):
    out = []
    for i in range(1, 16):
        x = X[j, i][u]; xx = float(x @ x)
        if xx == 0: continue
        s = float(x @ res[u]) / xx; e = float(((res[u] - s * x) ** 2).sum())
        out.append((e, i, s))
    return sorted(out)
pi = {}; s = {}; model = np.zeros_like(R0)
for j in J:                       # start: each j alone against the DC residual
    e, i, sj = best(j, R0)[0]; pi[j] = i; s[j] = sj
model = sum(s[j] * X[j, pi[j]] for j in J)
for sw in range(SW):
    for j in J:
        res = R0 - model + s[j] * X[j, pi[j]]
        L = best(j, res); e, i, sj = L[0]
        model = model - s[j] * X[j, pi[j]] + sj * X[j, i]; pi[j] = i; s[j] = sj
    print('sweep', sw, 'sse %.0f' % float(((R0 - model)[u] ** 2).sum()), 'dc-only sse %.0f' % float((R0[u] ** 2).sum()))
print('j -> index (fx, fy), step in DC steps, runner-up index and its sse ratio:')
for j in J:
    res = R0 - model + s[j] * X[j, pi[j]]; L = best(j, res)
    print('  j %2d -> i %2d (fx %d fy %d)  s %+.3f   2nd i %2d x%.3f' % (j, pi[j], pi[j] % 4, pi[j] // 4, s[j], L[1][1], L[1][0] / L[0][0]))
# per-tile: is the global index the best on each tile, for each j present in that tile?
win = tot = 0; lose = []
for j in J:
    res = R0 - model + s[j] * X[j, pi[j]]
    for k, (b, t) in enumerate(cen):
        if not A[b, t * n:(t + 1) * n, j].any(): continue
        m = (tid == k) & u; r = res[m]
        es = []
        for i in range(1, 16):
            x = X[j, i][m]
            if not x.any(): continue
            for sg in (1, -1): es.append((float(((r - sg * abs(s[j]) * x) ** 2).sum()), i, sg))
        es.sort(); tot += 1
        if es[0][1] == pi[j] and es[0][2] == np.sign(s[j]): win += 1
        else: lose.append((j, es[0][1], es[0][0] / [e for e in es if e[1] == pi[j] and e[2] == np.sign(s[j])][0][0]))
print('per-tile check: global (index, sign) best on %d of %d (tile, j) cases' % (win, tot))
for x in lose[:20]: print('   j %d best i %d, sse ratio best/global %.3f' % x)
# pixel score with the fitted map
for lab, mod in (('dc only', 0 * model), ('dc + lp', model)):
    out = np.clip(np.floor(base_img + mod + 0.5), 0, 255); d = np.abs(out - key)
    te = [bool((d[tid == k] == 0).all()) for k in range(len(cen))]
    t1 = [bool((d[tid == k] <= 1).all()) for k in range(len(cen))]
    print('%s: pixels exact %.4f, within 1 %.4f, tiles exact %d, within 1 %d of %d, mean |d| %.3f' % (lab, (d == 0).mean(), (d <= 1).mean(), sum(te), sum(t1), len(cen), d.mean()))
pickle.dump(dict(pi=pi, s=s), open('/s/out/%s-p%d-lpfit-%s-%s.pkl' % (base, pg, LAYOUT, TAG), 'wb'))
