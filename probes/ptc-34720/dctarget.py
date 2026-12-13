"""DC-only tiles with targets from dcsolve.py: print the target symbol list ([v0] + DPCM of the 16 solved
DCs) beside the Y bits, for tiles the rlgr2 best constants decode wrongly. Also save all (bits, target)
pairs to /s/out/<base>-p<pg>-dct.npy-like pickle for fitting. usage: dctarget.py <base> <page> <n shown> [clip DC, default 34 (0x4cd36); ~195 for 0xd567]"""
import sys, pickle
import numpy as np
import dcrender as D, rlgr2
base, pg, ns = sys.argv[1], int(sys.argv[2]), int(sys.argv[3]); CLIP = int(sys.argv[4]) if len(sys.argv) > 4 else 34
H, W, TW, T = D.load(base, pg); n = TW // 16
z = np.load('/s/out/%s-p%d-dc.npz' % (base, pg)); dc = z['dc']
out = []; shown = 0; good = 0
for b, row in enumerate(T):
    if H - 16 * (b + 1) < 0: continue
    for t, s in enumerate(row):
        if not z['dconly'][b, t] or (t + 2) * TW > W or b == 0 or t == 0 or H - 16 * (b + 2) < 0: continue   # plane edges: no edge filters in xr.py
        v = dc[b, t * n:(t + 1) * n].astype(int)
        if v.max() >= CLIP: continue          # clipped white: not solvable from the key
        tg = [int(v[0])] + [int(x) for x in np.diff(v)]
        out.append((s[0][1], tg))
        try: r = rlgr2.decode(s[0][1], 16, D.Q)[0]
        except ValueError: r = None
        if r == tg: good += 1
        elif shown < ns:
            bits = ''.join('{:08b}'.format(x) for x in s[0][1]).rstrip('0')
            print('target', tg, '\n  rlgr2 ', r, '\n  bits  ', bits); shown += 1
print('tiles', len(out), 'rlgr2 best decodes exactly', good)
pickle.dump(out, open('/s/out/%s-p%d-dct.pkl' % (base, pg), 'wb'))
