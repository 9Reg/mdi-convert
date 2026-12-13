"""Step 8: the exact end test. A Y substream passes when the decode's last nonzero symbol is at index count - 1 (the
count field is the index of the last nonzero + 1, step 7) and its codeword ends inside the data. Much stricter than
coderend.py's tail test (which a decoder that eats bits too fast also passes). Counts per count bucket (count < 2^b).
Each variant: one argument of space-separated coder.P overrides (k=v; tuples and ints literal, SEGRST/KRMODE strings).
Coder track 2: env COMP (0 Y default, 1 C1, 2 C2) picks the substream; env DCONLY=m: a stream of count m is DC-only and
passes when its m symbols end inside the data and every bit after them is 0 (DCONLY 8 for chroma, 16 for Y).
usage: lastnz.py <mdi> <pages, e.g. 0 or 0,1 or all> <min count> <max count> <variant> ...   (plain python3)"""
import sys, os, ast, struct
from collections import Counter
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import coder
from mdiwalk import pages
from tiles import bands, tiles
from simple import subs
lo, hi = int(sys.argv[3]), int(sys.argv[4]); want = sys.argv[2]; COMP = int(os.environ.get('COMP', '0'))
Y = []
for pg in pages(sys.argv[1]):
    if want != 'all' and pg['index'] not in [int(x) for x in want.split(',')]: continue
    for o, l in pg['strips'][:1]:
        d = pg['data'][o:o + l]
        if d[:8] != b'PTC+MSHM': continue
        for b in bands(d):
            for t in tiles(b):
                if isinstance(t, tuple): continue
                s = subs(t)
                if s and len(s) > COMP and lo <= s[COMP][0] <= hi: Y.append(s[COMP])
print('substreams', len(Y), 'COMP', COMP, flush=True)
DCO = int(os.environ.get('DCONLY', '0'))
def passes(data, c, q):
    try: v, last = coder.decode(data, c, q)
    except ValueError: return False
    if c == DCO:
        e = coder.LASTP
        return e <= len(data) * 8 and not any((data[i >> 3] >> (7 - (i & 7))) & 1 for i in range(e, len(data) * 8))
    nz = [i for i, x in enumerate(v) if x]
    return bool(nz) and nz[-1] == c - 1 and last <= len(data) * 8
for line in sys.argv[5:]:
    q = dict(coder.P)
    for a in line.split():
        k, v = a.split('=', 1); q[k] = v if k in ('KRMODE', 'SEGRST') else ast.literal_eval(v)
    ok = Counter(); n = Counter()
    for c, data in Y:
        bk = c.bit_length(); n[bk] += 1; ok[bk] += passes(data, c, q)
    print('%5d / %d pass | %s | %s' % (sum(ok.values()), len(Y), ' '.join('b%d %d/%d' % (b, ok[b], n[b]) for b in sorted(n)), line or '(coder.P)'), flush=True)
