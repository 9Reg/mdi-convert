"""Fit coder.py constants by self-consistency: on a sample of substreams (all three components, counts in
[lo, hi]), count those whose decode ends exactly (coderend.check == 'ok'). Coordinate search from P0 below
(optionally with overrides k=v). Bounded: at most N substreams, each count <= 8192.
usage: endfit.py <mdi dir> <file substring[,substring]> <lo> <hi> <N> [k=v ...]"""
import sys, os, glob, random
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from mdiwalk import pages
from tiles import bands, tiles
from simple import subs
import coder
D, F, lo, hi, N = sys.argv[1], sys.argv[2].split(','), int(sys.argv[3]), int(sys.argv[4]), int(sys.argv[5])
P0 = dict(coder.P, LS=4, kp0=17, krp0=19, UP=9, DN=16, UQ=7, DQ=6, KRMODE='rfx', KRDN=1)
for a in sys.argv[6:]:
    k, v = a.split('='); P0[k] = v if k == 'KRMODE' else int(v)
S = []
for p in sorted(glob.glob(os.path.join(D, '*.mdi'))):
    if not any(f in os.path.basename(p) for f in F): continue
    for pg in pages(p):
        for o, l in pg['strips'][:1]:
            d = pg['data'][o:o + l]
            if d[:8] != b'PTC+MSHM': continue
            for b in bands(d):
                for t in tiles(b):
                    if isinstance(t, tuple): continue
                    s = subs(t)
                    if s is None: continue
                    for c, data in s:
                        if lo <= c <= hi and c <= 8192: S.append((data, c))
random.seed(7); random.shuffle(S); S = S[:N]
def ok(data, c, q):
    try: v, last = coder.decode(data, c, q)
    except ValueError: return False
    n = len(data) * 8
    if not any(v) or last > n or n - last >= 8: return False
    return not (int.from_bytes(data, 'big') & ((1 << (n - last)) - 1))
def score(q): return sum(ok(d, c, q) for d, c in S)
SPACE = dict(kp0=range(16, 32), krp0=range(16, 32), UP=range(1, 24), DN=range(0, 40), UQ=range(1, 20), DQ=range(0, 24),
             KRDN=range(0, 6), KRMODE=['rfx', 'full', 'half'])
q = dict(P0); best = score(q); print('substreams', len(S), 'start', best, flush=True)
for rnd in range(4):
    imp = False
    for key, vals in SPACE.items():
        for v in vals:
            t = dict(q, **{key: v}); s = score(t)
            if s > best: best, q, imp = s, t, True; print('  %s=%s -> %d' % (key, v, s), flush=True)
    if not imp: break
print('best', best, '/', len(S), {k: q[k] for k in SPACE})
