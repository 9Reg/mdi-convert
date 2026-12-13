# `rot180.py ALL.pkl TEST-MEDIA PIX.bin`: file 24 page 34 (field 5 = 180): the turned page shifted by (dx, dy) against the key, both resampling directions. Share of wrong px (> 2, > 16).
import sys, zlib, numpy as np
from score import pages, key, Pix
from play import play
P = Pix(sys.argv[3])
for fi, pi, t, h, z in pages.load(sys.argv[1]):
    if (fi, pi) != (24, 34): continue
    K = key(sys.argv[2], fi, pi).astype(int); H, W = K.shape[:2]
    for turned in (0, 1):
        it = P.page(fi, pi); c = play(zlib.decompress(z), W, H, {'turned': turned}, lambda b: next(it))[0][::-1, ::-1].astype(int); o = []
        for dy in (-2, -1, 0, 1, 2):
            for dx in (-2, -1, 0, 1, 2):
                d = np.abs(np.roll(c, (dy, dx), (0, 1)) - K).max(2)[4:-4, 4:-4]; o.append((round(float((d > 16).mean()), 5), round(float((d > 2).mean()), 5), dx, dy))
        print('resampled after turning' if turned else 'before turning', sorted(o)[:2])
