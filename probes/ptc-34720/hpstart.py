"""Step 8: where does the HP segment start? For Y substreams with count > 256 on a page: decode DC+LP (256 symbols,
coder.P + overrides), then try HP starts at byte offsets d = -3..+3 from the byte boundary after the LP's last bit,
each decoded as a fresh stream of count - 256 symbols; report how many tiles pass the exact end test (last nonzero at
count - 1, inside the data) per offset. usage: hpstart.py <mdi> <page> [k=v overrides]   (plain python3)"""
import sys, os, ast
from collections import Counter
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import coder
from tiles import strip34720, bands, tiles
from simple import subs
q = dict(coder.P)
for a in sys.argv[3:]:
    k, v = a.split('=', 1); q[k] = v if k in ('KRMODE', 'SEGRST') else ast.literal_eval(v)
d = strip34720(sys.argv[1], int(sys.argv[2])); res = Counter(); n = 0; any_ok = 0
for b in bands(d):
    for t in tiles(b):
        if isinstance(t, tuple): continue
        s = subs(t)
        if not s or s[0][0] <= 256: continue
        c, data = s[0]; n += 1
        tr = []
        try: coder.decode(data, 257, q, tr)
        except ValueError: continue
        p256 = tr[-1][1]                    # bit position where symbol 256 starts (no segment): LP end
        base = (p256 + 7) // 8; hit = False
        for dd in range(-3, 4):
            o = base + dd
            if o < 0 or o >= len(data): continue
            try: v, last = coder.decode(data[o:], c - 256, q)
            except ValueError: continue
            nz = [i for i, x in enumerate(v) if x]
            if nz and nz[-1] == c - 257 and last <= (len(data) - o) * 8: res[dd] += 1; hit = True
        any_ok += hit
print('HP tiles', n, 'pass by byte offset from the LP end:', dict(sorted(res.items())), 'any offset', any_ok)
