"""Step 12: pin the DC step on flat areas. Every macroblock whose own tile and the tiles holding its 8 neighbours are
DC-only (Y count <= 16, chroma counts 0, decoded without error) and whose 3x3 neighbourhood of decoded DCs is one value d:
histogram of the key's green pixels in the macroblock's central 8x8 (the lapping of a flat field is flat, so these pixels
are 128 + d x step, rounded). Prints, per d, the pixel histogram, and per candidate step the share of those pixels it
renders exactly (pixel = floor(128 + d step + RND), RND 0.5). usage: dcflat.py <base>:<page>[,...] [step,...]
(Docker; needs <base>-p<pg>.npy and the ydecode.py pickle <base>-p<pg>-hp.pkl)"""
import sys, pickle, struct
import numpy as np
import dcrender as D
from collections import Counter, defaultdict
steps = [float(x) for x in sys.argv[2].split(',')] if len(sys.argv) > 2 else []
H48 = {}
lv = defaultdict(Counter)
for spec in sys.argv[1].split(','):
    base, pg = spec.split(':'); pg = int(pg)
    H, W, TW, _ = D.load(base, pg); n = TW // 16
    if not (16 <= TW <= 4096 and TW % 16 == 0 and 0 < H <= 1 << 16 and 0 < W <= 1 << 16): raise SystemExit('bad geometry')
    dec = pickle.load(open('/s/out/%s-p%d-hp.pkl' % (base, pg), 'rb'))
    rgb = np.load('/s/out/%s-p%d.npy' % (base, pg))
    if rgb.shape[:2] != (H, W): raise SystemExit('key shape differs')
    nb = len(dec); nt = max(len(r) for r in dec); mbw = nt * n; Hp, Wp = 16 * nb, 16 * mbw
    if Hp < H or Wp < W: raise SystemExit('plane smaller than page')
    key = np.full((Hp, Wp), -1, np.int16); key[Hp - H:, :W] = rgb[:, :, 1]; key = key[::-1]
    dc = np.full((nb, mbw), np.nan)
    for b, row in enumerate(dec):
        for t, s in enumerate(row):
            if s is None or len(s) < 3 or s[0][1] is None: continue
            c, v = s[0][0], s[0][1]
            if not (1 <= c <= 16) or len(v) != c or s[1][0] or s[2][0]: continue
            v = list(v) + [0] * (n - len(v))
            dc[b, t * n:(t + 1) * n] = np.cumsum(v[:n])
    for b in range(1, nb - 1):
        for m in range(1, mbw - 1):
            w = dc[b - 1:b + 2, m - 1:m + 2]
            if np.isnan(w).any() or (w != w[1, 1]).any(): continue
            px = key[16 * b + 4:16 * b + 12, 16 * m + 4:16 * m + 12]
            if (px < 0).any(): continue
            lv[int(w[1, 1])].update(px.ravel().tolist())
tot = Counter()
for d in sorted(lv):
    c = lv[d]; k = sum(c.values()); top = c.most_common(3)
    line = 'DC %3d px %7d | %s |' % (d, k, ' '.join('%d:%.3f' % (g, x / k) for g, x in top))
    for s in steps:
        g = int(np.clip(np.floor(128 + d * s + 0.5), 0, 255)); line += ' %.6f->%d %.3f' % (s, g, c[g] / k); tot[s] += c[g]
    print(line, flush=True)
n_all = sum(sum(c.values()) for c in lv.values())
for s in steps: print('step %.6f: %d of %d flat pixels exact (%.4f)' % (s, tot[s], n_all, tot[s] / max(1, n_all)))
