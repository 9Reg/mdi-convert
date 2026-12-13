# Coder track 2: DC+LP end test against the HP start found by hpscan.py (tiles with exactly one HP offset b).
# Pass: the 256 DC+LP symbols (coder.P + overrides) end in (8 (b - 1), 8 b] and the bits up to 8 b are zero.
# Prints pass and the histogram of (end - 8 b) in bits (clipped) for each variant. usage: lpend.py <probe dir> <pkl> <variant> ...
import sys, pickle, ast; sys.path.insert(0, sys.argv[1])
import coder
from collections import Counter
L = [(c, d, m, bs[0]) for c, d, m, bs in pickle.load(open(sys.argv[2], 'rb')) if len(bs) == 1]
for line in sys.argv[3:]:
    q = dict(coder.P)
    for a in line.split(): k, v = a.split('=', 1); q[k] = ast.literal_eval(v)
    ok = 0; H = Counter()
    for c, d, m, b in L:
        try: coder.decode(d[:b], 16 * m, q); e = coder.LASTP
        except ValueError: H['err'] += 1; continue
        good = 8 * (b - 1) < e <= 8 * b and not any((d[i >> 3] >> (7 - (i & 7))) & 1 for i in range(e, 8 * b))
        ok += good; H[max(-64, min(64, (e - 8 * b) // 8 * 8))] += 1
    print('%4d / %d | %s | %s' % (ok, len(L), ' '.join('%s:%d' % kv for kv in sorted(H.items(), key=lambda x: str(x[0]))), line or '(coder.P)'), flush=True)
