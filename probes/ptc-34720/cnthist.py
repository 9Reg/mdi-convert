"""Histogram of substream counts (Y, C1, C2) on one 34720 page, with the most common counts and their
residues mod 4, 5, 15, 16. Numbers only. usage: cnthist.py <mdi> <page> [n most common]  (plain python3)"""
import sys
from collections import Counter
from tiles import strip34720, bands, tiles
from simple import subs
d = strip34720(sys.argv[1], int(sys.argv[2])); N = int(sys.argv[3]) if len(sys.argv) > 3 else 30
C = [Counter(), Counter(), Counter()]
for b in bands(d):
    for t in tiles(b):
        if isinstance(t, tuple): continue
        s = subs(t)
        if s is None: continue
        for i, (c, _) in enumerate(s): C[i][c] += 1
for i, n in enumerate('Y C1 C2'.split()):
    print(n, 'distinct', len(C[i]), 'max', max(C[i]))
    print('  ', ' '.join('%d:%d' % kv for kv in C[i].most_common(N)))
    big = [c for c in C[i].elements() if c > 16]
    for m in (4, 5, 15, 16):
        print('   mod %d (counts > 16):' % m, sorted(Counter(c % m for c in big).items()))
