"""Decode every substream of one 34720 page with coder.P (whole count, one state from the start unless P
overrides are given) and save, per band and tile, (count, values, bit position after the last nonzero, data
bits) for Y, C1, C2 to a pickle. Decode errors are stored as None. usage: ydecode.py <mdi> <page> <out.pkl>
[k=v P overrides]   (plain python3)"""
import sys, pickle
from tiles import strip34720, bands, tiles
from simple import subs
import coder
q = dict(coder.P)
for a in sys.argv[4:]:
    k, v = a.split('='); q[k] = eval(v)
d = strip34720(sys.argv[1], int(sys.argv[2])); out = []; err = 0
for b in bands(d):
    row = []
    for t in tiles(b):
        s = None if isinstance(t, tuple) else subs(t)
        if s is None: row.append(None); continue
        r = []
        for c, data in s:
            try: v, last = coder.decode(data, c, q)
            except ValueError: v, last = None, None; err += 1
            r.append((c, v, last, len(data) * 8))
        row.append(r)
    out.append(row)
pickle.dump(out, open(sys.argv[3], 'wb'))
print('bands', len(out), 'decode errors', err)
