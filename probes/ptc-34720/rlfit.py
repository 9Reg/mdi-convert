"""Fit rlgr2 constants on exact DC targets (dctarget.py pickle: Y bits, [v0] + DPCM of the solved DCs).
Random search around a start point, then greedy one-parameter moves. Prints exact-tile counts.
usage: rlfit.py <base> <page> <iters> [start constants as JSON]"""
import sys, pickle, random
import rlgr2
base, pg, it = sys.argv[1], int(sys.argv[2]), int(sys.argv[3])
L = pickle.load(open('/s/out/%s-p%d-dct.pkl' % (base, pg), 'rb'))
L = [x for x in L if x[1][0] < 34]
SP = dict(LS=[3], kp0=list(range(0, 25)), krp0=list(range(0, 25)), UP=list(range(1, 13)), DN=list(range(0, 13)),
          UQ=list(range(1, 9)), DQ=list(range(0, 13)), KRDN=list(range(0, 6)), KRT=[1, 2, 3], MAP=['alt', 'rfx'],
          KPMAX=[80], SEP=[0, 1], krpg0=list(range(0, 17)), KRS=[0, 1, 2])
def score(q, cap=None):
    m = bad = 0
    for data, tg in L:
        try: r = rlgr2.decode(data, 16, q, stop=tg)
        except ValueError: r = None
        if r is not None and r[0] == tg: m += 1
        else:
            bad += 1
            if cap is not None and bad > cap: return m
    return m
import json
best = json.loads(sys.argv[4]) if len(sys.argv) > 4 else dict(LS=3, kp0=8, krp0=8, UP=5, DN=5, UQ=2, DQ=1, KRDN=1, KRT=1, MAP='alt', KPMAX=80, SEP=1, krpg0=0, KRS=1)
bs = score(best); print('start', bs, '/', len(L))
random.seed(1)
for i in range(it):
    q = dict(best)
    for k in random.sample(list(SP), random.choice([1, 1, 2, 3])): q[k] = random.choice(SP[k])
    s = score(q, len(L) - bs)
    if s > bs: bs, best = s, q; print(i, bs, best)
for k in SP:          # greedy pass
    for v in SP[k]:
        q = dict(best); q[k] = v; s = score(q, len(L) - bs)
        if s > bs: bs, best = s, q; print('greedy', k, v, bs)
print('best', bs, '/', len(L), best)
