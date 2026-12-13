"""Fit the k rule and the kr rule separately against every exact parse of each target tile (statepath.paths,
unified grammar). A tile is consistent with a k rule if some parse's per-symbol k sequence equals the rule's;
likewise for kr at the nonzero symbols. k rule: kp += UQ (zero at k=0), UP (full run at k>0), -= DQ (nonzero
at k=0), DN (nonzero at k>0), clamp 0..KPMAX, k = kp >> LS, kp starts at kp0. kr rule: krp starts at krp0;
after a nonzero with unary vk: vk == 0 -> krp -= KRDN, else krp += f(vk) (mode); kr = krp >> LS.
usage: splitfit.py <dct.pkl> k|kr"""
import sys, pickle, itertools
import statepath as SP
SP.STOPNZ = True; SP.CAP = 200000
L = pickle.load(open(sys.argv[1], 'rb')); what = sys.argv[2]
KS, KRS = [], []
for d, tg in L:
    S = SP.paths(SP.bitsof(d).rstrip('0'), tg)
    KS.append(set(tuple((e[0], k) for e, k, kr in s) for s in S))
    KRS.append(set(tuple((e[3], kr) for e, k, kr in s if e[0] == 'nz') for s in S))
print('parses: tiles', len(L), 'k-sequences per tile max', max(map(len, KS)), 'kr-sequences max', max(map(len, KRS)), flush=True)
def kok(seq, LS, kp0, UQ, UP, DQ, DN, KM=80):
    kp = kp0
    for ev, k in seq:
        if kp >> LS != k: return False
        if ev == 'z': kp = min(KM, kp + (UQ if k == 0 else UP))
        else: kp = max(0, kp - (DQ if k == 0 else DN))
    return True
def krok(seq, LS, krp0, KRDN, mode, KM=80):
    krp = krp0
    for vk, kr in seq:
        if krp >> LS != kr: return False
        if vk == 0: krp = max(0, krp - KRDN)
        else: krp = min(KM, krp + mode(vk))
    return True
res = []
if what == 'k':
    for LS in (2, 3, 4):
        for kp0 in range(1 << LS, 2 << LS):
            for UQ, UP, DQ, DN in itertools.product(range(0, 3 << LS), repeat=4):
                c = sum(1 for ss in KS if any(kok(s, LS, kp0, UQ, UP, DQ, DN) for s in ss))
                res.append((c, LS, kp0, UQ, UP, DQ, DN))
        res.sort(reverse=True); print('LS', LS, 'best', res[:5], flush=True)
else:
    modes = {'full': lambda v: v, 'half': lambda v: v >> 1, 'rfx': lambda v: v if v > 1 else 0, 'one': lambda v: 1,
             'm1': lambda v: v - 1, 'log': lambda v: v.bit_length()}
    for LS in (2, 3, 4, 5):
        for krp0 in range(1 << LS, 2 << LS):
            for KRDN in range(0, 2 << LS):
                for mn, m in modes.items():
                    c = sum(1 for ss in KRS if any(krok(s, LS, krp0, KRDN, m) for s in ss))
                    res.append((c, LS, krp0, KRDN, mn))
    res.sort(reverse=True)
    for r in res[:15]: print(r)
