"""On tiles whose 3x3 neighbourhood is one flat DC level (all 144 macroblocks equal), print the key's grey
level beside the local render's, per level, for a few Q and rnd. usage: flatq.py <base> <page>"""
import sys
import numpy as np
import dcrender as D, local
base, pg = sys.argv[1], int(sys.argv[2])
H, W, TW, T = D.load(base, pg); n = TW // 16
ref = np.load('/s/out/%s-p%d.npy' % (base, pg))[:, :, 1].astype(np.int64)
lv = {}
for b in range(1, len(T) - 1):
    if H - 16 * (b + 1) < 0: continue
    for t in range(1, len(T[b]) - 1):
        if (t + 2) * TW > W: continue
        try: vs = [D.dcs(T[bb][tt][0][1]) if T[bb][tt][0][0] == 16 and not T[bb][tt][1][0] else None for bb in (b - 1, b, b + 1) for tt in (t - 1, t, t + 1)]
        except (TypeError, IndexError): continue
        if any(v is None for v in vs): continue
        a = np.concatenate([v[:n] for v in vs])
        if (a != a[0]).any(): continue
        k = local.keytile(ref, H, TW, b, t)
        lv.setdefault(int(a[0]), []).append((int(k.min()), int(k.max())))
for v in sorted(lv):
    ks = sorted(set(lv[v]))
    row = []
    for q, r in ((224.25, 3), (225, 0), (224.5, 1), (225.5, 0)):
        o = local.reg(np.full((3, 3 * n), v), q, r); row.append('%g/%d:%d..%d' % (q, r, o.min(), o.max()))
    print('DC', v, 'tiles', len(lv[v]), 'key min..max', ks[:4], ' '.join(row))
