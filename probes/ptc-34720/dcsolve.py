"""Solve every macroblock's DC from the answer key through the real-arithmetic transform (xr.FLOAT,
OVERLAP_MODE 2): start from the RLGR decode (dcrender.Q) on DC-only tiles and from the key's centre mean
elsewhere, then repeat: render the page, residual = mean(key - render) over each MB's central 8x8,
DC += round(residual / step). Clipped (255) areas count as zero residual. Saves /s/out/<base>-p<pg>-dc.npz
(dc grid nb x mbw, rlgr grid, dconly mask per tile) and prints agreement with the RLGR decode.
usage: dcsolve.py <base> <page> <step> [iters]"""
import sys
import numpy as np
import dcrender as D, xr, local
base, pg, step = sys.argv[1], int(sys.argv[2]), float(sys.argv[3]); it = int(sys.argv[4]) if len(sys.argv) > 4 else 6
xr.FLOAT = True
H, W, TW, T = D.load(base, pg); n = TW // 16
ref = np.load('/s/out/%s-p%d.npy' % (base, pg))[:, :, 1].astype(np.float64)
nb = len(T); nt = max(len(r) for r in T); mbw = nt * n
Hp = 16 * nb; Wp = 16 * mbw
key = np.full((Hp, Wp), np.nan); key[Hp - H:, :W] = ref      # image orientation, padded at top/right
dconly = np.zeros((nb, nt), bool); rl = np.full((nb, mbw), np.nan); dc = np.zeros((nb, mbw))
def cen(img):
    """mean over each MB's central 8x8, image orientation -> (nb, mbw) in band order (band 0 = bottom)."""
    a = img.reshape(nb, 16, mbw, 16)[:, 4:12, :, 4:12]
    with np.errstate(all='ignore'): m = np.nanmean(a, axis=(1, 3))
    return m[::-1]
c0 = cen(key)
for b, row in enumerate(T):
    for t, s in enumerate(row):
        if s is not None and s[0][0] == 16 and not s[1][0] and not s[2][0]:
            v = D.dcs(s[0][1])
            if v is not None: dconly[b, t] = True; rl[b, t * n:(t + 1) * n] = v[:n]
dc = np.where(np.isnan(rl), np.round((np.nan_to_num(c0, nan=255.0) - 128) / step), rl)
G = local.gain()
for i in range(it):
    a = np.zeros((nb, mbw, 16)); a[:, :, 0] = dc * (step / G)
    img = (xr.recon(a, ov=2) + 128)[::-1]
    r = key - np.clip(img, None, 255.0)
    r[(key >= 255) & (img >= 255)] = 0
    m = np.nan_to_num(cen(r))
    upd = np.round(m / step)
    print('iter', i, 'MBs changed', int((upd != 0).sum()), 'mean |res| %.3f' % np.abs(m).mean())
    if not upd.any(): break
    dc = dc + upd
ag = (dc == rl)[~np.isnan(rl)]
tl = [(dc[b, t * n:(t + 1) * n] == rl[b, t * n:(t + 1) * n]).all() for b in range(nb) for t in range(nt) if dconly[b, t]]
print('DC-only tiles', int(dconly.sum()), 'MBs agreeing with RLGR %.4f' % ag.mean(), 'tiles agreeing', sum(tl), '/', len(tl))
np.savez('/s/out/%s-p%d-dc.npz' % (base, pg), dc=dc, rl=rl, dconly=dconly, step=step)
