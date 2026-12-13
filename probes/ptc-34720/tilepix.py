"""Print one tile's answer-key grey values: rows r (comma list), columns c0..c1. usage: tilepix.py <base> <page> <band> <tile> <rows> <c0> <c1> [chan]"""
import sys, struct
import numpy as np
from tiles import strip34720
base, pg, bi, ti = sys.argv[1], int(sys.argv[2]), int(sys.argv[3]), int(sys.argv[4])
rows = [int(x) for x in sys.argv[5].split(',')]; c0, c1 = int(sys.argv[6]), int(sys.argv[7])
ch = int(sys.argv[8]) if len(sys.argv) > 8 else 1
d = strip34720('/m/%s.mdi' % base, pg)
H, W = struct.unpack_from('<II', d, 60); TW = struct.unpack_from('<H', d, 84)[0]
ref = np.load('/s/out/%s-p%d.npy' % (base, pg))
r0 = H - 16 * (bi + 1)
for r in rows:
    print('row', r, ' '.join('%3d' % v for v in ref[r0 + r, ti * TW + c0:ti * TW + c1, ch]))
