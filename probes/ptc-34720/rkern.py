"""Render track 1: the pixel kernels of every DC / LP / HP slot, measured with no transform model. For each of the 256 phases
(py, px) of a macroblock the key pixel (128, the floor's half level taken off) is regressed on the 16 DC/LP values of the 3x3
macroblocks and the 15 HP values of the 3x3 4x4 blocks around it (279 unknowns + offset), pixels with key 1..254 only.
Units: pixel = coded value x header / 65536 / 1.28 x kernel. Every 4th sample is held out.
Writes /s/out/kern.npz: KL[16, 48, 48] (slot i, pixel offset + 16 from the MB's corner; plane orientation), KH[4, 4, 16, 12, 12]
(one per 4x4 block position in the MB; mean over blocks = the kernel), rms per phase.
usage: rkern.py <base>:<pg> ...   (Docker, pages from planes.py / refpix.py)"""
import sys, os
os.environ['OPENBLAS_NUM_THREADS'] = '1'
from multiprocessing import Pool
import numpy as np, rbase
specs = []
def collect(ph, hpr=1, lpr=1):
    Xs = []; ts = []
    for d in specs:
        py, px = ph; m = d['mask'][py::16, px::16] & d['tex'][py::16, px::16]; k = d['key'][py::16, px::16]; m = m & (k > 0) & (k < 255)
        ys, xs = np.nonzero(m); A = d['A']; P = d['HPP']; st = d['step']; c = []
        for dy in range(-lpr, lpr + 1):
            for dx in range(-lpr, lpr + 1): c.append(A[ys + dy, xs + dx] * st)
        by, bx = 4 * ys + py // 4, 4 * xs + px // 4
        for dy in range(-hpr, hpr + 1):
            for dx in range(-hpr, hpr + 1):
                yy, xx = 4 * (by + dy), 4 * (bx + dx)
                c.append(np.stack([P[yy + i // 4, xx + i % 4] * st for i in range(1, 16)], 1))
        Xs.append(np.concatenate(c, 1).astype(np.float64)); ts.append(k[ys, xs] - 128 + .5)
    return np.concatenate(Xs), np.concatenate(ts)
def phase(ph):
    X, t = collect(ph); n = len(t); X = np.concatenate([X, np.ones((n, 1))], 1); tr = np.arange(n) % 4 != 0
    w = np.linalg.lstsq(X[tr], t[tr], rcond=1e-9)[0]; r = t - X @ w
    cov = np.linalg.pinv(X[tr].T @ X[tr]); se = np.sqrt(np.diag(cov)) * r[tr].std()
    return ph, w, se, n, r[tr].std(), r[~tr].std()
if __name__ == '__main__':
    for s in sys.argv[1:]:
        b, p = s.rsplit(':', 1); d = rbase.load(b, int(p)); specs.append({k: d[k] for k in ('mask', 'tex', 'key', 'A', 'HPP', 'step')})
    KL = np.zeros((16, 48, 48)); SL = KL.copy(); KH = np.zeros((4, 4, 16, 12, 12)); SH = KH.copy(); off = np.zeros((16, 16)); R = []
    with Pool(9) as p:
        for (py, px), w, se, n, a, b in p.imap_unordered(phase, [(y, x) for y in range(16) for x in range(16)]):
            q = 0; off[py, px] = w[-1]; R.append((n, a, b))
            for dy in (-1, 0, 1):
                for dx in (-1, 0, 1):       # MB at (+dy, +dx) from the pixel's: offset from its corner = (py - 16 dy, px - 16 dx)
                    KL[:, py - 16 * dy + 16, px - 16 * dx + 16] = w[q:q + 16]; SL[:, py - 16 * dy + 16, px - 16 * dx + 16] = se[q:q + 16]; q += 16
            for dy in (-1, 0, 1):
                for dx in (-1, 0, 1):
                    yy, xx = py % 4 - 4 * dy + 4, px % 4 - 4 * dx + 4
                    KH[py // 4, px // 4, 1:, yy, xx] = w[q:q + 15]; SH[py // 4, px // 4, 1:, yy, xx] = se[q:q + 15]; q += 15
    R = np.array(R); print('phases', len(R), 'samples', int(R[:, 0].min()), '..', int(R[:, 0].max()), 'rms train %.4f..%.4f held-out %.4f..%.4f' % (R[:, 1].min(), R[:, 1].max(), R[:, 2].min(), R[:, 2].max()), 'offset %.3f..%.3f' % (off.min(), off.max()))
    np.savez('/s/out/kern.npz', KL=KL, KH=KH, SL=SL, SH=SH, off=off)
    print('se: DC %.4f LP median %.4f max %.4f; HP median' % (np.median(SL[0]), np.median(SL[1:]), SL[1:].max()), np.median(SH, (0, 1, 3, 4)).round(4))
