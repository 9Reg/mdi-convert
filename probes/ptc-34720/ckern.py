"""Chroma track 1: the pixel kernels of every chroma DC / LP / HP slot, with no transform model (rkern.py's method). A chroma macroblock
is taken to cover 32 x 16 px; for each of its 512 pixel phases (py 0..15, px 0..31) the key's R - B (component 1) or G - (R + B) / 2
(component 2) is regressed on the 16 DC/LP values of the 3 x 3 macroblocks and the 7 coded HP values (y <= 1) of the 3 x 3
blocks around it (a block = 8 x 4 px), pixels with all of R, G, B in 1..254. Units: coded x header / 65536 / 1.28 x kernel.
env C=1|2, HX (blocks each side, default 1). Writes /s/out/ckern<C>.npz. usage: ckern.py <base>:<pg> ...   (Docker)"""
import sys, os
os.environ['OPENBLAS_NUM_THREADS'] = '1'
from multiprocessing import Pool
import numpy as np, cbase
C = int(os.environ.get('C', 1)); HX = int(os.environ.get('HX', 1)); HI = [1, 4, 5, 2, 6, 3, 7]; specs = []
def target(k, c): k = k.astype(np.float32); return k[..., 0] - k[..., 2] if c == 1 else k[..., 1] - (k[..., 0] + k[..., 2]) / 2
def collect(ph):
    Xs, ts = [], []; py, px = ph
    for d in specs:
        st = d['hdr'] / 65536 / 1.28; A, P, t, m = d['A'], d['P'], d['t'][py::16, px::32], d['m'][py::16, px::32].copy(); nb, mw, _ = A.shape
        m[:2] = m[-3:] = False; m[:, :2] = m[:, -3:] = False; m = m[:nb, :mw]
        ys, xs = np.nonzero(m); c = [A[ys + dy, xs + dx] * st for dy in (-1, 0, 1) for dx in (-1, 0, 1)]; by, bx = 4 * ys + py // 4, 4 * xs + px // 8
        for dy in (-1, 0, 1):
            for dx in range(-HX, HX + 1): c.append(np.stack([P[4 * (by + dy) + i // 4, 4 * (bx + dx) + i % 4] * st for i in HI], 1))
        Xs.append(np.concatenate(c, 1).astype(np.float64)); ts.append(t[ys, xs])
    return np.concatenate(Xs), np.concatenate(ts)
def phase(ph):
    X, t = collect(ph); n = len(t); X = np.concatenate([X, np.ones((n, 1))], 1); tr = np.arange(n) % 4 != 0
    w = np.linalg.lstsq(X[tr], t[tr], rcond=1e-9)[0]; r = t - X @ w; se = np.sqrt(np.diag(np.linalg.pinv(X[tr].T @ X[tr]))) * r[tr].std()
    return ph, w, se, n, r[tr].std(), r[~tr].std(), t.std()
if __name__ == '__main__':
    for s in sys.argv[1:]:
        b, p = s.rsplit(':', 1); d = cbase.load(b, int(p)); k = d['key']
        specs.append(dict(A=d['A%d' % C], P=d['P%d' % C], hdr=d['hdr'], t=target(k, C), m=d['valid'] & (k > 0).all(2) & (k < 255).all(2)))
    KL = np.zeros((16, 48, 96)); SL = KL.copy(); KH = np.zeros((4, 4, 16, 12, 8 * (2 * HX + 1))); SH = KH.copy(); off = np.zeros((16, 32)); R = []
    with Pool(9) as p:
        for (py, px), w, se, n, a, b, sd in p.imap_unordered(phase, [(y, x) for y in range(16) for x in range(32)]):
            q = 0; off[py, px] = w[-1]; R.append((py, px, n, a, b, sd))
            for dy in (-1, 0, 1):
                for dx in (-1, 0, 1):
                    KL[:, py - 16 * dy + 16, px - 32 * dx + 32] = w[q:q + 16]; SL[:, py - 16 * dy + 16, px - 32 * dx + 32] = se[q:q + 16]; q += 16
            for dy in (-1, 0, 1):
                for dx in range(-HX, HX + 1):
                    yy, xx = py % 4 - 4 * dy + 4, px % 8 - 8 * dx + 8 * HX
                    for j, i in enumerate(HI): KH[py // 4, px // 8, i, yy, xx] = w[q + j]; SH[py // 4, px // 8, i, yy, xx] = se[q + j]
                    q += 7
    R = np.array(R); print('samples', R[:, 2].min(), R[:, 2].max(), 'sd of target %.2f rms train %.4f..%.4f held-out %.4f..%.4f' % (R[:, 5].mean(), R[:, 3].min(), R[:, 3].max(), R[:, 4].min(), R[:, 4].max()), 'offset %.3f..%.3f' % (off.min(), off.max()))
    g = np.zeros((16, 32)); g[R[:, 0].astype(int), R[:, 1].astype(int)] = R[:, 4]; print('held-out rms by px', g.mean(0).round(3).tolist()); print('by py', g.mean(1).round(3).tolist())
    np.savez('/s/out/ckern%d.npz' % C, KL=KL, KH=KH, SL=SL, SH=SH, off=off); print('se DC %.4f LP med %.4f HP med' % (np.median(SL[0]), np.median(SL[1:])), np.median(SH, (0, 1, 3, 4)).round(4))
    U, s, V = np.linalg.svd(KL[0]); print('DC sv', s[:4].round(4)); u = U[:, 0] * s[0] ** .5; v = V[0] * s[0] ** .5
    print('DC col (y)', (u * np.sign(u.sum())).round(3).tolist()); print('DC row (x)', (v * np.sign(v.sum())).round(3).tolist())
