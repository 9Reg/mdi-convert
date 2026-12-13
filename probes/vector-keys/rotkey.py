# `rotkey.py ALL.pkl TEST-MEDIA PIX.bin`: file 24's turned pages (strip field 5) played in the EMF's own space, turned four ways (and mirrored) and compared with the converter's page: share of wrong pixels (> 16) each way.
import sys, zlib, numpy as np, score
from score import pages, key, Pix, rot
from play import play
P = Pix(sys.argv[3])
for fi, pi, t, h, z in pages.load(sys.argv[1]):
    if fi != 24 or not (h[4] or pi < 3): continue
    K = key(sys.argv[2], fi, pi); H, W = K.shape[:2]; W2, H2 = (H, W) if h[4] in (90, 270) else (W, H); it = P.page(fi, pi)
    cv, who, log = play(zlib.decompress(z), W2, H2, {}, lambda b: next(it)); o = []
    for r in (0, 90, 180, 270):
        for mi in (0, 1):
            c = rot(cv, r); c = c[:, ::-1] if mi else c
            o.append('-' if c.shape != K.shape else '%.4f' % (np.abs(c.astype(int) - K).max(2) > 16).mean())
    print('page', pi, 'field 5', h[4], 'key', W, H, 'non-white %.3f' % (K < 255).any(2).mean(), 'clockwise 0/mirror', *o[:2], '90', *o[2:4], '180', *o[4:6], '270', *o[6:])
