"""Render track 1: common loader and judge, and the step-13 model (xr.py T.832 with the fitted tables) as baseline.
load(base, pg) -> dict with A, HPP, hdr, key (plane orientation, float, nan outside the image), mask (pixels of tiles whose 3x3 tile
neighbourhood is decoded and grey, away from the plane's edge bands / tiles), tile-type masks. judge(render, d) prints the score.
usage: rbase.py <base>:<pg> ...   (Docker; needs planes.py's -c.npz and refpix.py's .npy)"""
import sys
import numpy as np, xr
T13 = np.array([1, .94, .79, .94, .93, 1.05, .87, 1.00, .80, .94, .68, .68, 1.01, 1.10, .69, .83])
def load(base, pg):
    d = dict(np.load('/s/out/%s-p%d-c.npz' % (base, pg))); H, W, TW = int(d['H']), int(d['W']), int(d['TW'])
    rgb = np.load('/s/out/%s-p%d.npy' % (base, pg)).astype(np.float32); nb, mbw, _ = d['A'].shape; nt = d['G'].shape[1]
    Hp, Wp = 16 * nb, 16 * mbw; key = np.full((Hp, Wp), np.nan, np.float32); grey = np.zeros((Hp, Wp), bool); w = min(W, Wp)
    key[Hp - H:, :w] = rgb[:, :w, 1]; grey[Hp - H:, :w] = np.ptp(rgb[:, :w], axis=2) == 0; key = key[::-1]; grey = grey[::-1]
    g = np.pad(d['G'] & d['OK'], 1, constant_values=True)
    nine = np.ones((nb, nt), bool)
    for dy in range(3):
        for dx in range(3): nine &= g[dy:dy + nb, dx:dx + nt]
    inter = nine.copy(); inter[:2] = inter[-3:] = False; inter[:, 0] = inter[:, -2:] = False
    up = lambda m: np.repeat(np.repeat(m, 16, 0), TW, 1)[:Hp, :Wp]
    sm = d['MD'] < 12; s9 = np.pad(sm, 1, constant_values=True); s = np.ones((nb, nt), bool)
    for dy in range(3):
        for dx in range(3): s &= s9[dy:dy + nb, dx:dx + nt]
    hp = np.array([[d['HPP'][16 * b:16 * b + 16, TW * t:TW * t + TW].any() for t in range(nt)] for b in range(nb)])
    lp = np.array([[d['A'][b, TW // 16 * t:TW // 16 * (t + 1), 1:].any() for t in range(nt)] for b in range(nb)])
    d.update(name='%s p%d' % (base, pg), key=key, grey=grey, nine=up(nine), mask=up(inter) & ~np.isnan(key) & grey, clean=up(s), hp=up(hp), tex=up(hp | lp), step=int(d['hdr']) / 65536 / 1.28, Hp=Hp, Wp=Wp, H=H, W=W)
    return d
def judge(x, d, m=None, tag='', ret=False):
    """x = render before rounding (128 included); pixel = floor, clipped."""
    m = d['mask'] & d['tex'] if m is None else m
    p = np.clip(np.floor(x[m]), 0, 255); e = p - d['key'][m]; a = abs(e)
    if ret: return a.size, (e * e).sum(), (a == 0).mean(), (a <= 1).mean(), a.max(initial=0)
    print('%-30s %-14s px %8d SSE %10.0f exact %6.2f%% within1 %6.2f%% max %3d mean %+.3f' % (d['name'], tag, a.size, (e * e).sum(), 100 * (a == 0).mean(), 100 * (a <= 1).mean(), a.max(initial=0), e.mean()), flush=True)
def t832(d, tab=T13, hpl=1.52):
    xr.FLOAT = True; xr.SIGNS = True
    a = np.zeros((5, 5, 16)); a[:, :, 0] = 1; G = float(xr.recon(a, ov=2)[40, 40]); sc = d['step'] / G
    A = d['A'] * (sc * np.array(tab)); P = d['HPP'].astype(np.float64) * sc * hpl * np.tile(np.array(tab).reshape(4, 4), (d['Hp'] // 4, d['Wp'] // 4))
    return 128 + xr.recon(A, P, ov=2)
if __name__ == '__main__':
    for a in sys.argv[1:]:
        base, pg = a.rsplit(':', 1); d = load(base, int(pg)); x = t832(d); m = d['mask']
        judge(x, d, m & d['hp'], 'HP tiles'); judge(x, d, m & d['hp'] & d['clean'], 'HP clean'); judge(x, d, m & d['hp'] & ~d['clean'], 'HP big-step')
