"""Step 11: the dequantiser. With the LP positions and HP order of step 10 fixed (LP j -> scan[j - 1], HP (g, c) ->
scan[(0, 3, 7, 12)[g] + c], HP blocks MB-major on the Hilbert curve) and xr.SIGNS (env SIGN=0 turns it off), every
slot's contribution to the centre tiles' pixels is one column; any dequantiser that is linear in the coded values is a
grouping of the columns with one constant per group, scored from the columns' Gram matrix. Steps are in DC steps
(the page's DC step / xr's DC gain, as hprender.py). Tiles, centre tiles and key as in hprender.py (env GREY, KEYY).
Models: 'free' one step per slot (30); 'sep3' the same with f(1) free too (5); 'sepg'
sep with HP step = LP step x 1.4615 (the DC gain of one overlap level: HP passes only the second level) (3: f2, f3, one
step); 'pos' a per-position table shared by LP and HP times one HP/LP ratio (16);
'one' one LP and one HP step (2); 'cls' one step per (LP|HP, class), class = how many of x, y are >= 2 (6);
'clsm' one LP and one HP step times class factors (1, f1, f2) shared by LP and HP (4); 'sep' one LP and one HP step
times per-axis factors f(x) f(y), f = (1, 1, f2, f3) for frequency 0..3 (4); '+dc' also refits the DC step; env RND: pixel = floor(value + RND), default 0.5;
env MODELS: comma list; env MARGIN m: only pixels with m < key < 255 - m (default 0); env NOCLIP=1: drop centre tiles
holding any key pixel at 0 or 255 (a clipped key biases every step down);
'+dz' adds a dead-zone term (step x sign(v)) per LP and HP; '+off' a constant pixel offset.
Several pages: each is fitted alone and with the constants fitted on the first page (cross-check).
Step 13: env DCFIX=<scale>:<offset> (DC scale and pixel offset fixed in every model: (B) is 1.00033473:-0.5); model 'fix'
(one scale times the per-position table in env FACT, 16 values i = 4 y + x, HP = 1.4615 LP).
Step 12: env DCSCAN=<model>:<scales>[:<offsets>] (DC scale and pixel offset fixed, the rest refitted); env PTILE=all
(PERTILE with the factors fitted on all pages, not each page's own).
usage: dqfit.py <base>:<page>[,<base>:<page>...]   (Docker; needs <base>-p<pg>.npy, -dc.npz, -hp.pkl)"""
import sys, os, pickle
import numpy as np
import dcrender as D, xr, local
xr.FLOAT = True; xr.SIGNS = os.environ.get('SIGN', '1') != '0'
GREY = int(os.environ.get('GREY', '1')); KEYY = os.environ.get('KEYY', 'g')
NOCLIP = int(os.environ.get('NOCLIP', '0')); MARGIN = float(os.environ.get('MARGIN', '0'))   # key 0/255 handling
RND = float(os.environ.get('RND', '0.5'))      # pixel = floor(value + RND); 0 = truncation
DCFIX = tuple(float(x) for x in os.environ['DCFIX'].split(':')) if os.environ.get('DCFIX') else None
CLEAN = int(os.environ.get('CLEAN', '0')); STROKE = os.environ.get('STROKE'); MAGC = [(1, 1), (2, 2), (3, 4), (5, 8), (9, 10 ** 6)]   # step 13: |coded value| classes
FACT = [float(x) for x in os.environ['FACT'].split(',')] if os.environ.get('FACT') else None   # 16 factors, i = 4 y + x
MODELS = os.environ.get('MODELS', 'free,free+dc,pos,cls,clsm,one,one+dc,one+dz,clsm+dz,clsm+off,free+dz+off').split(',')
SCAN = [1, 4, 5, 2, 6, 8, 9, 3, 7, 10, 12, 13, 11, 14, 15]
GS = [(0, 3), (768, 4), (1792, 5), (3072, 3)]; GSTART = [0, 3, 7, 12]
SLOTS = [('L', j, SCAN[j - 1]) for j in range(1, 16)] + [('H', g, c, SCAN[GSTART[g] + c]) for g in range(4) for c in range(GS[g][1])]
HIL = [(0, 0), (1, 0), (1, 1), (0, 1), (0, 2), (0, 3), (1, 3), (1, 2), (2, 2), (2, 3), (3, 3), (3, 2), (3, 1), (2, 1), (2, 0), (3, 0)]
BX = np.array([4 * (k // 16) + HIL[k % 16][0] for k in range(256)]); BY = np.array([HIL[k % 16][1] for k in range(256)])
def cls(i): return (i % 4 >= 2) + (i // 4 >= 2)
G = local.gain()
_a = np.zeros((5, 5, 16)); _a[:, :, 0] = 1.0; xr_og = G / float(xr.recon(_a, ov=1)[40, 40])   # one overlap level's DC gain, 1.4615
def page(base, pg):
    H, W, TW, _ = D.load(base, pg); n = TW // 16
    dec = pickle.load(open('/s/out/%s-p%d-hp.pkl' % (base, pg), 'rb'))
    step = float(np.load('/s/out/%s-p%d-dc.npz' % (base, pg))['step']); sc = step / G
    rgb = np.load('/s/out/%s-p%d.npy' % (base, pg)).astype(np.float64)
    ref = {'g': rgb[:, :, 1], 'cocg': (rgb[:, :, 0] + 2 * rgb[:, :, 1] + rgb[:, :, 2]) / 4,
           '601': rgb @ np.array([0.299, 0.587, 0.114])}[KEYY]
    nb = len(dec); nt = max(len(r) for r in dec); mbw = nt * n; Hp, Wp = 16 * nb, 16 * mbw
    key = np.full((Hp, Wp), np.nan); key[Hp - H:, :W] = ref; key = key[::-1]
    A = np.zeros((nb, mbw, 16)); usable = np.zeros((nb, nt), bool); HPV = {}; MD = np.full((nb, nt), 999)   # MD: largest DC step
    for b, row in enumerate(dec):
        for t, s in enumerate(row):
            if s is None or s[0][1] is None or t == len(row) - 1: continue
            c, v, last, nbits = s[0]
            if c < 16 or len(v) != c or c > 256 + 3840: continue          # hostile: count capped at the tile's maximum
            nz = [i for i, x in enumerate(v) if x]
            if c > 16 and (not nz or nz[-1] != c - 1 or last is None or last > nbits): continue
            if GREY and (s[1][0] or s[2][0]): continue
            v = list(v) + [0] * max(0, 256 - len(v))
            A[b, t * n:(t + 1) * n, 0] = np.cumsum(v[:n])
            for j in range(1, 16): A[b, t * n:(t + 1) * n, j] = v[16 * j:16 * j + 16]
            usable[b, t] = True; MD[b, t] = max(map(abs, v[1:n]), default=0)
            if c > 256: HPV[b, t] = np.array(v[256:] + [0] * (3840 - (c - 256)), np.float64)
    cen = [(b, t) for (b, t) in HPV if 0 < b < nb - 1 and 0 < t < nt - 1 and usable[b - 1:b + 2, t - 1:t + 2].all()]
    okt = np.zeros((nb, nt), bool)                  # clean: tile and its 8 neighbours without a DC step |d| >= 12 (step 13)
    for b, t in cen: okt[b, t] = (MD[b - 1:b + 2, t - 1:t + 2] < 12).all()
    if CLEAN: cen = [(b, t) for (b, t) in cen if okt[b, t] == (CLEAN > 0)]   # env CLEAN=1 clean centre tiles only, -1 the rest
    msk = np.zeros((Hp, Wp), bool)
    for b, t in cen: msk[16 * b:16 * b + 16, t * TW:(t + 1) * TW] = True
    msk &= ~np.isnan(key); kv = np.nan_to_num(key)
    if NOCLIP:                                      # env NOCLIP=1: drop every centre tile holding a key pixel at 0 or 255
        for b, t in cen:
            blk = kv[16 * b:16 * b + 16, t * TW:(t + 1) * TW]
            if ((blk <= 0) | (blk >= 255)).any(): msk[16 * b:16 * b + 16, t * TW:(t + 1) * TW] = False
    msk &= (kv > MARGIN) & (kv < 255 - MARGIN)
    Y, X = np.nonzero(msk); kvec = kv[Y, X]
    print('%s p%d: key %s grey %d usable tiles %d with HP %d centre tiles %d pixels %d (clean centre tiles %d)' % (
        base, pg, KEYY, GREY, int(usable.sum()), len(HPV), len(cen), len(Y), int(okt.sum())), flush=True)
    a = np.zeros_like(A); a[:, :, 0] = A[:, :, 0] * sc; dcimg = xr.recon(a, ov=2)[Y, X]
    if DCFIX: dcimg = DCFIX[0] * dcimg + DCFIX[1]   # env DCFIX (step 13): DC scale and pixel offset fixed in every model
    def shifted(K, C, stride, off):
        out = np.zeros((Hp + 2 * off + stride, Wp + 2 * off + stride)); ky, kx = K.shape
        for dy in range(ky):
            for dx in range(kx):
                w = K[dy, dx]
                if w: out[dy:dy + stride * C.shape[0]:stride, dx:dx + stride * C.shape[1]:stride] += w * C
        return out[off:off + Hp, off:off + Wp][Y, X]
    LM = 3; cols = {}; HG = {}
    for s in SLOTS:
        i = s[-1]
        if s[0] == 'L':
            g = np.zeros((2 * LM + 3, 2 * LM + 3, 16)); g[LM + 1, LM + 1, i] = 1.0
            P = xr.recon(g, ov=2); o = 16 * (LM + 1); w = 16 * LM; K = P[o - w:o + 16 + w, o - w:o + 16 + w] * sc
            C = A[:, :, s[1]]; cols[s] = shifted(K, C, 16, 16 * LM); cols[s + ('z',)] = shifted(K, np.sign(C), 16, 16 * LM)
        else:
            hp = np.zeros((48, 48)); hp[24 + i // 4, 24 + i % 4] = 1.0
            K = xr.recon(np.zeros((3, 3, 16)), hp, ov=2)[22:30, 22:30] * sc
            st, sz = GS[s[1]]; Cg = np.zeros((nb * 4, mbw * 4))
            for (b, t), hv in HPV.items(): Cg[4 * b + BY, 64 * t + BX] = hv[st + s[2]:st + sz * 256:sz]
            cols[s] = shifted(K, Cg, 4, 2); cols[s + ('z',)] = shifted(K, np.sign(Cg), 4, 2); HG[s] = (Cg, K)
    xmag = None
    if STROKE:                                      # env STROKE (step 13): per-magnitude columns, factors fixed at sepg's
        f = (1.0, 1.0, 0.80, 0.92); xmag = np.zeros((len(Y), 2 * len(MAGC)))
        for s in SLOTS:
            i = s[-1]; fi = f[i % 4] * f[i // 4]
            if s[0] == 'L':
                g = np.zeros((2 * LM + 3, 2 * LM + 3, 16)); g[LM + 1, LM + 1, i] = 1.0
                P = xr.recon(g, ov=2); o = 16 * (LM + 1); w = 16 * LM; K = P[o - w:o + 16 + w, o - w:o + 16 + w] * sc
                C = A[:, :, s[1]]; stv, off, col0 = 16, 16 * LM, 0
            else: C, K = HG[s]; stv, off, col0 = 4, 2, len(MAGC); fi *= xr_og
            for k, (lo, hi) in enumerate(MAGC):
                Cm = C * ((np.abs(C) >= lo) & (np.abs(C) <= hi))
                if Cm.any(): xmag[:, col0 + k] += fi * shifted(K, Cm, stv, off)
        clean = okt[Y // 16, X // TW]
    names = list(SLOTS) + [s + ('z',) for s in SLOTS] + ['dc', 'off']
    cols['dc'] = dcimg; cols['off'] = np.ones(len(Y))
    Xm = np.stack([cols[k] for k in names], 1)
    r0 = kvec - 128.0 - dcimg
    def kcols(s):                                   # 64 columns: unit 8x8 kernel entries for HP slot s (KFIT)
        Cg, K = HG[s]; out = []
        for e in range(64):
            U = np.zeros((8, 8)); U[e // 8, e % 8] = sc; out.append(shifted(U, Cg, 4, 2))
        return np.stack(out, 1), K / sc
    tinfo = {(b, t): (int(MD[b, t]), float(np.abs(A[b, t * n:(t + 1) * n, 1:]).max()), float(np.abs(HPV[b, t]).max()),
                      int(np.count_nonzero(HPV[b, t]))) for (b, t) in cen}   # (DC step, max |LP|, max |HP|, HP nonzeros)
    return dict(py=Y, px=X, tinfo=tinfo, xmag=xmag, clean=clean if STROKE else None, md=MD, name='%s p%d' % (base, pg), X=Xm, r0=r0, kvec=kvec, dcimg=dcimg, names=names, kcols=kcols,
                tile=(Y // 16) * 1000 + X // TW,
                M=Xm.T @ Xm, b=Xm.T @ r0, rr=float(r0 @ r0))
NS = len(SLOTS)
def design(model, par=None):
    """(30 + 30 + 2) x p matrix T: coefficient vector = T w. par: fixed nonlinear parameters (pos: ratio; clsm: f1, f2)."""
    base_m = model.split('+')[0]; ext = model.split('+')[1:]; cs = []
    def col(f):
        c = np.zeros(2 * NS + 2)
        for k, s in enumerate(SLOTS): c[k] = f(s)
        return c
    if base_m == 'free': cs = [col(lambda s, q=q: float(s == q)) for q in SLOTS]
    elif base_m == 'one': cs = [col(lambda s, t=t: float(s[0] == t)) for t in 'LH']
    elif base_m == 'cls': cs = [col(lambda s, t=t, k=k: float(s[0] == t and cls(s[-1]) == k)) for t in 'LH' for k in range(3)]
    elif base_m == 'clsm':
        f = (1.0,) + tuple(par); cs = [col(lambda s, t=t: f[cls(s[-1])] * (s[0] == t)) for t in 'LH']
    elif base_m == 'sep':                           # per-axis factors: frequency 0, 1 -> 1, 2 -> f2, 3 -> f3; factor f(x) f(y)
        f = (1.0, 1.0) + tuple(par); cs = [col(lambda s, t=t: f[s[-1] % 4] * f[s[-1] // 4] * (s[0] == t)) for t in 'LH']
    elif base_m == 'sep3':                          # sep with frequency 1 free too: f = (1, f1, f2, f3)
        f = (1.0,) + tuple(par); cs = [col(lambda s, t=t: f[s[-1] % 4] * f[s[-1] // 4] * (s[0] == t)) for t in 'LH']
    elif base_m == 'sepg':                          # sep with LP step = HP step / 1.4615 (one overlap level's DC gain): one column
        f = (1.0, 1.0) + tuple(par); og = xr_og
        cs = [col(lambda s: f[s[-1] % 4] * f[s[-1] // 4] * (1.0 if s[0] == 'L' else og))]
    elif base_m == 'fix':                           # step 13: a given per-position table (env FACT), HP = 1.4615 LP, one scale
        og = xr_og; cs = [col(lambda s: FACT[s[-1]] * (1.0 if s[0] == 'L' else og))]
    elif base_m == 'pos': cs = [col(lambda s, i=i: (s[-1] == i) * (1.0 if s[0] == 'L' else par[0])) for i in range(1, 16)]
    for e in ext:
        if e == 'dz':
            for t in 'LH':
                c = np.zeros(2 * NS + 2)
                for k, s in enumerate(SLOTS): c[NS + k] = float(s[0] == t)
                cs.append(c)
        if e in ('dc', 'off'): c = np.zeros(2 * NS + 2); c[2 * NS + ('dc', 'off').index(e)] = 1.0; cs.append(c)
    return np.stack(cs, 1)
def solve(pgs, T):
    M = sum(T.T @ p['M'] @ T for p in pgs); b = sum(T.T @ p['b'] for p in pgs)
    return np.linalg.lstsq(M, b, rcond=None)[0]
def sse(p, T, w): v = T @ w; return p['rr'] - 2 * float(p['b'] @ v) + float(v @ p['M'] @ v)
def pix(p, T, w):
    img = p['dcimg'] + 128.0 + p['X'] @ (T @ w); d = np.abs(np.clip(np.floor(img + RND), 0, 255) - p['kvec'])
    return (d == 0).mean(), (d <= 1).mean()
def grid(pgs, model, ranges):
    import itertools
    best = None
    for par in itertools.product(*ranges):
        T = design(model, par); w = solve(pgs, T); e = sum(sse(p, T, w) for p in pgs)
        if best is None or e < best[0]: best = (e, par)
    return best[1]
specs = [x.split(':') for x in sys.argv[1].split(',')]
pgs = [page(b, int(q)) for b, q in specs]
for p in pgs:
    print('%s: dc only sse %.0f, exact %.4f within 1 %.4f' % ((p['name'], p['rr']) + pix(p, design('one'), np.zeros(2))), flush=True)
def par_for(model, sel):
    m = model.split('+')[0]
    if m == 'sep3': return grid(sel, model, [np.arange(0.8, 1.21, 0.04), np.arange(0.6, 1.01, 0.04), np.arange(0.7, 1.11, 0.04)])
    if m in ('sep', 'sepg'): return grid(sel, model, [np.arange(0.5, 1.21, 0.02), np.arange(0.5, 1.21, 0.02)])
    if m == 'clsm': return grid(sel, model, [np.arange(0.5, 1.21, 0.02), np.arange(0.4, 1.21, 0.02)])
    if m == 'pos': return grid(sel, model, [np.arange(0.8, 2.21, 0.02)])
    return None
def show(T, w, model):
    out = []
    for k in range(T.shape[1]):
        nz = [i for i in np.nonzero(T[:, k])[0]]
        lab = ('L' if nz[0] < 15 else 'H' if nz[0] < 30 else 'Lz' if nz[0] < 45 else 'Hz' if nz[0] < 60 else ['dc', 'off'][nz[0] - 60])
        out.append('%s%+.3f' % (lab, w[k]))
    return ' '.join(out)
fits = {}
for model in MODELS:
    for tag, sel in [('own', None), ('all', pgs)]:
        if tag == 'all' and len(pgs) < 2: continue
        for p in (pgs if sel is None else [None]):
            use = [p] if sel is None else sel; par = par_for(model, use); T = design(model, par); w = solve(use, T)
            fits[model, tag, None if p is None else p['name']] = (par, w)
            for q in use:
                e = sse(q, T, w); ex, w1 = pix(q, T, w)
                print('%-12s fit %-22s on %-22s sse %10.0f exact %.4f within 1 %.4f%s' % (
                    model, tag if p is None else p['name'], q['name'], e, ex, w1,
                    '' if par is None else '  par ' + ' '.join('%.2f' % x for x in par)), flush=True)
            if model.split('+')[0] == 'pos':
                tb = np.zeros(16); tb[1:16] = w[:15]
                print('    LP table (rows y 0..3, cols x 0..3):', ' | '.join(' '.join('%.3f' % tb[4 * y + x] for x in range(4)) for y in range(4)), ' HP = LP x %.2f' % par[0], show(T, w, model).split(' ', 15)[-1] if T.shape[1] > 15 else '', flush=True)
            elif model.split('+')[0] != 'free': print('   ', show(T, w, model), flush=True)
    if len(pgs) > 1:                                # cross-check: constants from page 0 on the others
        par, w = fits[model, 'own', pgs[0]['name']]; T = design(model, par)
        for q in pgs[1:]:
            ex, w1 = pix(q, T, w)
            print('%-12s fit %-22s on %-22s sse %10.0f exact %.4f within 1 %.4f  (cross)' % (model, pgs[0]['name'], q['name'], sse(q, T, w), ex, w1), flush=True)
for p in pgs:                                       # free per-slot steps, for the table
    if ('free', 'own', p['name']) not in fits: continue
    par, w = fits['free', 'own', p['name']]
    print(p['name'], 'free steps:', ' '.join('%s%d:%+.3f' % ('L' if s[0] == 'L' else 'H', s[-1], w[k]) for k, s in enumerate(SLOTS)))
pickle.dump({k: (v[0], v[1].tolist()) for k, v in fits.items()}, open('/s/out/dqfit-%s-%s.pkl' % (KEYY, os.environ.get('SIGN', '1')), 'wb'))
if os.environ.get('KFIT'):
    # env KFIT=1: on the first page, with every other slot at the 'pos+dc' fit, fit each HP slot's 8x8 pixel kernel freely
    # (64 unknowns, unit = one DC step) and compare it with xr's kernel at the slot's position: gain = <Kf, Kx> / <Kx, Kx>,
    # shape error = |Kf - gain Kx| / |Kf| (0 = xr's basis exactly, up to a gain).
    p = pgs[0]; par = par_for('pos+dc', [p]); T = design('pos+dc', par); w = solve([p], T); v = T @ w
    for k, s in enumerate(SLOTS):
        if s[0] != 'H' or v[k] == 0: continue
        r = p['r0'] - p['X'] @ v + p['X'][:, k] * v[k]
        C, Kx = p['kcols'](s); Kf = np.linalg.lstsq(C, r, rcond=None)[0].reshape(8, 8)
        g = float((Kf * Kx).sum() / (Kx * Kx).sum()); e = np.linalg.norm(Kf - g * Kx) / max(1e-12, np.linalg.norm(Kf))
        e0 = float(r @ r); ef = float(np.sum((r - C @ Kf.ravel()) ** 2)); ex = float(np.sum((r - v[k] * p['X'][:, k]) ** 2))
        print('KFIT %-12s i %2d gain %.3f (pos table %.3f) shape err %.3f  sse drop free %.0f xr %.0f' % (
            s, s[-1], g, v[k], e, e0 - ef, e0 - ex), flush=True)
if os.environ.get('PERTILE'):
    # env PERTILE=<model>: fit that model on each centre tile alone (its pixels only; neighbours' coefficients included
    # through the columns) and print the constants per tile, to see whether the steps vary from tile to tile.
    model = os.environ['PERTILE']
    for p in pgs:
        par = par_for(model, pgs if os.environ.get('PTILE') == 'all' else [p]); T = design(model, par); rows = []   # env PTILE=all (step 12): factors fitted on all pages
        for tl in np.unique(p['tile']):
            m = p['tile'] == tl; Xt = p['X'][m] @ T; w = np.linalg.lstsq(Xt, p['r0'][m], rcond=None)[0]
            rows.append((tl, w))
        W = np.array([w for _, w in rows])
        print('PERTILE %s %s: %d tiles; per constant median / 10%% / 90%%:' % (model, p['name'], len(rows)),
              ' '.join('%.3f/%.3f/%.3f' % (np.median(W[:, k]), np.percentile(W[:, k], 10), np.percentile(W[:, k], 90)) for k in range(W.shape[1])), flush=True)
        print('   ', ' '.join('b%d t%d %s' % (tl // 1000, tl % 1000, ','.join('%.2f' % x for x in w)) for tl, w in rows), flush=True)
if os.environ.get('RESBIN'):
    # env RESBIN=<model>: that model (fitted on all pages) per key level band: pixels, rms of key - render, within 1
    model = os.environ['RESBIN']; par = par_for(model, pgs); T = design(model, par); w = solve(pgs, T)
    for p in pgs:
        img = p['dcimg'] + 128.0 + p['X'] @ (T @ w); r = p['kvec'] - img; d = np.abs(np.clip(np.floor(img + 0.5), 0, 255) - p['kvec'])
        out = []
        for lo, hi in ((0, 32), (32, 96), (96, 160), (160, 224), (224, 244), (244, 250), (250, 255)):
            m = (p['kvec'] > lo) & (p['kvec'] <= hi) if lo else (p['kvec'] <= hi)
            if m.any(): out.append('%d..%d: %d px rms %.2f w1 %.3f' % (lo, hi, int(m.sum()), float(np.sqrt(np.mean(r[m] ** 2))), float((d[m] <= 1).mean())))
        print('RESBIN %s %s:' % (model, p['name']), ' | '.join(out), flush=True)
if os.environ.get('DCSCAN'):
    # env DCSCAN=<model>:<scale,scale,...>[:<offset,...>] (step 12): the DC scale (x the page's DC step) and a pixel offset
    # held fixed, the model's LP/HP constants refitted on all pages; per page sse, exact and within-1 pixels. Scale 1 = the
    # dcsolve step (3.75). Env DCONLY=1 also scores the DC-only render of the same pixels (no LP/HP).
    f = os.environ['DCSCAN'].split(':'); model = f[0]; scales = [float(x) for x in f[1].split(',')]
    offs = [float(x) for x in f[2].split(',')] if len(f) > 2 else [0.0]
    par = par_for(model, pgs); T = design(model, par)
    for a in scales:
        for o in offs:
            e = np.zeros(2 * NS + 2); e[2 * NS] = a - 1.0; e[2 * NS + 1] = o
            M = sum(T.T @ p['M'] @ T for p in pgs); b = sum(T.T @ (p['b'] - p['M'] @ e) for p in pgs)
            w = np.linalg.lstsq(M, b, rcond=None)[0]; v = T @ w + e; out = []
            for p in pgs:
                img = p['dcimg'] + 128.0 + p['X'] @ v; d = np.abs(np.clip(np.floor(img + RND), 0, 255) - p['kvec'])
                s = p['rr'] - 2 * float(p['b'] @ v) + float(v @ p['M'] @ v)
                out.append('%s sse %8.0f exact %.4f w1 %.4f' % (p['name'], s, (d == 0).mean(), (d <= 1).mean()))
            print('DCSCAN %s scale %.5f (step %.5f) off %+.3f w %s | %s' % (model, a, a * 3.75, o, ' '.join('%.4f' % x for x in w), ' | '.join(out)), flush=True)
if STROKE:
    # env STROKE=<model> (step 13): that model fitted on all pages, residual key - render by key band, split into pixels of
    # clean tiles (tile and 8 neighbours without a DC step |d| >= 12) and the rest; then on clean pixels a per-|value|-class
    # step (LP and HP, factors fixed at f2 0.80, f3 0.92): is the dequantiser nonlinear in the magnitude?
    model = STROKE; par = par_for(model, pgs); T = design(model, par); w = solve(pgs, T)
    bandsk = ((0, 64), (64, 128), (128, 192), (192, 224), (224, 244), (244, 250), (250, 255))
    for p in pgs:
        img = p['dcimg'] + 128.0 + p['X'] @ (T @ w); r = p['kvec'] - img
        d = np.abs(np.clip(np.floor(img + RND), 0, 255) - p['kvec'])
        print('STROKE %s %s: clean pixels %d of %d' % (model, p['name'], int(p['clean'].sum()), len(r)), flush=True)
        for tag, cm in (('clean', p['clean']), ('other', ~p['clean'])):
            out = []
            for lo, hi in bandsk:
                m = cm & (p['kvec'] > lo) & (p['kvec'] <= hi) if lo else cm & (p['kvec'] <= hi)
                if m.any(): out.append('%d..%d: %d px mean %+.2f rms %.2f w1 %.3f' % (lo, hi, int(m.sum()), float(r[m].mean()), float(np.sqrt(np.mean(r[m] ** 2))), float((d[m] <= 1).mean())))
            print('  %s: %s' % (tag, ' | '.join(out)), flush=True)
        out = []                                    # by the render before the output clip: does the key follow a clip at 0 / 255 only?
        q = np.clip(np.floor(img + RND), 0, 255)
        for lo, hi in ((-1e9, 0), (0, 64), (64, 192), (192, 244), (244, 250), (250, 255), (255, 258), (258, 262), (262, 1e9)):
            m = p['clean'] & (img + RND >= lo) & (img + RND < hi)
            if m.any(): out.append('%g..%g: %d px key mean %.1f out-key mean %+.2f rms %.2f key 255 %.2f' % (
                lo, hi, int(m.sum()), float(p['kvec'][m].mean()), float((q - p['kvec'])[m].mean()),
                float(np.sqrt(np.mean((q - p['kvec'])[m] ** 2))), float((p['kvec'][m] >= 255).mean())))
        print('  clean pixels by render before the clip:\n    ' + '\n    '.join(out), flush=True)
        tl = p['tile']; rows = []                  # per tile holding key <= 224 pixels: where the dark misses are
        for tv in np.unique(tl[p['kvec'] <= 224]):
            m = (tl == tv) & (p['kvec'] <= 224); bt = (int(tv // 1000), int(tv % 1000)); ti = p['tinfo'][bt]
            rows.append('b%d t%d %s dark %d mean %+.1f rms %.1f key min %d render min %.0f | dc step %d max|LP| %.0f max|HP| %.0f HP nz %d' % (
                bt + ('clean' if p['clean'][m][0] else 'other', int(m.sum()), float(r[m].mean()), float(np.sqrt(np.mean(r[m] ** 2))),
                      int(p['kvec'][m].min()), float(img[m].min())) + ti))
        print('  tiles with key <= 224 pixels:\n    ' + '\n    '.join(rows), flush=True)
        if os.environ.get('WIN'):                   # env WIN=b,t[;b,t]: key / render window (12 x 12) at the tile's darkest key pixel
            K2 = {(y, x): (k, v) for y, x, k, v in zip(p['py'], p['px'], p['kvec'], img)}
            for bt in os.environ['WIN'].split(';'):
                b0, t0 = (int(x) for x in bt.split(',')); m = p['tile'] == b0 * 1000 + t0
                if not m.any(): continue
                j = np.argmin(np.where(m, p['kvec'], 999)); y0, x0 = int(p['py'][j]) - 6, int(p['px'][j]) - 6
                print('  window b%d t%d rows %d.. cols %d.. (key / render rounded)' % (b0, t0, y0, x0))
                for y in range(y0, y0 + 12):
                    print('   ', ' '.join('%3d/%3d' % (K2[y, x][0], np.floor(K2[y, x][1] + RND)) if (y, x) in K2 else '   .   ' for x in range(x0, x0 + 12)))
        cm = p['clean']; Xg = p['xmag'][cm]; rr = p['r0'][cm]
        wm = np.linalg.lstsq(Xg, rr, rcond=None)[0]; rm = rr - Xg @ wm
        imgm = p['kvec'][cm] - rm; dm = np.abs(np.clip(np.floor(imgm + RND), 0, 255) - p['kvec'][cm])
        nnz = (np.abs(Xg) > 1e-9).sum(0)
        print('  per-|v| steps on clean pixels (LP %s | HP %s): %s  (pixels touched %s)' % (
            MAGC, MAGC, ' '.join('%.3f' % x for x in wm), ' '.join(str(int(x)) for x in nnz)), flush=True)
        dk = p['kvec'][cm] < 244
        print('  with them: dark (key < 244) rms %.2f w1 %.3f; all clean sse %.0f w1 %.4f' % (
            float(np.sqrt(np.mean(rm[dk] ** 2))) if dk.any() else 0, float((dm[dk] <= 1).mean()) if dk.any() else 0, float(rm @ rm), float((dm <= 1).mean())), flush=True)
