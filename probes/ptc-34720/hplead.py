"""Step 10: what kp after the HP's first nonzero makes each HP stream pass, per number of leading full runs r.
Base: coder.P + FIRSTNZ=1, KPMAX=1000 and the variant's overrides (default FZK=18: the leading-run k sequence
1,1,1,2,3,3,4,4,5,6,6,7,8). For each stream kept by hpfit.hp_tiles (env MINPAD, LZMIN), try NZKP = 0..MAXX (env,
default 47) and print, per r, how many streams pass for each X, and how many pass for no X.
usage: hplead.py <mdi> <pages|all> [k=v overrides]   (plain python3)"""
import sys, os
from collections import Counter, defaultdict
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import hpfit
MAXX = int(os.environ.get('MAXX', '47'))
H, sk = hpfit.hp_tiles(sys.argv[1], sys.argv[2])
q0 = hpfit.parse('FIRSTNZ=1 KPMAX=1000 FZK=18 ' + ' '.join(sys.argv[3:]))
print('HP tiles kept', len(H), 'skipped', dict(sk), 'base', ' '.join(sys.argv[3:]), flush=True)
per = defaultdict(Counter); none = Counter(); nr = Counter(); sets = defaultdict(Counter)
for c, data, _ in H:
    R = []
    q = dict(q0); q['NZKP'] = lambda r, k, kp: (R.append((r, k, kp)), kp)[1]
    hpfit.passes(data, c - 256, q)
    if not R: continue
    r, k, _ = R[0]; nr[r] += 1; ok = []
    for x in range(MAXX + 1):
        q = dict(q0); q['NZKP'] = x
        if hpfit.passes(data, c - 256, q): ok.append(x); per[r][x] += 1
    if not ok: none[r] += 1
    else: sets[r][(ok[0], ok[-1])] += 1
for r in sorted(nr):
    xs = per[r]; best = max(xs.values()) if xs else 0
    print('r %2d n %3d none %3d | best X %s (%d) | X:count %s' % (r, nr[r], none[r], [x for x in xs if xs[x] == best], best,
          ' '.join('%d:%d' % (x, xs[x]) for x in sorted(xs))), flush=True)
    print('      pass ranges (lo,hi):', ' '.join('%s:%d' % (k, v) for k, v in sets[r].most_common(8)))
