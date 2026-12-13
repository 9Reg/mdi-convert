# `rawtw.py LIST`: every 34720 raster page of a list: the header's tile width against both readings of MDI-FORMAT 10, and the last tile's width. Counts only.
import sys, os, struct
from collections import Counter
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), '../vector-decode'))
import pages
C = Counter(); n = files = 0; W64 = []
for l in open(sys.argv[1]).read().split('\n'):
    if not l: continue
    d = open(l, 'rb').read(); hit = 0
    for t in pages.ifds(d):
        if t.get(259) != (34720,): continue
        o = t[273][0]; h = d[o:o + 86]; H, W = struct.unpack_from('<2I', h, 60); c = struct.unpack_from('<2H', h, 80); tw = struct.unpack_from('<H', h, 84)[0]; n += 1; hit = 1
        C['tile width', tw] += 1; C['equals min(256, 32-rounding)', tw == min(256, -(-W // 32) * 32)] += 1; C['equals min(256, 64-rounding)', tw == min(256, -(-W // 64) * 64)] += 1
        C['W at least 256', W >= 256] += 1; W64.append(W); w = W % 256 or 256; C['last tile under 32 px wide', w < 32] += 1; C['last tile under 32 px wide: W odd', W & 1] += w < 32
        C['H under 32', H < 32] += 1; C['header W,H = tags', (W,) == t[256] and (H,) == t[257]] += 1; C['components', c] += 1
    files += hit
print('pages', n, 'files', files, 'W', min(W64), 'to', max(W64))
for a, b in sorted(C.items(), key=str): print(b, *a)
