"""Coder track 4: decoded Y DCs (cumulated DPCM) against the key's MB means (full tiles, rows on the page): per tile group
(largest DC step < 12 / >= 12 by the new rule), |pixel(DC) - key mean| of the 16 MBs, with ptcdec and with the old
coder.P. pixel = 128 + d * header / 65536 / 1.28. Grey of the key = (R + 2G + B) / 4. usage (Docker): pixcmp.py <base> <page> """
import sys, struct; sys.path.insert(0, '/w')
import numpy as np
import ptcdec, coder as old
OLD = dict(old.P, HT=99, KRM=10 ** 9)      # the coder before track 4
from tiles import strip34720, bands, tiles
from simple import subs
base, pg = sys.argv[1], int(sys.argv[2])
d = strip34720('/m/%s.mdi' % base, pg); H, W = struct.unpack_from('<II', d, 60); h = struct.unpack_from('<I', d, 48)[0]; TW = 256
K = np.load('/s/out/%s-p%d.npy' % (base, pg)).astype(float); Y = (K[:, :, 0] + 2 * K[:, :, 1] + K[:, :, 2]) / 4
E = {}
for b, bd in enumerate(bands(d)):
    y0 = H - 16 * (b + 1)
    if y0 < 0: continue
    for t, x in enumerate(tiles(bd)):
        s = None if isinstance(x, tuple) else subs(x)
        if not s or (t + 1) * TW > W: continue
        c, data = s[0]
        key = Y[y0:y0 + 16, t * TW:(t + 1) * TW].reshape(16, 16, 16).mean((0, 2))
        v = np.array(ptcdec.stream(data, min(c, 16), 16)[0]); g = 'large' if np.abs(v[1:]).max() >= 12 else 'small'
        try: o = np.array(old.decode(data, 16, OLD)[0])
        except ValueError: o = np.zeros(16)
        for nm, z in (('new', v), ('old', o)):
            px = np.clip(128 + np.cumsum(z) * h / 65536 / 1.28, 0, 255)
            E.setdefault((g, nm), []).append(np.abs(px - key))
for k in sorted(E):
    a = np.array(E[k]); print(base, hex(h), k, 'tiles', len(a), 'median |px| %.2f 90%% %.2f 99%% %.2f | MB 15: median %.2f 90%% %.2f 99%% %.2f' % (np.median(a), *np.percentile(a, (90, 99)), np.median(a[:, 15]), *np.percentile(a[:, 15], (90, 99))))
