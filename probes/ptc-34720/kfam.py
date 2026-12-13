"""Score k-rule families against the cached k-event sequences (kcache.py), numpy over every constant set of a
family at once. A tile counts when any of its sequences is reproduced (k = clamp(kp) >> 4 at every event).
Families (FAM): 'lin' kp0 UQ UP DQ DN; 'dnk' DN per k (1, 2, >=3); 'upk' UP per k; 'dnr' DN - C*r (r = run
bits value); 'zc' partial-run zeros credited (kp += C*r before the DN); 'ddc' lin with its own decrement DDC after the
first symbol (the DC). Grid ranges are in GRIDS.
usage: kfam.py <kseq.pkl> <FAM> [CL clamp low] [top n]"""
import sys, pickle, itertools
import numpy as np
C = pickle.load(open(sys.argv[1], 'rb')); FAM = sys.argv[2]
CL = int(sys.argv[3]) if len(sys.argv) > 3 else 0; TOP = int(sys.argv[4]) if len(sys.argv) > 4 else 15
R = lambda a, b: range(a, b + 1)
GRIDS = {
 'lin': dict(kp0=R(16, 16), UQ=R(4, 8), UP=R(6, 16), DQ=R(0, 10), DN=R(8, 24)),
 'dnk': dict(kp0=R(16, 16), UQ=R(5, 7), UP=R(8, 14), DQ=R(0, 8), DN1=R(8, 24), DN2=R(8, 24), DN3=R(8, 24)),
 'upk': dict(kp0=R(16, 16), UQ=R(5, 7), UP1=R(6, 16), UP2=R(6, 16), UP3=R(6, 16), DQ=R(0, 8), DN=R(10, 20)),
 'dnr': dict(kp0=R(16, 16), UQ=R(4, 8), UP=R(8, 14), DQ=R(0, 8), DN=R(8, 24), CR=R(-6, 6)),
 'ddc': dict(kp0=R(16, 16), UQ=R(3, 9), UP=R(6, 16), DQ=R(0, 10), DN=R(6, 22), DDC=R(14, 40)),
 'zc':  dict(kp0=R(16, 16), UQ=R(4, 8), UP=R(8, 14), DQ=R(0, 8), DN=R(8, 24), CZ=R(0, 8)),
}
G = GRIDS[FAM]; names = list(G)
A = np.array(list(itertools.product(*G.values())), np.int16); V = {n: A[:, i] for i, n in enumerate(names)}
print(FAM, 'sets', len(A), 'CL', CL, flush=True)
def step(kp, ev, x, k, first=False):
    if first and 'DDC' in V: return kp - V['DDC']
    if ev == 'z':
        if k == 0: return kp + V['UQ']
        return kp + (V['UP'] if 'UP' in V else V['UP%d' % min(k, 3)])
    if k == 0: return kp - V['DQ']
    if FAM == 'dnk': return kp - V['DN%d' % min(k, 3)]
    if FAM == 'dnr': return kp - V['DN'] + V['CR'] * x
    if FAM == 'zc': return kp + V['CZ'] * x - V['DN']
    return kp - V['DN']
score = np.zeros(len(A), np.int32)
for seqs in C:
    hit = np.zeros(len(A), bool)
    for s in seqs:
        kp = V['kp0'].astype(np.int32); ok = ~hit
        for j, (ev, x, k) in enumerate(s):
            ok = ok & ((np.maximum(kp, 0) >> 4) == k)
            if not ok.any(): break
            kp = np.clip(step(kp, ev, x, k, j == 0), CL, 80)
        hit |= ok
    score += hit
o = np.argsort(-score, kind='stable')[:TOP]
for i in o: print(int(score[i]), ' '.join('%s %d' % (n, int(A[i, j])) for j, n in enumerate(names)))
