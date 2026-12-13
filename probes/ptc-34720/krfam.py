"""Fit kr-rule variants against the exact parses that the step-7 k rule leaves (krdcx.kok). kr = krp >> 4;
nonzero: vk == 0 -> krp -= D, vk == 1 -> += V1 (None = +vk), else += vk (+ DCX extra on the DC); zero
symbols: one zero at k = 0 -> krp -= DZ0, full run at k > 0 -> -= DZR. A tile counts if any parse matches
(the last nonzero's kr is free when bits run out: kept, statepath already allows any kr). usage: krfam.py <dct.pkl>"""
import sys, pickle, itertools
import statepath as SP, krdcx
SP.STOPNZ = True; SP.CAP = 200000
L = pickle.load(open(sys.argv[1], 'rb'))
T = []
for d, tg in L:
    P = [s for s in SP.paths(SP.bitsof(d).rstrip('0'), tg) if krdcx.kok(s)]
    T.append(set(tuple((e[0], e[3] if e[0] == 'nz' else None, k, kr) for e, k, kr in s) for s in P))
def ok(seq, krp0, D, DZ0, DZR, DCX):
    krp = krp0
    for j, (ev, vk, k, kr) in enumerate(seq):
        if ev == 'z':
            krp = max(0, krp - (DZ0 if k == 0 else DZR)); continue
        if krp >> 4 != kr: return False
        krp = max(0, krp - D) if vk == 0 else min(80, krp + vk + (DCX if j == 0 else 0))
    return True
res = []
for krp0, D, DZ0, DZR, DCX in itertools.product(range(16, 32), range(1, 4), range(0, 3), range(0, 3), range(-12, 1)):
    c = sum(1 for S in T if any(ok(s, krp0, D, DZ0, DZR, DCX) for s in S))
    res.append((c, krp0, D, DZ0, DZR, DCX))
res.sort(reverse=True)
print('tiles', len(T), 'with a parse', sum(1 for S in T if S))
for r in res[:12]: print('%d krp0 %d D %d DZ0 %d DZR %d DCX %d' % r)
