"""Coordinate search over coder.py constants on the dctarget targets (exact tiles counted).
usage: coderfit.py <dct.pkl> [rounds]"""
import sys, pickle, itertools
import coder
L = pickle.load(open(sys.argv[1], 'rb')); R = int(sys.argv[2]) if len(sys.argv) > 2 else 3
def score(q):
    g = 0
    for d, tg in L:
        try:
            if coder.decode(d, 16, q)[0] == tg: g += 1
        except ValueError: pass
    return g
SPACE = dict(LS=[2, 3, 4], kp0=range(0, 20), krp0=range(0, 24), UP=range(1, 12), DN=range(0, 20), UQ=range(1, 9),
             DQ=range(0, 12), KRDN=range(0, 12), KRMODE=['half', 'rfx', 'none', 'full'])
SPACE['kp0'] = range(0, 40); SPACE['krp0'] = range(0, 48); SPACE['UP'] = range(1, 20); SPACE['DN'] = range(0, 32); SPACE['UQ'] = range(1, 20); SPACE['DQ'] = range(0, 24); SPACE['KRDN'] = range(0, 20)
import random
def descend(q, best, R, quiet=False):
  for rnd in range(R):
    imp = False
    for key, vals in SPACE.items():
        for v in vals:
            t = dict(q); t[key] = v
            s = score(t)
            if s > best:
                best = s; q = t; imp = True
                if not quiet: print('  %s=%s -> %d' % (key, v, s), flush=True)
    if not imp: break
  return q, best
q = dict(coder.P); best = score(q); print('start', best, q)
q, best = descend(q, best, R)
print('best', best, q, flush=True)
NR = int(sys.argv[3]) if len(sys.argv) > 3 else 0
random.seed(1)
for r in range(NR):
    t = dict(q)
    for key, vals in SPACE.items(): t[key] = random.choice(list(vals))
    t, s = descend(t, score(t), R, True)
    print('restart', r, s, t, flush=True)
    if s > best: best = s; q = t; print('  new best', best, flush=True)
print('final', best, q)
