"""Step 10: HP coefficient positions, block order and step by rendering against the key.
Input: a ydecode.py pickle decoded with SEGS=(256,) SEGALIGN=1 (tag, default 'hp'): per tile the whole Y stream, DC +
LP (symbols 0..255, LP layout fm) then HP (symbol 256 + h). A tile is usable when its decode passes the exact end
test (last nonzero at count - 1, inside the data), it is not its band's last tile (page edge), C1 and C2 counts are 0
(grey; env GREY=0 drops this and env KEYY picks the key's luma: g (default), cocg (R + 2G + B) / 4, 601). LP j >= 3
are slots whose position is fitted too (env LPX=0: tiles with a nonzero LP j >= 3 are dropped instead). A decode of
count 16 (DC only) is usable as it is. Centre tiles: usable, count > 256, and all 8
neighbours usable. HP index h -> (group g, block k, coefficient c): groups of 3, 4, 5, 3 coefficients starting at
0, 768, 1792, 3072, h = start + size * k + c (step 9). Block k (0..255) -> 4x4 block of the tile by ORDER:
'mb' MB-major, raster inside the MB (plane orientation, row 0 = bottom); 'mbf' the same with rows top-down; 'mbc'
MB-major, column-major inside the MB; 'mbx'/'mbfx' raster with x reversed;
'z'/'zf' 2x2 quads in Z order with Z inside; 'hil' the Hilbert curve
found by env BLK; 'ras' a 64 x 4 raster over the tile; 'rasf' that raster top-down.
The HP response is linear (xr.FLOAT): a unit coefficient at position i (xr input index, x = i % 4, y = i // 4) of an
interior block gives a fixed 8x8 kernel (an LP unit at an MB a kernel at MB stride), so each (slot, i) contribution is
built by shifted adds. Fit: for every slot (LP j, HP (g, c)) the position i in 1..15 and scale (in DC steps) by coordinate descent on the squared error over the centre tiles' pixels (key 0 and 255 left out).
usage: hprender.py <base> <page> <orders, e.g. mb,ras> [sweeps] [tag]   (Docker; needs <base>-p<pg>.npy, -dc.npz, -<tag>.pkl)"""
import sys, pickle
import numpy as np
import dcrender as D, xr, local
base, pg = sys.argv[1], int(sys.argv[2]); ORDERS = sys.argv[3].split(',')
SW = int(sys.argv[4]) if len(sys.argv) > 4 else 3; TAG = sys.argv[5] if len(sys.argv) > 5 else 'hp'
xr.FLOAT = True
import os
GREY = int(os.environ.get('GREY', '1')); KEYY = os.environ.get('KEYY', 'g'); LPXF = int(os.environ.get('LPX', '1'))
H, W, TW, _ = D.load(base, pg); n = TW // 16
dec = pickle.load(open('/s/out/%s-p%d-%s.pkl' % (base, pg, TAG), 'rb'))
step = float(np.load('/s/out/%s-p%d-dc.npz' % (base, pg))['step'])
rgb = np.load('/s/out/%s-p%d.npy' % (base, pg)).astype(np.float64)
ref = {'g': rgb[:, :, 1], 'cocg': (rgb[:, :, 0] + 2 * rgb[:, :, 1] + rgb[:, :, 2]) / 4,
       '601': rgb @ np.array([0.299, 0.587, 0.114])}[KEYY]
nb = len(dec); nt = max(len(r) for r in dec); mbw = nt * n; Hp, Wp = 16 * nb, 16 * mbw
G = local.gain(); sc = step / G
GS = [(0, 3), (768, 4), (1792, 5), (3072, 3)]
SLOTS = [('L', j) for j in range(1, 16)] + [('H', g, c) for g in range(4) for c in range(GS[g][1])]
key = np.full((Hp, Wp), np.nan); key[Hp - H:, :W] = ref; key = key[::-1]           # plane orientation (band 0 = rows 0..15)
A = np.zeros((nb, mbw, 16)); usable = np.zeros((nb, nt), bool)
HPV = {}
for b, row in enumerate(dec):
    for t, s in enumerate(row):
        if s is None or s[0][1] is None or t == len(row) - 1: continue
        c, v, last, nbits = s[0]
        if c < 16 or len(v) != c or c > 256 + 3840: continue
        nz = [i for i, x in enumerate(v) if x]
        if c > 16 and (not nz or nz[-1] != c - 1 or last is None or last > nbits): continue
        if GREY and (s[1][0] or s[2][0]): continue
        v = list(v) + [0] * max(0, 256 - len(v))
        if not LPXF and any(v[48:256]): continue
        A[b, t * n:(t + 1) * n, 0] = np.cumsum(v[:n])
        for j in range(1, 16):
            A[b, t * n:(t + 1) * n, j] = v[16 * j:16 * j + 16]
        usable[b, t] = True
        if c > 256: HPV[b, t] = np.array(v[256:] + [0] * (3840 - (c - 256)), np.float64)
cen = [(b, t) for (b, t) in HPV if 0 < b < nb - 1 and 0 < t < nt - 1 and usable[b - 1:b + 2, t - 1:t + 2].all()]
print('key', KEYY, 'grey', GREY, 'usable tiles', int(usable.sum()), 'with HP', len(HPV), 'centre tiles', len(cen), flush=True)
if not cen: sys.exit()
msk = np.zeros((Hp, Wp), bool)
for b, t in cen: msk[16 * b:16 * b + 16, t * TW:(t + 1) * TW] = True
msk &= ~np.isnan(key); kv = np.nan_to_num(key)
msk &= (kv > 0) & (kv < 255)
Y, X = np.nonzero(msk); kvec = kv[Y, X]
print('pixels used', len(Y), flush=True)
a = np.zeros_like(A); a[:, :, 0] = A[:, :, 0] * sc
base_img = xr.recon(a, ov=2)[Y, X] + 128.0
KH = {}                                   # unit HP kernel per position: plane rows/cols -2..5 around the block origin
for i in range(1, 16):
    hp = np.zeros((48, 48)); hp[24 + i // 4, 24 + i % 4] = 1.0
    P = xr.recon(np.zeros((3, 3, 16)), hp, ov=2)
    assert abs(P.sum() - P[22:30, 22:30].sum()) < 1e-9 and np.abs(P).sum() > 0
    KH[i] = P[22:30, 22:30] * sc
KL = {}; LM = 3                           # unit LP kernel per position: MBs -LM..LM around the MB, at MB stride
for i in range(1, 16):
    g = np.zeros((2 * LM + 3, 2 * LM + 3, 16)); g[LM + 1, LM + 1, i] = 1.0
    P = xr.recon(g, ov=2); o = 16 * (LM + 1); w = 16 * LM
    sub = P[o - w:o + 16 + w, o - w:o + 16 + w]
    assert abs(P.sum() - sub.sum()) < 1e-6 * max(1, np.abs(P).sum()), 'LP kernel wider than LM'
    KL[i] = sub * sc
def shifted(K, C, stride, off):
    """sum over grid points of C[y, x] * K placed at (stride y - off, stride x - off), cut to the plane."""
    out = np.zeros((Hp + 2 * off + stride, Wp + 2 * off + stride)); ky, kx = K.shape
    for dy in range(ky):
        for dx in range(kx):
            w = K[dy, dx]
            if w: out[dy:dy + stride * C.shape[0]:stride, dx:dx + stride * C.shape[1]:stride] += w * C
    return out[off:off + Hp, off:off + Wp][Y, X]
ZO = [(0, 0), (1, 0), (0, 1), (1, 1)]
HIL = [(0, 0), (1, 0), (1, 1), (0, 1), (0, 2), (0, 3), (1, 3), (1, 2), (2, 2), (2, 3), (3, 3), (3, 2), (3, 1), (2, 1), (2, 0), (3, 0)]
def blockpos(order, k):
    if order == 'hil':                        # step 10 (BLK fit): MB-major, a Hilbert curve over the 4x4 blocks (plane orientation)
        mb, r = k // 16, k % 16; return 4 * mb + HIL[r][0], HIL[r][1]
    if order in ('z', 'zf'):                  # MB-major, 2x2 quads in Z order, Z inside each quad; zf rows top-down
        mb, r = k // 16, k % 16; qx, qy = ZO[r // 4]; ex, ey = ZO[r % 4]; bx, by = 2 * qx + ex, 2 * qy + ey
        return 4 * mb + bx, (3 - by if order == 'zf' else by)
    if order in ('mbx', 'mbfx'):              # MB-major raster, x reversed (mbfx: and rows top-down)
        mb, r = k // 16, k % 16; bx, by = 3 - r % 4, r // 4
        return 4 * mb + bx, (3 - by if order == 'mbfx' else by)
    if order in ('mb', 'mbf', 'mbc'):
        mb, r = k // 16, k % 16
        bx, by = (r // 4, r % 4) if order == 'mbc' else (r % 4, r // 4)
        if order == 'mbf': by = 3 - by
        return 4 * mb + bx, by
    bx, by = k % 64, k // 64
    return bx, (3 - by if order == 'rasf' else by)
def contrib(order, s, i):
    if s[0] == 'L': return shifted(KL[i], A[:, :, s[1]], 16, 16 * LM)
    st, sz = GS[s[1]]; Cg = np.zeros((nb * 4, mbw * 4))
    for (b, t), hv in HPV.items(): Cg[4 * b + BY[order], 64 * t + BX[order]] = hv[st + s[2]:st + sz * 256:sz]
    return shifted(KH[i], Cg, 4, 2)
BX, BY = {}, {}
for o in ORDERS:
    p = [blockpos(o, k) for k in range(256)]; BX[o] = np.array([x for x, _ in p]); BY[o] = np.array([y for _, y in p])
R0 = kvec - base_img
def score(img):
    d = np.abs(np.clip(np.floor(img + 0.5), 0, 255) - kvec); return (d == 0).mean(), (d <= 1).mean()
print('dc only: sse %.0f, exact %.4f within 1 %.4f' % ((float(R0 @ R0),) + score(base_img)), flush=True)
def lsq(x, r):
    xx = float(x @ x)
    if xx == 0: return float(r @ r), 0.0
    s = float(x @ r) / xx; e = r - s * x; return float(e @ e), s
res = {}; LPC = {}
for o in ORDERS:
    XS = {}
    for s in SLOTS:
        if s[0] == 'L' and (s, 1) in LPC: XS.update({(s, i): LPC[s, i] for i in range(1, 16)}); continue
        if s[0] == 'L' and not A[:, :, s[1]].any(): continue
        for i in range(1, 16): XS[s, i] = contrib(o, s, i).astype(np.float32)
        if s[0] == 'L': LPC.update({(s, i): XS[s, i] for i in range(1, 16)})
    SL = [s for s in SLOTS if (s, 1) in XS]
    model = np.zeros_like(R0); pos = {}; scl = {}
    for sw in range(SW):
        for s in SL:
            r = R0 - model + (scl[s] * XS[s, pos[s]] if s in pos else 0)
            e, sv, i = min(lsq(XS[s, i], r) + (i,) for i in range(1, 16))
            model = (R0 - r) + sv * XS[s, i]; pos[s] = i; scl[s] = sv
        e = R0 - model; print('order %s sweep %d sse %.0f' % (o, sw, float(e @ e)), flush=True)
    print('  pixels exact %.4f within 1 %.4f' % score(base_img + model))
    for s in SL:
        r = R0 - model + scl[s] * XS[s, pos[s]]
        L = sorted((lsq(XS[s, i], r) + (i,)) for i in range(1, 16)); e0 = float(r @ r)
        print('  %-10s -> i %2d (x%d y%d) step %+.3f  sse drop %.0f  2nd i %2d ratio %.3f' % (
            s, pos[s], pos[s] % 4, pos[s] // 4, scl[s], e0 - L[0][0], L[1][2], (e0 - L[1][0]) / max(1e-9, e0 - L[0][0])), flush=True)
    res[o] = dict(pos=pos, scl=scl)
pickle.dump(res, open('/s/out/%s-p%d-hprender-%s.pkl' % (base, pg, KEYY), 'wb'))
if os.environ.get('BLK'):
    # step 10: env BLK = 'g,c,i;g,c,i...': with the LP fitted (last order's model, LP slots only), for each listed HP slot
    # at fixed position i, find for every in-MB block index r (0..15) the 4x4 block (x, y in plane orientation) it fills.
    o = ORDERS[-1]; model = sum(res[o]['scl'][s] * LPC[s, res[o]['pos'][s]] for s in SLOTS if s[0] == 'L' and (s, 1) in LPC)
    r0 = R0 - model
    for spec in os.environ['BLK'].split(';'):
        g, c, i = [int(x) for x in spec.split(',')]; st, sz = GS[g]; tab = []
        for r in range(16):
            L = []
            for p in range(16):
                Cg = np.zeros((nb * 4, mbw * 4))
                for (b, t), hv in HPV.items():
                    Cg[4 * b + p // 4, 64 * t + 4 * np.arange(16) + p % 4] = hv[st + c + sz * r:st + sz * 256:sz * 16]
                L.append(lsq(shifted(KH[i], Cg, 4, 2), r0) + (p,))
            L.sort(); e0 = float(r0 @ r0)
            tab.append('r%d->(x%d,y%d) %.0f/%.2f' % (r, L[0][2] % 4, L[0][2] // 4, e0 - L[0][0], (e0 - L[1][0]) / max(1e-9, e0 - L[0][0])))
        print('BLK slot g %d c %d i %d:' % (g, c, i), ' '.join(tab), flush=True)
