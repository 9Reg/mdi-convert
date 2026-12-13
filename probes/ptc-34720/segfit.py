"""Step 8: grid of segment (subband) state rules on the end test of coderend.py, Y substreams only, one page
variant (header@48). Each variant: SEGS boundaries, kpS, krpS, SEGRST, SEGDC; prints fails per count bucket.
usage: segfit.py <dir> <file filter> <q48 hex> <variant file: one line per variant of k=v overrides>  (plain python3)"""
import sys, os, glob, struct, ast
from collections import Counter
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from mdiwalk import pages
from tiles import bands, tiles
from simple import subs
import coder
D, F, Q48 = sys.argv[1], sys.argv[2], int(sys.argv[3], 16)
Y = []
for p in sorted(glob.glob(os.path.join(D, '*.mdi'))):
    if F not in os.path.basename(p): continue
    for pg in pages(p):
        for o, l in pg['strips'][:1]:
            d = pg['data'][o:o + l]
            if d[:8] != b'PTC+MSHM' or struct.unpack_from('<I', d, 48)[0] != Q48: continue
            for b in bands(d):
                for t in tiles(b):
                    if isinstance(t, tuple): continue
                    s = subs(t)
                    if s and s[0][0] > 16: Y.append(s[0])
print('Y substreams with count > 16:', len(Y), flush=True)
def check(data, c, q):
    try: v, last = coder.decode(data, c, q)
    except ValueError: return False
    n = len(data) * 8
    if not any(v): return not any(data)
    if last > n: return False
    tail = int.from_bytes(data, 'big') & ((1 << (n - last)) - 1) if n > last else 0
    return not tail and n - last < 16
for line in open(sys.argv[4]):
    line = line.strip()
    if not line or line.startswith('#'): continue
    q = dict(coder.P)
    for a in line.split():
        k, v = a.split('=', 1); q[k] = v if k in ('KRMODE', 'SEGRST') else ast.literal_eval(v)
    byc = Counter(); bad = Counter()
    for c, data in Y:
        bk = min(c.bit_length(), 13); byc[bk] += 1
        if not check(data, c, q): bad[bk] += 1
    print('%5d fail | %s | %s' % (sum(bad.values()), ' '.join('b%d %d/%d' % (b, bad[b], byc[b]) for b in sorted(byc)), line), flush=True)
