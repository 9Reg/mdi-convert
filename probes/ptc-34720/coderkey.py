"""Judge coder.py against the key where it disagrees with the dctarget targets: for each DC-only target tile
(same selection as dctarget.py) whose coder decode differs from the solved DCs, render the page DC-only
twice (solved DCs; solved DCs with the coder's DCs put in for those tiles), real arithmetic, OVERLAP_MODE 2,
and compare the tile's mean |key - render| (rounded render). Prints counts: coder better / equal / worse.
usage: coderkey.py <base> <page> [n listed]"""
import sys
import numpy as np
import dcrender as D, xr, local, coder
base, pg = sys.argv[1], int(sys.argv[2]); NL = int(sys.argv[3]) if len(sys.argv) > 3 else 0
xr.FLOAT = True
H, W, TW, T = D.load(base, pg); n = TW // 16
z = np.load('/s/out/%s-p%d-dc.npz' % (base, pg)); dc = z['dc'].astype(float); step = float(z['step'])
ref = np.load('/s/out/%s-p%d.npy' % (base, pg))[:, :, 1].astype(np.float64)
nb = dc.shape[0]; G = local.gain()
def render(d):
    a = np.zeros((nb, d.shape[1], 16)); a[:, :, 0] = d * (step / G)
    img = np.clip(np.floor(xr.recon(a, ov=2) + 128.5), 0, 255)[::-1]
    return img[img.shape[0] - H:, :W]
dc2 = dc.copy(); diff = []; same = 0; err = 0
for b, row in enumerate(T):
    if H - 16 * (b + 1) < 0: continue
    for t, s in enumerate(row):
        if not z['dconly'][b, t] or (t + 2) * TW > W or b == 0 or t == 0 or H - 16 * (b + 2) < 0: continue
        v = dc[b, t * n:(t + 1) * n].astype(int)
        if v.max() >= 34: continue
        try: r = coder.decode(s[0][1], 16)[0]
        except ValueError: err += 1; continue
        c = np.cumsum(r)
        if (c == v).all(): same += 1; continue
        dc2[b, t * n:(t + 1) * n] = c; diff.append((b, t, v, c))
i1, i2 = render(dc), render(dc2)
better = equal = worse = 0
for b, t, v, c in diff:
    r0 = H - 16 * (b + 1); sl = (slice(r0, r0 + 16), slice(t * TW, (t + 1) * TW))
    e1 = np.abs(i1[sl] - ref[sl]).mean(); e2 = np.abs(i2[sl] - ref[sl]).mean()
    if e2 < e1 - 1e-9: better += 1
    elif e2 > e1 + 1e-9: worse += 1
    else: equal += 1
    if NL: NL -= 1; print('b %d t %d solved %s coder %s err %.3f -> %.3f' % (b, t, list(v), list(c), e1, e2))
print('agree', same, 'decode error', err, 'differ', len(diff), ': coder better', better, 'equal', equal, 'worse', worse)
