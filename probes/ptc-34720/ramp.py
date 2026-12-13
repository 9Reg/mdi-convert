"""Print the key's pixels across one macroblock DC step (row and column profiles) beside the transform's
output for ov 0/1/2. Picks DC-only tiles with one step whose tiles above and below decode to the same 16 DCs.
usage: ramp.py <base> <page> <n examples>"""
import sys
import numpy as np
import dcrender as D
base, pg, n = sys.argv[1], int(sys.argv[2]), int(sys.argv[3])
H, W, TW, T = D.load(base, pg)
ref = np.load('/s/out/%s-p%d.npy' % (base, pg))[:, :, 1].astype(np.int64)
imgs = {ov: D.render(H, W, TW, T, D.dcs, q, ov, 'full', 0, 3) for ov, q in ((0, 480), (1, 330), (2, 225))}
ok = imgs[0][1]; shown = 0
for b in range(1, ok.shape[0] - 1):
    r0 = H - 16 * (b + 1)
    for t in range(1, ok.shape[1] - 1):
        if shown >= n or (t + 2) * TW > W or not ok[b - 1:b + 2, t - 1:t + 2].all(): continue
        v = D.dcs(T[b][t][0][1]); st = np.nonzero(np.diff(v))[0]
        nb = [D.dcs(T[bb][t][0][1]) for bb in (b - 1, b + 1)]
        if len(st) != 1 or not all((x == v).all() for x in nb) or not 2 <= st[0] <= 12: continue
        c = t * TW + 16 * (st[0] + 1)
        print('b%d t%d levels %d->%d at mb %d' % (b, t, v[st[0]], v[st[0] + 1], st[0] + 1))
        print('  key row8 ', ' '.join('%3d' % x for x in ref[r0 + 8, c - 12:c + 12]))
        for ov in (0, 1, 2): print('  ov%d row8  ' % ov, ' '.join('%3d' % x for x in imgs[ov][0][r0 + 8, c - 12:c + 12]))
        print('  key col', ' '.join('%3d' % x for x in ref[r0 - 6:r0 + 22, c + 4]))
        shown += 1
